use super::{HexHeroBuildDetail, OcrContext};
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
        let last_click = &mut self.last_click;
        let last_hovered = self.last_hovered;
        let recent_hover = last_hovered
            .filter(|(t, _)| t.elapsed() <= Duration::from_millis(1500))
            .map(|(_, s)| s);
        match ev {
            Some(ocr::CardClickEvent::OnSlot {
                slot,
                is_realtime_down,
            }) => {
                let slot_opt = if is_realtime_down {
                    Some(slot)
                } else {
                    last_click
                        .filter(|(t, _)| t.elapsed() <= Duration::from_secs(2))
                        .and_then(|(_, s)| s)
                        .or(recent_hover)
                        .or(Some(slot))
                };
                *last_click = Some((Instant::now(), slot_opt));
            }
            Some(ocr::CardClickEvent::FlickedAway) => {
                // Never overwrite a confirmed slot click within 2s (e.g. player picked card 0
                // then immediately left-clicked shop or minimap before the watcher dismissed).
                if last_click
                    .is_some_and(|(t, s)| s.is_some() && t.elapsed() <= Duration::from_secs(2))
                {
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
            Some(ocr::CardClickEvent::Reroll { slot }) => {
                self.pending[slot] = true;
                self.last_click = None;
                self.last_hovered = None;
            }
            None => {}
        }
    }

    // Sample clicks every 50 ms during idle waits.
    // Give a fresh pick a brief settling period before the next capture.
    pub(super) async fn sleep_sampling_clicks(
        &mut self,
        bonus: Option<&ocr::BonusReader>,
        total_ms: u64,
        rect: Option<ScreenRect>,
        card_count: usize,
    ) {
        let prev_ts = self.last_click.map(|(t, _)| t);
        let steps = (total_ms / 50).max(1);
        let mut post_click_steps = 0u32;
        for _ in 0..steps {
            if ocr::is_scoreboard_tab_held() {
                break;
            }
            if let Some(r) = rect {
                // Sample click BEFORE updating hover so a fast flick crossing another slot
                // never overwrites the pre-click hovered slot.
                self.sample(r, card_count);
                if self.has_reroll() {
                    // Wake the watcher before it can reuse the old title strip.
                    break;
                }
                if let Some(slot) = ocr::detect_cursor_card_slot_n(r, card_count) {
                    self.last_hovered = Some((Instant::now(), slot));
                }
            }
            let clicked_now = self.last_click.map(|(t, _)| t) != prev_ts;
            if clicked_now {
                post_click_steps += 1;
                if post_click_steps >= 3 {
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            if bonus.is_some_and(ocr::BonusReader::ready) && !clicked_now {
                break;
            }
        }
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

    #[test]
    fn icon_only_id_survives_repeated_build_and_bonus_updates() {
        use crate::sources::hex101::{AugmentCatalogItem, HexHeroAugmentPick};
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
        let mut event = OcrAugmentResultEvent {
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
}
