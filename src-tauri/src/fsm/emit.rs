use crate::lcu::live::{LiveClientSnapshot, LiveGameSnapshot};
use crate::lcu::GameflowPhase;
use crate::ocr::{self, OcrAugmentResultEvent};
use crate::overlay::{self, OverlayBox, ScreenRect};
use serde::Serialize;
use std::collections::HashMap;
use tauri::{AppHandle, Emitter, Manager};

pub(super) fn is_window_visible(app: &AppHandle, label: &str) -> bool {
    app.get_webview_window(label)
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false)
}

/// Fraction of `main_rect`'s area overlapped by `game_rect` (0.0 on dual-monitor side-by-side,
/// ~1.0 when borderless LoL covers `main` on the same monitor).
pub(super) fn rect_overlap_ratio(main_rect: ScreenRect, game_rect: ScreenRect) -> f64 {
    let mw = main_rect.width.max(0) as i64;
    let mh = main_rect.height.max(0) as i64;
    let main_area = mw * mh;
    if main_area <= 0 {
        return 1.0;
    }
    let m_r = main_rect.x as i64 + mw;
    let m_b = main_rect.y as i64 + mh;
    let g_r = game_rect.x as i64 + game_rect.width.max(0) as i64;
    let g_b = game_rect.y as i64 + game_rect.height.max(0) as i64;

    let inter_w = (m_r.min(g_r) - (main_rect.x as i64).max(game_rect.x as i64)).max(0);
    let inter_h = (m_b.min(g_b) - (main_rect.y as i64).max(game_rect.y as i64)).max(0);
    ((inter_w * inter_h) as f64) / (main_area as f64)
}

/// Returns `true` ONLY when `main` is hidden, minimized, or genuinely covered (>= 50% area)
/// behind foreground `RiotWindowClass` on the same monitor.
/// On dual-monitor setups where LoL runs on Monitor 1 and LeagueKit `main` sits visibly on Monitor 2,
/// overlap is 0% -> returns `false` so Monitor 2 stays live-updated without requiring Alt-Tab!
pub(super) fn is_main_occluded_by_game(app: &AppHandle) -> bool {
    is_main_occluded_by_game_with_rect(app, None)
}

/// Same as `is_main_occluded_by_game`, optionally reusing a pre-fetched `game_rect`
/// from the 100ms FSM tick (`Some(opt_rect)`) to eliminate duplicate Win32 `FindWindowW` calls.
pub(super) fn is_main_occluded_by_game_with_rect(
    app: &AppHandle,
    cached_game_rect: Option<Option<ScreenRect>>,
) -> bool {
    let Some(win) = app.get_webview_window("main") else {
        return true;
    };
    if !win.is_visible().unwrap_or(false) || win.is_minimized().unwrap_or(false) {
        return true;
    }
    if !ocr::is_riot_game_foreground() {
        return false;
    }
    let game_rect_opt = match cached_game_rect {
        Some(r) => r,
        None => overlay::find_riot_game_client_rect(),
    };
    let Some(game_rect) = game_rect_opt else {
        return false;
    };
    let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) else {
        return false;
    };
    let main_rect = ScreenRect {
        x: pos.x,
        y: pos.y,
        width: size.width as i32,
        height: size.height as i32,
    };
    rect_overlap_ratio(main_rect, game_rect) >= 0.50
}

/// Emit lightweight preview flag to all overlay surfaces so standby preview placeholders
/// render cleanly even when out of game (`phase == None`).
pub fn emit_overlay_preview(app: &AppHandle, active: bool) {
    for label in overlay::OVERLAY_LABELS {
        let _ = app.emit_to(label, "overlay:preview", active);
    }
}

/// Emit `live:client` strictly to consuming overlay surfaces (`overlay-build` and `overlay-death`).
/// `main` and `overlay-augments` do not consume live client telemetry.
pub(super) fn emit_live_client_targeted(app: &AppHandle, lc: &LiveClientSnapshot, loadout_changed: bool) {
    if loadout_changed {
        let _ = app.emit_to("main", "live:augment-status", lc.augment_status());
    }
    if !lc.connected {
        for label in ["overlay-build", "overlay-death"] {
            let _ = app.emit_to(label, "live:client", lc);
        }
        return;
    }
    // A player may switch to the main window to correct a transmute while
    // the game HUD is hidden. Update it before the next F6 reveal.
    if loadout_changed || is_window_visible(app, "overlay-build") {
        let _ = app.emit_to("overlay-build", "live:client", lc);
    }
    if is_window_visible(app, "overlay-death") || lc.is_dead || lc.economy_hint.is_some() {
        let _ = app.emit_to("overlay-death", "live:client", lc);
    }
}

/// Emit `live:snapshot` strictly to surfaces that consume roster/draft state.
pub(super) fn emit_live_snapshot_targeted(app: &AppHandle, snap: &LiveGameSnapshot) {
    if snap.phase == GameflowPhase::None || snap.phase == GameflowPhase::Disconnected {
        for label in ["main", "overlay-draft", "overlay-players", "overlay-build"] {
            let _ = app.emit_to(label, "live:snapshot", snap);
        }
        return;
    }
    if !is_main_occluded_by_game(app) {
        let _ = app.emit_to("main", "live:snapshot", snap);
    }
    if snap.phase == GameflowPhase::ChampSelect || is_window_visible(app, "overlay-draft") {
        let _ = app.emit_to("overlay-draft", "live:snapshot", snap);
    }
    if is_window_visible(app, "overlay-players") {
        let _ = app.emit_to("overlay-players", "live:snapshot", snap);
    }
    if is_window_visible(app, "overlay-build") {
        let _ = app.emit_to("overlay-build", "live:snapshot", snap);
    }
}

/// Emit `live:hero-build` strictly to surfaces that render hero build guides.
pub(super) fn emit_hero_build_targeted<T: Serialize + Clone>(app: &AppHandle, payload: &T) {
    for label in ["overlay-build", "overlay-draft"] {
        let _ = app.emit_to(label, "live:hero-build", payload);
    }
}

pub(super) fn emit_ocr_result_targeted(app: &AppHandle, ev: &OcrAugmentResultEvent) {
    let _ = app.emit_to("overlay-augments", "ocr:augment-result", ev);
}

pub(super) fn emit_ocr_clear_targeted(app: &AppHandle) {
    let _ = app.emit_to("overlay-augments", "ocr:augment-clear", true);
}

/// Alive key-milestone IPC emission policy:
/// - Dead in fountain or economy hint active: responsive 1Hz countdown & gold updates.
/// - Alive normal combat: emit ONLY on local player / derived tactical changes
///   (owned items, tactics, build advisories, augments, level, next-item goal target/affordability
///   crossing, gold jump >= 150G, or 15s clock sync). Other players' live CS/KDA/level/starter-item
///   churn never triggers redundant overlay or second-monitor repaints unless it actually changes
///   `tactics` or `build_advisories`.
pub(super) fn live_client_should_emit(prev: &LiveClientSnapshot, next: &LiveClientSnapshot) -> bool {
    if prev.connected != next.connected
        || prev.active_champion_id != next.active_champion_id
        || prev.is_dead != next.is_dead
        || prev.owned_item_ids != next.owned_item_ids
        || prev.active_level != next.active_level
        || prev.tactics != next.tactics
        || prev.build_advisories != next.build_advisories
        || prev.picked_augments != next.picked_augments
        || prev.augment_revision != next.augment_revision
        || prev.can_correct_augments != next.can_correct_augments
        || prev.active_archetype_key != next.active_archetype_key
        || prev.archetype_switch_notice != next.archetype_switch_notice
        || prev.death_audit_count != next.death_audit_count
        || prev.current_round != next.current_round
        || prev.economy_hint != next.economy_hint
        || prev.stat_warnings != next.stat_warnings
    {
        return true;
    }

    // Check next_item_goal target change OR affordability threshold crossing (gold_deficit == 0)
    let goal_milestone = match (&prev.next_item_goal, &next.next_item_goal) {
        (None, None) => false,
        (Some(g1), Some(g2)) => {
            g1.item_id != g2.item_id || (g1.gold_deficit == 0) != (g2.gold_deficit == 0)
        }
        _ => true,
    };
    if goal_milestone {
        return true;
    }

    if next.is_dead || prev.is_dead || next.economy_hint.is_some() {
        return (prev.respawn_timer - next.respawn_timer).abs() >= 0.4
            || (prev.current_gold - next.current_gold).abs() >= 10.0;
    }

    // Alive & normal combat: zero 1Hz passive-gold repaint churn over borderless LoL!
    (prev.current_gold - next.current_gold).abs() >= 150.0
        || (next.game_time - prev.game_time).abs() >= 15.0
}

#[derive(Default)]
pub(super) struct OverlaySyncTracker {
    applied: HashMap<&'static str, Option<(ScreenRect, u64)>>,
}

impl OverlaySyncTracker {
    pub(super) fn sync_show(
        &mut self,
        app: &AppHandle,
        label: &'static str,
        anchor: ScreenRect,
        norm: &OverlayBox,
        layout_ver: u64,
    ) -> bool {
        if !norm.enabled {
            self.sync_hide(app, label);
            return false;
        }
        let target_rect = overlay::compute_overlay_rect_for_label(label, anchor, norm);
        let key = Some((target_rect, layout_ver));
        if self.applied.get(label) == Some(&key) {
            return true;
        }
        let shown = overlay::position_and_show_overlay(app, label, anchor, norm);
        self.applied.insert(label, if shown { key } else { None });
        shown
    }

    pub(super) fn sync_hide(&mut self, app: &AppHandle, label: &'static str) {
        if self.applied.get(label).copied().flatten().is_some()
            || !self.applied.contains_key(label)
        {
            overlay::hide_overlay(app, label);
            self.applied.insert(label, None);
        }
    }

    pub(super) fn hide_all(&mut self, app: &AppHandle) {
        for label in overlay::OVERLAY_LABELS {
            self.sync_hide(app, label);
        }
    }

    pub(super) fn invalidate(&mut self) {
        self.applied.clear();
    }
}

pub(super) fn spawn_tray_window_mode_advisory(app: AppHandle, install_dir: Option<std::path::PathBuf>) {
    tauri::async_runtime::spawn(async move {
        let Ok(check) = tokio::task::spawn_blocking(move || {
            let _prio = ocr::BgThreadPriorityGuard::enter();
            overlay::check_game_window_mode_with_install_dir(install_dir.as_ref())
        })
        .await
        else {
            return;
        };
        let _ = app.emit_to("main", "window-mode:update", &check);
        crate::tray::update_warning(&app, check.found && !check.overlay_compatible);
    });
}
