use super::{OcrAugmentResultEvent, OcrAugmentSlot};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AugmentWatchAction {
    /// Emit updated OCR results (initial match or reroll changed card IDs) and keep watching.
    EmitAndKeepWatching,
    /// Cards unchanged (still visible); no redundant IPC emit needed.
    KeepWatchingSilent,
    /// The modal stayed unreadable past the appropriate click/idle threshold.
    DismissOverlay,
}

/// - Without a detected card click, requires 5 consecutive zero-match scans (~2.0s of completely
///   empty slots) or 7 single-slot scans (~2.8s) so hesitating/thinking or reroll animations never
///   prematurely dismiss the overlay.
#[derive(Debug, Default)]
pub struct AugmentWatchTracker {
    pub has_seen_modal: bool,
    /// Displayed IDs, including one frame of tolerance for a transient hover.
    pub last_ids: Vec<Option<u32>>,
    /// Only IDs actually read from the most recent visible card frame are clickable.
    confirmed: Vec<Option<u32>>,
    // While the card flips, the old title may remain readable. Wait for a
    // different ID or three independent reads (e.g. a disabled reroll button).
    rerolled: [Option<(u32, u8)>; 4],
    pub consecutive_misses: u8,
    pub clean_zero_match_streak: u8,
    unreadable_frames: u8,
}

impl AugmentWatchTracker {
    pub fn confirmed_ids(&self) -> &[Option<u32>] {
        &self.confirmed
    }

    fn interrupt_scans(&mut self) {
        self.clean_zero_match_streak = 0;
        self.consecutive_misses = 0;
    }

    pub fn scan_failed(&mut self) {
        self.interrupt_scans();
        self.unreadable_frames = self.unreadable_frames.saturating_add(1);
    }

    /// Alternating errors and empty frames must not keep a stale modal open
    /// indefinitely. This limit exits unconfirmed, never as a successful pick.
    pub fn lost_tracking(&self) -> bool {
        self.unreadable_frames >= 12
    }

    pub fn pause_for_scoreboard(&mut self, already_clicked: bool) {
        self.interrupt_scans();
        self.unreadable_frames = 0;
        self.rerolled = [None; 4];
        if !already_clicked {
            // Input is obscured. Require a new visible frame before attributing
            // a pick, since a reroll may happen while Tab is held.
            self.confirmed.fill(None);
        }
    }

    pub fn reroll(&mut self, index: usize) {
        if let Some(id) = self.confirmed.get_mut(index) {
            if let Some(old) = id.take().or(self.last_ids[index]) {
                self.rerolled[index] = Some((old, 0));
            }
        }
    }

    pub fn has_pending_reroll(&self) -> bool {
        let active = self.confirmed.len().min(4);
        self.rerolled[..active].iter().any(Option::is_some)
    }

    /// Reject frames captured while the old card is still flipping out.
    pub fn mask_pending_rerolls(&mut self, slots: &mut [OcrAugmentSlot]) -> bool {
        let mut masked = false;
        for (index, slot) in slots.iter_mut().take(4).enumerate() {
            let Some((old, repeats)) = self.rerolled[index] else {
                continue;
            };
            if !slot.matched {
                continue;
            }
            if slot.augment_id != Some(old) || repeats >= 2 {
                self.rerolled[index] = None;
                continue;
            }
            self.rerolled[index] = Some((old, repeats + 1));
            *slot = super::matcher::empty_ocr_slots(&[String::new()]).remove(0);
            slot.slot_index = index;
            masked = true;
        }
        masked
    }

    pub fn observe_frame(
        &mut self,
        slots: &[OcrAugmentSlot],
        clicked: bool,
        foreground: bool,
    ) -> AugmentWatchAction {
        let matched = slots.iter().filter(|s| s.matched).count();
        self.unreadable_frames = if matched >= 2 {
            0
        } else {
            self.unreadable_frames.saturating_add(1)
        };
        self.clean_zero_match_streak = if foreground && matched == 0 {
            self.clean_zero_match_streak.saturating_add(1)
        } else {
            0
        };
        let action = self.step_with_context(slots, false, clicked);
        if self.lost_tracking() {
            return AugmentWatchAction::DismissOverlay;
        }
        // A weak single-slot hit must not shorten the clean disappearance
        // required to advance a round without an observed click.
        if self.has_seen_modal
            && !clicked
            && foreground
            && matched == 0
            && self.clean_zero_match_streak < CLEAN_DISMISS_ADVANCE_STREAK
        {
            return AugmentWatchAction::KeepWatchingSilent;
        }
        action
    }

    pub fn can_skip_titles(&self) -> bool {
        self.has_seen_modal
            && self.consecutive_misses == 0
            && self.confirmed.len() >= 3
            && self.confirmed.iter().all(Option::is_some)
    }

    #[cfg(test)]
    pub fn step(&mut self, slots: &[OcrAugmentSlot]) -> AugmentWatchAction {
        self.step_with_context(slots, false, false)
    }

    pub fn step_with_context(
        &mut self,
        slots: &[OcrAugmentSlot],
        tab_held: bool,
        clicked_card_recently: bool,
    ) -> AugmentWatchAction {
        if tab_held {
            return AugmentWatchAction::KeepWatchingSilent;
        }
        let n = slots.len().clamp(3, 4);
        let mut ids = vec![None; n];
        let mut matched_count = 0usize;
        for (i, slot) in slots.iter().take(n).enumerate() {
            if slot.matched {
                matched_count += 1;
                ids[i] = slot.augment_id;
            }
        }

        if !self.has_seen_modal {
            if matched_count >= 2 {
                self.consecutive_misses = 0;
                self.has_seen_modal = true;
                self.confirmed.clone_from(&ids);
                self.last_ids = ids;
                return AugmentWatchAction::EmitAndKeepWatching;
            }
            self.consecutive_misses = self.consecutive_misses.saturating_add(1);
            if self.consecutive_misses >= 2 {
                return AugmentWatchAction::DismissOverlay;
            }
            return AugmentWatchAction::KeepWatchingSilent;
        }

        // Modal has already been seen: require >= 2 RAW matched cards to keep it open indefinitely.
        // Single-slot (<=1) hits MUST NOT reset consecutive_misses forever, otherwise a random
        // post-pick background false positive permanently locks the overlay on screen.
        if matched_count >= 2 {
            self.consecutive_misses = 0;
            let layout_changed = self.last_ids.len() != n;
            if layout_changed {
                self.rerolled = [None; 4];
                self.confirmed.clone_from(&ids);
                self.last_ids = ids;
                return AugmentWatchAction::EmitAndKeepWatching;
            }
            let mut real_change = false;
            let mut merged = self.last_ids.clone();
            for i in 0..n {
                match (self.last_ids[i], ids[i]) {
                    (Some(prev), Some(curr)) if prev != curr || self.confirmed[i].is_none() => {
                        merged[i] = Some(curr);
                        real_change = true;
                    }
                    (None, Some(curr)) => {
                        merged[i] = Some(curr);
                        real_change = true;
                    }
                    (Some(_), None) if self.confirmed[i].is_none() => {
                        // Second consecutive miss. Remove the old recommendation even if
                        // the replacement title remains unreadable after a reroll.
                        merged[i] = None;
                        real_change = true;
                    }
                    _ => {}
                }
            }
            self.confirmed = ids;
            self.last_ids = merged;
            if real_change {
                AugmentWatchAction::EmitAndKeepWatching
            } else {
                AugmentWatchAction::KeepWatchingSilent
            }
        } else {
            // A disappearing modal after a click is expected. Before a click,
            // keep only corroborated IDs. One background match is insufficient
            // evidence to confirm a replacement or change the layout.
            if !clicked_card_recently {
                let same_layout = self.confirmed.len() == n;
                for (i, confirmed) in self.confirmed.iter_mut().enumerate() {
                    if !same_layout || *confirmed != ids[i] {
                        *confirmed = None;
                    }
                }
            }
            self.consecutive_misses = self.consecutive_misses.saturating_add(1);
            let dismiss_threshold = if clicked_card_recently {
                2
            } else if matched_count == 0 {
                5
            } else {
                // Single-slot transient drop tolerates brief animation/banner dips (~2.8s) without locking forever
                7
            };
            if self.consecutive_misses >= dismiss_threshold {
                AugmentWatchAction::DismissOverlay
            } else {
                AugmentWatchAction::KeepWatchingSilent
            }
        }
    }
}

/// Multi-frame non-regressing slot healing:
/// When two consecutive watcher frames belong to the same augment choice modal (same `card_count`
/// and at least 1 shared matched `augment_id`), preserve any previously matched slot that
/// momentarily dropped to `matched == false` (e.g. cursor hover tooltip, animation flash, or
/// reroll transition on another card) without ever overriding a legitimately rerolled new card.
/// Returns `true` if at least one dropped slot was healed.
pub fn heal_augment_event_with_prev(
    prev: Option<&OcrAugmentResultEvent>,
    next: &mut OcrAugmentResultEvent,
) -> bool {
    let Some(prev) = prev else {
        return false;
    };
    if prev.card_count != next.card_count || prev.slots.len() != next.slots.len() {
        return false;
    }

    let shared_matches = prev
        .slots
        .iter()
        .zip(next.slots.iter())
        .filter(|(p, c)| {
            p.matched && c.matched && p.augment_id.is_some() && p.augment_id == c.augment_id
        })
        .count();
    if shared_matches == 0 {
        return false;
    }

    let mut used_ids: std::collections::HashSet<u32> = next
        .slots
        .iter()
        .filter(|s| s.matched)
        .filter_map(|s| s.augment_id)
        .collect();

    let mut healed = false;
    for i in 0..next.slots.len() {
        if !next.slots[i].matched && prev.slots[i].matched {
            if let Some(pid) = prev.slots[i].augment_id {
                if used_ids.insert(pid) {
                    let mut restored = prev.slots[i].clone();
                    restored.is_best_pick = false;
                    // Clear stale combo fields so subsequent apply_dual_augment_combo_boost recomputes
                    // cleanly from fresh picked_augments (e.g. if user manually toggled off a picked card).
                    restored.combo_partner_name = None;
                    restored.combo_win_rate = None;
                    restored.combo_sample_count = 0;
                    if restored.verdict_label.contains("质变联动") {
                        restored.verdict_label.clear();
                    }
                    next.slots[i] = restored;
                    healed = true;
                }
            }
        }
    }

    // If healing restored a previously-best slot when no other slot changed, preserve consistency:
    // if `next` has no best pick yet but `prev` had one that still exists unchanged, restore it.
    if healed && !next.slots.iter().any(|s| s.is_best_pick) {
        if let Some((bi, prev_best)) = prev.slots.iter().enumerate().find(|(_, s)| s.is_best_pick) {
            if next.slots[bi].matched && next.slots[bi].augment_id == prev_best.augment_id {
                next.slots[bi].is_best_pick = true;
            }
        }
    }

    healed
}

#[test]
fn bonus_level_opens_only_one_bounded_window_and_never_awards_an_id() {
    let mut ad = AutoDetectWindowController {
        rounds_completed: 4,
        ..Default::default()
    };
    let now = Instant::now();
    ad.observe_level(now, 20);
    assert!(!ad.should_probe_now(now, true, true, 900., false));
    ad.observe_level(now, 21);
    assert!(ad.should_probe_now(now, true, true, 900., false));
    let later = now + Duration::from_secs(30);
    ad.observe_level(later, 21);
    assert!(!ad.should_probe_now(later, true, true, 930., false));
    assert_eq!(ad.rounds_completed, 4);
    ad.reset();
    ad.rounds_completed = 4;
    ad.observe_level(later, 21);
    assert!(ad.should_probe_now(later, true, true, 900., false));
}

/// Smart-windowed KIWI auto-detect scheduler:
/// No four-round cap. Only probe during bounded windows or while dead:
/// 1. Opening fountain window (`game_time <= 120s` before Round 1 is picked), plus 10s reconnect grace if joining late
/// 2. Every death (`is_dead == true`) and 45s post-respawn window (`true -> false`), unlimited rounds!
/// 3. Briefly at level 21, in case a map bonus opens another selection.
#[derive(Debug, Default)]
pub struct AutoDetectWindowController {
    pub rounds_completed: u8,
    pub was_dead: bool,
    pub saw_connected: bool,
    saw_level_21: bool,
    pub window_until: Option<Instant>,
    pub cooldown_until: Option<Instant>,
}

impl AutoDetectWindowController {
    pub fn observe_level(&mut self, now: Instant, level: i32) {
        if level >= 21 && !self.saw_level_21 {
            self.saw_level_21 = true;
            self.extend_window(now, Duration::from_secs(15));
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn on_round_dismissed(&mut self, now: Instant, is_dead_now: bool) {
        self.rounds_completed = self.rounds_completed.saturating_add(1);
        self.was_dead = is_dead_now;
        self.window_until = None;
        self.cooldown_until = Some(now + Duration::from_secs(4));
    }

    /// Unconfirmed dismissal (e.g., extended occlusion without a confirmed card click):
    /// brief cooldown without advancing `rounds_completed`, so opening fountain / death window
    /// can automatically re-detect if the cards are still on screen (including a 15s post-dismiss
    /// recovery window in case the player was hesitating after respawn).
    pub fn on_unconfirmed_dismiss(&mut self, now: Instant, is_dead_now: bool) {
        self.was_dead = is_dead_now;
        self.cooldown_until = Some(now + Duration::from_secs(3));
        // Keep a brief recovery window after the 3s cooldown so an accidental banner/flash dismissal
        // while deciding can re-open automatically once the screen clears.
        self.extend_window(now, Duration::from_secs(15));
    }

    /// Evaluate whether a silent background OCR probe should run right now (0% combat polling, unlimited rounds).
    pub fn should_probe_now(
        &mut self,
        now: Instant,
        is_kiwi: bool,
        live_connected: bool,
        game_time: f64,
        is_dead: bool,
    ) -> bool {
        if !is_kiwi || !live_connected {
            return false;
        }

        // First Live Client connect in a late-join / reconnect game: brief 10s grace window
        if !self.saw_connected {
            self.saw_connected = true;
            self.was_dead = is_dead;
            if self.rounds_completed == 0 && game_time > 120.0 {
                self.extend_window(now, Duration::from_secs(10));
            }
        }

        // Respect post-dismissal cooldown (sync was_dead without opening a combat window)
        if let Some(cd) = self.cooldown_until {
            if now < cd {
                self.was_dead = is_dead;
                return false;
            }
        }

        // Open a 45s probe window on death entry OR respawn exit (unlimited rounds — covers 21-level & KDA cards!)
        if is_dead != self.was_dead {
            self.was_dead = is_dead;
            self.extend_window(now, Duration::from_secs(45));
        }

        // Opening fountain round (2..120s before Round 1 is picked — skips t=0..2s initial spawn/shader burst)
        if self.rounds_completed == 0 && (2.0..=120.0).contains(&game_time) {
            return true;
        }

        // While dead or within 45s of respawning -> probe (covers every possible post-death augment pick)
        if is_dead {
            return true;
        }
        if let Some(until) = self.window_until {
            if now < until {
                return true;
            }
        }
        false
    }

    fn extend_window(&mut self, now: Instant, dur: Duration) {
        let target = now + dur;
        self.window_until = Some(match self.window_until {
            Some(prev) if prev > target => prev,
            _ => target,
        });
    }
}

/// Minimum consecutive clean foreground zero-match scans (no Tab held) required to treat an
/// unclicked modal dismissal (e.g. auto-pick timeout or ultra-fast flick) as a completed round.
pub const CLEAN_DISMISS_ADVANCE_STREAK: u8 = 5;

#[derive(Debug, Clone)]
pub struct WatcherDismissContext<'a> {
    pub dismissed_by_tracker: bool,
    pub confirmed_click: bool,
    pub clicked_slot: Option<usize>,
    pub recent_hovered_slot: Option<usize>,
    pub clean_zero_match_streak: u8,
    pub riot_foreground: bool,
    pub last_ids: &'a [Option<u32>],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WatcherDismissDecision {
    /// True -> call `AutoDetectWindowController::on_round_dismissed`;
    /// False -> call `on_unconfirmed_dismiss` (keeps 15s recovery window).
    pub advance_round: bool,
    /// Concrete augment ID to append to `picked_augments` (only set on confirmed click).
    pub picked_augment_id: Option<u32>,
}

/// Pure settlement logic run when the augment watcher loop terminates after seeing the modal.
pub fn resolve_watcher_dismiss(ctx: &WatcherDismissContext<'_>) -> WatcherDismissDecision {
    if !ctx.dismissed_by_tracker {
        return WatcherDismissDecision {
            advance_round: false,
            picked_augment_id: None,
        };
    }
    if ctx.confirmed_click {
        let chosen_slot = ctx.clicked_slot.or(ctx.recent_hovered_slot);
        let picked_augment_id =
            chosen_slot.and_then(|slot_idx| ctx.last_ids.get(slot_idx).copied().flatten());
        return WatcherDismissDecision {
            advance_round: true,
            picked_augment_id,
        };
    }
    // Clean foreground disappearance (e.g. pick timer expired or ultra-fast flick): advance round
    // so opening fountain doesn't keep polling until 120s, WITHOUT guessing picked_augments.
    if ctx.riot_foreground && ctx.clean_zero_match_streak >= CLEAN_DISMISS_ADVANCE_STREAK {
        return WatcherDismissDecision {
            advance_round: true,
            picked_augment_id: None,
        };
    }
    WatcherDismissDecision {
        advance_round: false,
        picked_augment_id: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_watcher_dismiss_handles_click_flick_timeout_and_abnormal_exit() {
        let ids = [Some(1004), Some(1022), Some(2001)];

        // 1. Confirmed direct slot click -> advances round and records picked augment
        let d1 = resolve_watcher_dismiss(&WatcherDismissContext {
            dismissed_by_tracker: true,
            confirmed_click: true,
            clicked_slot: Some(1),
            recent_hovered_slot: Some(0),
            clean_zero_match_streak: 2,
            riot_foreground: true,
            last_ids: &ids,
        });
        assert_eq!(
            d1,
            WatcherDismissDecision {
                advance_round: true,
                picked_augment_id: Some(1022),
            }
        );

        // 2. Latched flick click with recent hover slot -> records hovered slot cleanly
        let d2 = resolve_watcher_dismiss(&WatcherDismissContext {
            dismissed_by_tracker: true,
            confirmed_click: true,
            clicked_slot: None,
            recent_hovered_slot: Some(2),
            clean_zero_match_streak: 2,
            riot_foreground: true,
            last_ids: &ids,
        });
        assert_eq!(
            d2,
            WatcherDismissDecision {
                advance_round: true,
                picked_augment_id: Some(2001),
            }
        );

        // 3. Timeout / clean foreground disappearance without click -> advances round, zero pick pollution
        let d3 = resolve_watcher_dismiss(&WatcherDismissContext {
            dismissed_by_tracker: true,
            confirmed_click: false,
            clicked_slot: None,
            recent_hovered_slot: Some(0),
            clean_zero_match_streak: CLEAN_DISMISS_ADVANCE_STREAK,
            riot_foreground: true,
            last_ids: &ids,
        });
        assert_eq!(
            d3,
            WatcherDismissDecision {
                advance_round: true,
                picked_augment_id: None,
            }
        );

        // 4. Alt-tabbed / non-foreground or abnormal exit -> unconfirmed dismiss (keeps 15s recovery)
        let d4 = resolve_watcher_dismiss(&WatcherDismissContext {
            dismissed_by_tracker: true,
            confirmed_click: false,
            clicked_slot: None,
            recent_hovered_slot: Some(0),
            clean_zero_match_streak: CLEAN_DISMISS_ADVANCE_STREAK,
            riot_foreground: false,
            last_ids: &ids,
        });
        assert_eq!(
            d4,
            WatcherDismissDecision {
                advance_round: false,
                picked_augment_id: None,
            }
        );

        let d5 = resolve_watcher_dismiss(&WatcherDismissContext {
            dismissed_by_tracker: false,
            confirmed_click: true,
            clicked_slot: Some(0),
            recent_hovered_slot: Some(0),
            clean_zero_match_streak: 10,
            riot_foreground: true,
            last_ids: &ids,
        });
        assert_eq!(
            d5,
            WatcherDismissDecision {
                advance_round: false,
                picked_augment_id: None,
            }
        );
    }
}
