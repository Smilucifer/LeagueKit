use crate::lcu::live::{self, LiveClientSnapshot, LiveGameSnapshot};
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

/// Emit `live:client` strictly to visible consuming surfaces (`overlay-build`, `overlay-death`,
/// and `main` ONLY when visible and not occluded behind foreground `RiotWindowClass`).
pub(super) fn emit_live_client_targeted(app: &AppHandle, lc: &LiveClientSnapshot) {
    if !lc.connected {
        for label in ["main", "overlay-build", "overlay-death"] {
            let _ = app.emit_to(label, "live:client", lc);
        }
        return;
    }
    if is_window_visible(app, "overlay-build") {
        let _ = app.emit_to("overlay-build", "live:client", lc);
    }
    if is_window_visible(app, "overlay-death") || lc.is_dead || lc.economy_hint.is_some() {
        let _ = app.emit_to("overlay-death", "live:client", lc);
    }
    if is_window_visible(app, "main") && !ocr::is_riot_game_foreground() {
        let _ = app.emit_to("main", "live:client", lc);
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
    if is_window_visible(app, "main") {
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
    for label in ["overlay-build", "overlay-draft", "main"] {
        let _ = app.emit_to(label, "live:hero-build", payload);
    }
}

pub(super) fn emit_ocr_result_targeted(app: &AppHandle, ev: &OcrAugmentResultEvent) {
    let _ = app.emit_to("overlay-augments", "ocr:augment-result", ev);
    if is_window_visible(app, "main") && !ocr::is_riot_game_foreground() {
        let _ = app.emit_to("main", "ocr:augment-result", ev);
    }
}

pub(super) fn emit_ocr_clear_targeted(app: &AppHandle) {
    let _ = app.emit_to("overlay-augments", "ocr:augment-clear", true);
    if is_window_visible(app, "main") {
        let _ = app.emit_to("main", "ocr:augment-clear", true);
    }
}

/// Compare two `players` rosters ignoring 1Hz `respawn_timer` countdown jitter on other players.
pub(super) fn players_changed_structurally(
    a: &[live::LiveClientPlayerState],
    b: &[live::LiveClientPlayerState],
) -> bool {
    if a.len() != b.len() {
        return true;
    }
    a.iter().zip(b.iter()).any(|(p1, p2)| {
        p1.riot_id != p2.riot_id
            || p1.champion_name != p2.champion_name
            || p1.team != p2.team
            || p1.level != p2.level
            || p1.is_dead != p2.is_dead
            || p1.kills != p2.kills
            || p1.deaths != p2.deaths
            || p1.assists != p2.assists
            || p1.creep_score != p2.creep_score
            || p1.item_ids != p2.item_ids
    })
}

/// Alive key-milestone IPC emission policy:
/// - Dead in fountain or economy hint active: responsive 1Hz countdown & gold updates.
/// - Alive normal combat: emit ONLY on structural changes (items/tactics/advisories/augments/level),
///   next-item goal target/affordability crossing (`gold_deficit == 0`), gold jump >= 150G, or 15s clock sync.
pub(super) fn live_client_should_emit(prev: &LiveClientSnapshot, next: &LiveClientSnapshot) -> bool {
    if prev.connected != next.connected
        || prev.is_dead != next.is_dead
        || prev.owned_item_ids != next.owned_item_ids
        || prev.active_level != next.active_level
        || prev.tactics != next.tactics
        || prev.build_advisories != next.build_advisories
        || prev.picked_augments != next.picked_augments
        || prev.active_archetype_key != next.active_archetype_key
        || prev.archetype_switch_notice != next.archetype_switch_notice
        || prev.death_audit_count != next.death_audit_count
        || prev.current_round != next.current_round
        || prev.economy_hint != next.economy_hint
        || prev.stat_warnings != next.stat_warnings
        || players_changed_structurally(&prev.players, &next.players)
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
        let target_rect = overlay::compute_overlay_rect(anchor, norm);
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
        if let Some(tray) = app.tray_by_id("leaguekit-tray") {
            let tip = if check.found && !check.overlay_compatible {
                concat!(
                    "LeagueKit v",
                    env!("CARGO_PKG_VERSION"),
                    " · 警告：游戏为全屏独占，请切无边框以显示悬浮窗"
                )
            } else {
                concat!("LeagueKit v", env!("CARGO_PKG_VERSION"))
            };
            let _ = tray.set_tooltip(Some(tip));
        }
    });
}
