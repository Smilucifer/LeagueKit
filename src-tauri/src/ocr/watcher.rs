use super::{OcrAugmentResultEvent, OcrAugmentSlot};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AugmentWatchAction {
    /// Emit updated OCR results (initial match or reroll changed card IDs) and keep watching.
    EmitAndKeepWatching,
    /// Cards unchanged (still visible); no redundant IPC emit needed.
    KeepWatchingSilent,
    /// Card modal confirmed closed (2 consecutive scans < 2 matches); hide overlay and stop watching.
    DismissOverlay,
}

/// - Without a detected card click, requires 12 consecutive zero-match scans (~4.8s of completely
///   empty slots) so hesitating/thinking or reroll animations never prematurely dismiss the overlay.
#[derive(Debug, Default)]
pub struct AugmentWatchTracker {
    pub has_seen_modal: bool,
    pub last_ids: Vec<Option<u32>>,
    pub consecutive_misses: u8,
}

impl AugmentWatchTracker {
    pub fn step(&mut self, slots: &[OcrAugmentSlot]) -> AugmentWatchAction {
        self.step_with_context(slots, false, false)
    }

    pub fn step_with_context(
        &mut self,
        slots: &[OcrAugmentSlot],
        tab_held: bool,
        clicked_card_recently: bool,
    ) -> AugmentWatchAction {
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
                self.last_ids = ids;
                return AugmentWatchAction::EmitAndKeepWatching;
            }
            let mut real_change = false;
            let mut merged = self.last_ids.clone();
            for i in 0..n {
                match (self.last_ids[i], ids[i]) {
                    (Some(prev), Some(curr)) if prev != curr => {
                        merged[i] = Some(curr);
                        real_change = true;
                    }
                    (None, Some(curr)) => {
                        merged[i] = Some(curr);
                        real_change = true;
                    }
                    (Some(_prev), None) => {
                        // Transient hover/reroll occlusion on 1 of 3/4 slots: preserve prev ID
                    }
                    _ => {}
                }
            }
            self.last_ids = merged;
            if real_change {
                AugmentWatchAction::EmitAndKeepWatching
            } else {
                AugmentWatchAction::KeepWatchingSilent
            }
        } else {
            // <= 1 slot matched on raw frame: pause miss counting while Tab scoreboard is held
            if tab_held {
                return AugmentWatchAction::KeepWatchingSilent;
            }
            self.consecutive_misses = self.consecutive_misses.saturating_add(1);
            let dismiss_threshold = if clicked_card_recently {
                2
            } else if matched_count == 0 {
                4
            } else {
                // Single-slot transient drop tolerates brief animation dips (4 frames) but never locks forever
                5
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
        .filter(|(p, c)| p.matched && c.matched && p.augment_id.is_some() && p.augment_id == c.augment_id)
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

/// Smart-windowed KIWI auto-detect scheduler:
/// In KIWI (standard, extra-21, KDA cards, quests), augments are ONLY selectable at opening fountain
/// or after dying. Therefore we keep normal alive combat strictly 0% CPU / 0 captures, with NO 4-round cap:
/// 1. Opening fountain window (`game_time <= 90s` before Round 1 is picked), plus 10s reconnect grace if joining late
/// 2. Every death (`is_dead == true`) and 20s post-respawn window (`true -> false`), unlimited rounds!
#[derive(Debug, Default)]
pub struct AutoDetectWindowController {
    pub rounds_completed: u8,
    pub was_dead: bool,
    pub saw_connected: bool,
    pub window_until: Option<Instant>,
    pub cooldown_until: Option<Instant>,
}

impl AutoDetectWindowController {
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
    /// can automatically re-detect if the cards are still on screen.
    pub fn on_unconfirmed_dismiss(&mut self, now: Instant, is_dead_now: bool) {
        self.was_dead = is_dead_now;
        self.cooldown_until = Some(now + Duration::from_secs(3));
    }

    /// Manual Esc dismissal: suppress re-popping for 8s without incrementing `rounds_completed`.
    pub fn on_manual_dismiss(&mut self, now: Instant, is_dead_now: bool) {
        self.was_dead = is_dead_now;
        self.window_until = None;
        self.cooldown_until = Some(now + Duration::from_secs(8));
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
            if self.rounds_completed == 0 && game_time > 90.0 {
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

        // Open a 20s probe window on death entry OR respawn exit (unlimited rounds — covers 21-level & KDA cards!)
        if is_dead != self.was_dead {
            self.was_dead = is_dead;
            self.extend_window(now, Duration::from_secs(20));
        }

        // Opening fountain round (2..90s before Round 1 is picked — skips t=0..2s initial spawn/shader burst)
        if self.rounds_completed == 0 && (2.0..=90.0).contains(&game_time) {
            return true;
        }

        // While dead or within 20s of respawning -> probe (covers every possible post-death augment pick)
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

