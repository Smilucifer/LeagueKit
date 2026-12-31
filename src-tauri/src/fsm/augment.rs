use super::{BigDataStageSnapshot, HexHeroBuildDetail, LiveClientSnapshot, OcrContext};
use crate::ocr::{self, AugmentWatchAction, OcrAugmentResultEvent};
use crate::overlay::ScreenRect;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct ClickTracker {
    pub last_hovered: Option<(Instant, usize)>,
    pub last_click: Option<(Instant, Option<usize>)>,
    button_down: bool,
    pending: [bool; 4],
}

impl ClickTracker {
    pub(super) fn recent_pick(&self) -> bool {
        self.last_click
            .is_some_and(|(at, _)| at.elapsed() <= Duration::from_secs(4))
    }

    pub(super) fn has_reroll(&self) -> bool {
        self.pending.contains(&true)
    }

    pub(super) fn invalidate_rerolls(
        &mut self,
        tracker: &mut ocr::AugmentWatchTracker,
        bonus: &mut ocr::BonusReader,
    ) {
        for (i, pending) in std::mem::take(&mut self.pending).into_iter().enumerate() {
            if pending {
                tracker.reroll(i);
                bonus.invalidate_slot(i);
            }
        }
    }

    pub(super) fn pause_input(&mut self) {
        ocr::reset_mouse_click_latch();
        self.button_down = true;
        self.last_hovered = None;
    }

    pub(super) fn sample(&mut self, rect: ScreenRect, count: usize) {
        let event = ocr::input::poll_card_press(rect, count, &mut self.button_down);
        self.record(event);
    }

    fn record(&mut self, ev: Option<ocr::CardClickEvent>) {
        let Some(ev) = ev else { return };
        let last_click = &mut self.last_click;
        // A latched edge can reuse a confirmed slot, but assigning a new time
        // to that slot would make an old click appear to follow a manual save.
        let confirmed =
            last_click.is_some_and(|(t, s)| s.is_some() && t.elapsed() <= Duration::from_secs(2));
        let last_hovered = self.last_hovered;
        let recent_hover = last_hovered
            .filter(|(t, _)| t.elapsed() <= Duration::from_millis(1500))
            .map(|(_, s)| s);
        match ev {
            ocr::CardClickEvent::OnSlot {
                slot,
                is_realtime_down,
            } => {
                let picked = if is_realtime_down {
                    slot
                } else if confirmed {
                    return;
                } else {
                    recent_hover.unwrap_or(slot)
                };
                *last_click = Some((Instant::now(), Some(picked)));
            }
            ocr::CardClickEvent::FlickedAway => {
                // Never overwrite a confirmed slot click within 2s (e.g. player picked card 0
                // then immediately left-clicked shop or minimap before the watcher dismissed).
                if confirmed {
                    return;
                }
                // Fast click-and-flick: require a tight <=350ms hover window so hovering a card
                // earlier and then clicking Reroll/Hide never misattributes a pick.
                let tight_hover = last_hovered
                    .filter(|(t, _)| t.elapsed() <= Duration::from_millis(350))
                    .map(|(_, s)| s);
                if let Some(hovered_slot) = tight_hover {
                    *last_click = Some((Instant::now(), Some(hovered_slot)));
                }
            }
            ocr::CardClickEvent::Reroll { slot } => {
                self.pending[slot] = true;
                self.last_click = None;
                self.last_hovered = None;
            }
        }
    }

    // Sample clicks every 50 ms during idle waits.
    // Give a fresh pick or reroll a brief 150ms settling window before the next capture.
    pub(super) async fn sleep_sampling_clicks(
        &mut self,
        bonus: Option<&ocr::BonusReader>,
        total_ms: u64,
        rect: Option<ScreenRect>,
        card_count: usize,
    ) {
        let prev_ts = self.last_click.map(|(t, _)| t);
        let mut prev_pending = self.pending;
        let mut remaining = (total_ms / 50).max(1);
        let mut post_click_steps = 0u32;
        let mut post_reroll_steps = 0u32;
        while remaining > 0 {
            remaining -= 1;
            if ocr::is_scoreboard_tab_held() {
                break;
            }
            if let Some(r) = rect {
                // Sample click BEFORE updating hover so a fast flick crossing another slot
                // never overwrites the pre-click hovered slot.
                self.sample(r, card_count);
                if self.pending != prev_pending {
                    prev_pending = self.pending;
                    if post_reroll_steps < 6 {
                        // Give each newly rerolled slot ~150ms of flip-animation settle time
                        // (bounded to 300ms total across rapid consecutive rerolls).
                        remaining = 2;
                    }
                }
                if self.has_reroll() {
                    post_reroll_steps += 1;
                }
                if let Some(slot) = ocr::detect_cursor_card_slot_n(r, card_count) {
                    self.last_hovered = Some((Instant::now(), slot));
                }
            }
            let clicked_now = self.last_click.is_some_and(|(t, _)| Some(t) != prev_ts);
            if clicked_now {
                post_click_steps += 1;
                if post_click_steps >= 3 {
                    break;
                }
            } else {
                post_click_steps = 0;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            if bonus.is_some_and(ocr::BonusReader::ready) && !clicked_now && post_reroll_steps == 0
            {
                break;
            }
        }
    }
}

/// Adaptive watcher poll cadence:
/// - 150ms while a reroll/partial slot is settling or immediately after a card pick
/// - 300ms on static confirmed modals (0 ONNX via StripFingerprint skip)
/// - 350ms during unclicked disappearance countdown to preserve ~1.75s-2.45s occlusion tolerance
pub(super) fn watcher_wait_ms(
    can_skip_titles: bool,
    has_pending_reroll: bool,
    visible: bool,
    clicked_recently: bool,
) -> u64 {
    if (visible && (has_pending_reroll || !can_skip_titles)) || clicked_recently {
        150
    } else if can_skip_titles {
        300
    } else {
        350
    }
}

/// A fingerprint is a fast approximation. Periodically verify even a
/// fully identified modal, so a missed input cannot freeze an old card.
pub(super) fn may_reuse(last_read: Option<Instant>, now: Instant) -> bool {
    last_read.is_some_and(|at| now.saturating_duration_since(at) < Duration::from_secs(3))
}

pub(super) fn build_changed(
    previous: &Option<Arc<HexHeroBuildDetail>>,
    current: &Option<Arc<HexHeroBuildDetail>>,
) -> bool {
    match (previous, current) {
        (Some(old), Some(new)) => !Arc::ptr_eq(old, new),
        (None, None) => false,
        _ => true,
    }
}

/// Error and empty frames carry a placeholder layout. Never reinterpret a
/// latched click with their geometry, especially after a four-card modal.
pub(super) fn click_layout(previous: usize, count: u8, visible: bool) -> usize {
    if visible && matches!(count, 3 | 4) {
        count as usize
    } else {
        previous
    }
}

pub(super) fn should_publish(
    action: AugmentWatchAction,
    visible: bool,
    scores_changed: bool,
) -> bool {
    match action {
        AugmentWatchAction::EmitAndKeepWatching => visible,
        AugmentWatchAction::KeepWatchingSilent => visible && scores_changed,
        AugmentWatchAction::DismissOverlay => false,
    }
}

pub(super) fn scoring_round(lc: &LiveClientSnapshot, completed: u8) -> u8 {
    if lc.current_round > 0 {
        lc.current_round
    } else {
        // OCR can open before the first live sample.
        ocr::tactics::infer_current_round(completed, lc.active_level, lc.game_time, None)
    }
}

/// Read all live scoring inputs from one committed snapshot. Ignore newer
/// timestamps, gold ticks and pending grants that do not change a score.
pub(super) fn refresh_scoring_context(
    ctx: &mut Arc<OcrContext>,
    lc: &LiveClientSnapshot,
    completed: u8,
    stages: &Arc<BigDataStageSnapshot>,
) -> bool {
    let round = scoring_round(lc, completed);
    if Arc::ptr_eq(stages, &ctx.big_data)
        && round == ctx.current_round
        && ctx.picked_augments == lc.picked_augments
        && ctx.owned_items == lc.owned_item_ids
        && ctx.tactics == lc.tactics
    {
        return false;
    }
    let ctx = Arc::make_mut(ctx);
    ctx.current_round = round;
    ctx.big_data = Arc::clone(stages);
    ctx.picked_augments.clone_from(&lc.picked_augments);
    ctx.owned_items.clone_from(&lc.owned_item_ids);
    ctx.tactics.clone_from(&lc.tactics);
    true
}

/// Use the final resolved IDs, including icon recoveries. Re-matching raw
/// strings can choose a different card when an original title was ambiguous.
pub(super) fn rescore(
    ctx: &OcrContext,
    event: &mut OcrAugmentResultEvent,
    build: Option<&HexHeroBuildDetail>,
    bodies: &[String],
) {
    event.current_round = ctx.current_round;
    event.big_data_matches = ctx.big_data.high_matches;
    event.enemy_summary = ctx
        .tactics
        .as_ref()
        .map(|t| format!("{}（{}）", t.enemy_summary, t.enemy_damage_hint));
    event.self_archetype_label = ctx.tactics.as_ref().map(|t| t.self_archetype_label.clone());
    let titles = event.slots.iter().map(|s| s.raw_text.clone()).collect();
    let matched: Vec<_> = event
        .slots
        .iter()
        .map(|slot| {
            let id = slot.augment_id.filter(|_| slot.matched)?;
            Some((ctx.hex_data.catalog.get(&id)?, slot.match_confidence))
        })
        .collect();
    event.slots = ocr::resolve_ocr_slots_with_prematched(
        titles,
        &matched,
        &[],
        bodies,
        &ctx.hex_data,
        build,
        &ctx.owned_items,
        ctx.tactics.as_ref(),
        &ctx.special_rules,
        event.current_round,
        &ctx.big_data,
        &ctx.ddragon,
    );
}

pub(super) fn annotate_picks(
    ctx: &OcrContext,
    event: &mut OcrAugmentResultEvent,
    build: Option<&HexHeroBuildDetail>,
) {
    ocr::apply_dual_augment_combo_boost(
        &mut event.slots,
        &ctx.picked_augments,
        build,
        &ctx.hex_data,
    );
    ocr::apply_personal_augment_memory(&mut event.slots, &ctx.personal_aug_map);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_invalidate_reuse_before_a_rapid_pick() {
        let mut c = ClickTracker::default();
        c.record(Some(ocr::CardClickEvent::Reroll { slot: 2 }));
        assert!(c.has_reroll());
        assert!(c.last_click.is_none());
        c.record(Some(ocr::CardClickEvent::OnSlot {
            slot: 2,
            is_realtime_down: true,
        }));
        assert!(c.has_reroll());
        assert_eq!(c.last_click.unwrap().1, Some(2));
        let at = Instant::now();
        assert!(may_reuse(Some(at), at + Duration::from_secs(2)));
        assert!(!may_reuse(Some(at), at + Duration::from_secs(3)));
        assert!(!may_reuse(None, at));
    }

    #[test]
    fn reusing_a_confirmed_slot_keeps_its_pre_correction_timestamp() {
        let saved = Instant::now();
        let original = (saved - Duration::from_millis(50), Some(1));
        let mut clicks = ClickTracker {
            last_click: Some(original),
            last_hovered: Some((saved, 2)),
            ..Default::default()
        };
        clicks.record(Some(ocr::CardClickEvent::OnSlot {
            slot: 2,
            is_realtime_down: false,
        }));
        assert_eq!(clicks.last_click, Some(original));
        clicks.record(Some(ocr::CardClickEvent::FlickedAway));
        assert_eq!(clicks.last_click, Some(original));

        // A newly observed press still supersedes the previous slot immediately.
        clicks.record(Some(ocr::CardClickEvent::OnSlot {
            slot: 2,
            is_realtime_down: true,
        }));
        let (at, slot) = clicks.last_click.unwrap();
        assert!(at >= saved);
        assert_eq!(slot, Some(2));
    }

    #[test]
    fn only_a_visible_frame_may_change_click_geometry() {
        assert_eq!(click_layout(3, 4, true), 4);
        assert_eq!(click_layout(4, 3, false), 4);
        assert_eq!(click_layout(4, 3, true), 3);
        assert!(!should_publish(
            AugmentWatchAction::EmitAndKeepWatching,
            false,
            true
        ));
    }

    fn icon_only_cards() -> (OcrContext, OcrAugmentResultEvent) {
        use crate::sources::hex101::AugmentCatalogItem;
        let mut ctx = OcrContext {
            current_round: 2,
            ..Default::default()
        };
        let hex = Arc::make_mut(&mut ctx.hex_data);
        for id in [1, 2, 3] {
            hex.catalog.insert(
                id,
                AugmentCatalogItem {
                    id,
                    name: format!("augment-{id}"),
                    level: "kGold".into(),
                    name_en: String::new(),
                    level_zh: "金色".into(),
                    tooltip: String::new(),
                    icon_url: String::new(),
                    small_icon_url: String::new(),
                },
            );
        }
        let slots = ocr::resolve_ocr_slots_with_overrides(
            vec![String::new(); 3],
            &[Some((1, 0.99)), Some((2, 0.98)), Some((3, 0.97))],
            &[],
            hex,
            None,
            &[],
            None,
            &[],
            1,
            &ctx.big_data,
            &ctx.ddragon,
        );
        let event = OcrAugmentResultEvent {
            timestamp_ms: 0,
            elapsed_ms: 0,
            source: "test".into(),
            window_found: true,
            hero_champion_id: 1,
            current_round: 1,
            big_data_matches: 0,
            enemy_summary: None,
            self_archetype_label: None,
            error: None,
            card_count: 3,
            slots,
        };
        (ctx, event)
    }

    #[test]
    fn scoring_uses_the_published_round_until_the_next_live_update() {
        let mut ctx = Arc::new(OcrContext::default());
        let stages = ctx.big_data.clone();
        let mut lc = LiveClientSnapshot {
            connected: true,
            current_round: 5,
            ..Default::default()
        };
        assert!(refresh_scoring_context(&mut ctx, &lc, 4, &stages));
        assert!(!refresh_scoring_context(&mut ctx, &lc, 5, &stages));
        assert_eq!(ctx.current_round, 5);
        lc.current_round = 6;
        assert!(refresh_scoring_context(&mut ctx, &lc, 5, &stages));
        assert_eq!(ctx.current_round, 6);

        // OCR can still start before Live Client Data becomes available.
        let empty = LiveClientSnapshot::default();
        assert!(refresh_scoring_context(&mut ctx, &empty, 1, &stages));
        assert_eq!(ctx.current_round, 2);
    }

    #[test]
    fn static_cards_ignore_pending_only_updates_but_refresh_a_sixth_combo_partner() {
        use crate::sources::hex101::HexAugmentCombo;
        let (ctx, mut event) = icon_only_cards();
        let stages = ctx.big_data.clone();
        let mut ctx = Arc::new(ctx);
        let mut lc = LiveClientSnapshot {
            pending_transmutes: vec![1243],
            augment_revision: 1,
            ..Default::default()
        };
        assert!(!refresh_scoring_context(&mut ctx, &lc, 1, &stages));
        let build = HexHeroBuildDetail {
            augment_combos: vec![HexAugmentCombo {
                augment_ids: [1, 9],
                sample_count: 3000,
                pick_rate: 0.2,
                win_rate: 0.7,
            }],
            ..Default::default()
        };
        for (held, expected) in [(6, Some("#9")), (5, None)] {
            lc.augment_revision += 1;
            lc.picked_augments = (4..4 + held).collect();
            assert!(refresh_scoring_context(&mut ctx, &lc, 1, &stages));
            rescore(&ctx, &mut event, Some(&build), &[]);
            annotate_picks(&ctx, &mut event, Some(&build));
            assert_eq!(event.slots[0].combo_partner_name.as_deref(), expected);
        }
    }

    #[test]
    fn static_cards_follow_committed_conversions_items_and_labels() {
        use crate::lcu::live::LiveClientPlayerState;
        use ocr::tactics::{analyze_live_team_tactics, apply_stat_conversion_augments_to_tactics};

        let (mut ctx, mut event) = icon_only_cards();
        let catalog = &mut Arc::make_mut(&mut ctx.hex_data).catalog;
        catalog.get_mut(&1).unwrap().tooltip = "攻击速度".into();
        catalog.get_mut(&2).unwrap().tooltip = "生命值".into();
        let player = LiveClientPlayerState {
            riot_id: "me".into(),
            champion_name: "拉克丝".into(),
            team: "ORDER".into(),
            is_dead: false,
            respawn_timer: 0.0,
            item_ids: vec![],
        };
        let mage =
            analyze_live_team_tactics(&[player], "me", 99, "拉克丝", &[], &ctx.ddragon).unwrap();
        ctx.tactics = Some(mage.clone());
        let mut lc = LiveClientSnapshot {
            connected: true,
            tactics: Some(mage.clone()),
            ..Default::default()
        };
        let stages = ctx.big_data.clone();
        let mut ctx = Arc::new(ctx);
        assert!(!refresh_scoring_context(&mut ctx, &lc, 1, &stages));
        rescore(&ctx, &mut event, None, &[]);
        assert_eq!(event.slots[0].verdict, "conflict");

        lc.picked_augments.push(1206);
        let tactics = lc.tactics.as_mut().unwrap();
        apply_stat_conversion_augments_to_tactics(tactics, &lc.picked_augments);
        assert!(refresh_scoring_context(&mut ctx, &lc, 1, &stages));
        rescore(&ctx, &mut event, None, &[]);
        assert_eq!(ctx.picked_augments, [1206]);
        assert_ne!(event.slots[0].verdict, "conflict");

        let tactics = lc.tactics.as_mut().unwrap();
        tactics.self_archetype_label = "拉克丝·物理流".into();
        tactics.enemy_summary = "2坦".into();
        assert!(refresh_scoring_context(&mut ctx, &lc, 1, &stages));
        rescore(&ctx, &mut event, None, &[]);
        assert_eq!(event.self_archetype_label.as_deref(), Some("拉克丝·物理流"));
        assert_eq!(event.enemy_summary.as_deref(), Some("2坦（均衡）"));

        lc.owned_item_ids.push(3084);
        assert!(refresh_scoring_context(&mut ctx, &lc, 1, &stages));
        rescore(&ctx, &mut event, None, &[]);
        assert!(event.slots[1].synergy_reason.contains("心之钢"));
        lc.live_sequence += 1;
        lc.updated_at_ms += 1000;
        lc.current_gold += 2.0;
        assert!(!refresh_scoring_context(&mut ctx, &lc, 1, &stages));

        lc.picked_augments.clear();
        lc.tactics = Some(mage);
        assert!(refresh_scoring_context(&mut ctx, &lc, 1, &stages));
        rescore(&ctx, &mut event, None, &[]);
        assert!(ctx.picked_augments.is_empty());
        assert_eq!(event.slots[0].verdict, "conflict");
        lc.tactics = None;
        assert!(refresh_scoring_context(&mut ctx, &lc, 1, &stages));
        rescore(&ctx, &mut event, None, &[]);
        assert_eq!(event.enemy_summary, None);
        assert_eq!(event.self_archetype_label, None);
    }

    #[test]
    fn icon_only_id_survives_repeated_build_and_bonus_updates() {
        use crate::sources::hex101::HexHeroAugmentPick;
        let (ctx, mut event) = icon_only_cards();
        let mut build = HexHeroBuildDetail::default();
        build.augments.push(HexHeroAugmentPick {
            augment_id: 2,
            rank: 1,
            level: "kGold".into(),
            tier: "S".into(),
            grade: "S".into(),
            pick_rate: 0.7,
        });
        assert_eq!(event.slots[1].hero_grade, None);
        for _ in 0..2 {
            rescore(
                &ctx,
                &mut event,
                Some(&build),
                &["".into(), "500金币".into()],
            );
            assert_eq!(event.current_round, 2);
            let slot = &event.slots[1];
            assert_eq!(slot.augment_id, Some(2));
            assert_eq!(slot.hero_grade.as_deref(), Some("S"));
            assert_eq!(slot.bonus_gold_value, 500);
            assert!(slot.is_best_pick);
        }
        rescore(&ctx, &mut event, None, &[]);
        assert_eq!(event.slots[1].hero_grade, None);
        assert_eq!(event.slots[1].bonus_gold_value, 0);
    }

    #[test]
    fn unchanged_cards_publish_score_updates_without_another_recognition() {
        use AugmentWatchAction::*;
        let old = Some(Arc::new(HexHeroBuildDetail::default()));
        let new = Some(Arc::new(HexHeroBuildDetail::default()));
        assert!(!build_changed(&old, &old.clone()));
        assert!(build_changed(&None, &new));
        assert!(build_changed(&old, &new));
        assert!(should_publish(KeepWatchingSilent, true, true));
        assert!(!should_publish(KeepWatchingSilent, false, true));
        assert!(!should_publish(KeepWatchingSilent, true, false));
        assert!(!should_publish(DismissOverlay, true, true));
        assert!(should_publish(EmitAndKeepWatching, true, false));
    }

    #[test]
    fn watcher_wait_ms_accelerates_reroll_and_preserves_unclicked_dismiss_tolerance() {
        assert_eq!(watcher_wait_ms(false, true, true, false), 150);
        assert_eq!(watcher_wait_ms(false, false, true, false), 150);
        assert_eq!(watcher_wait_ms(false, false, false, true), 150);
        assert_eq!(watcher_wait_ms(true, false, true, false), 300);
        assert_eq!(watcher_wait_ms(false, false, false, false), 350);
        assert_eq!(watcher_wait_ms(false, true, false, false), 350);
    }
}
