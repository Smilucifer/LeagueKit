use crate::lcu::ws::{self, LcuWsEvent};
use crate::lcu::{self, ConnectionSnapshot, GameflowPhase, LcuCredentials};
use crate::overlay::hotkeys::{HotkeyAction, HotkeyManager};
use crate::overlay::{self, OverlayBox, OverlayLayoutConfig, ScreenRect};
use crate::sources::ddragon::DDragonCatalog;
use crate::sources::hex101::HexDataSnapshot;
use crate::storage::MatchStorage;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, RwLock};
use tokio::task::JoinHandle;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayStateEvent {
    pub preview_active: bool,
    pub preview_remaining_sec: u64,
    pub visible_surfaces: Vec<String>,
    pub phase: GameflowPhase,
    pub game_window_found: bool,
    pub side_overlays_visible: bool,
    pub augments_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrTriggerEvent {
    pub timestamp_ms: u64,
    pub phase: GameflowPhase,
    pub preview: bool,
}

pub struct AppRuntimeState {
    pub connection: RwLock<ConnectionSnapshot>,
    pub lcu_creds: RwLock<Option<LcuCredentials>>,
    pub layout: RwLock<OverlayLayoutConfig>,
    pub preview_until: RwLock<Option<Instant>>,
    pub augments_until: RwLock<Option<Instant>>,
    pub side_overlays_visible: AtomicBool,
    pub layout_version: AtomicU64,
    pub hotkeys: Arc<HotkeyManager>,
    pub storage: Arc<MatchStorage>,
    pub ddragon: RwLock<DDragonCatalog>,
    pub hex_data: RwLock<HexDataSnapshot>,
}

impl AppRuntimeState {
    pub fn new(hotkey_tx: mpsc::UnboundedSender<HotkeyAction>) -> Self {
        let layout = overlay::load_layout_config();
        let hotkeys = Arc::new(HotkeyManager::start(
            layout.ocr_hotkey.clone(),
            layout.toggle_side_hotkey.clone(),
            hotkey_tx,
        ));
        let storage = MatchStorage::open_default().unwrap_or_else(|e| {
            tracing::warn!("Falling back to in-memory SQLite storage: {e}");
            MatchStorage::open_in_memory().expect("in-memory sqlite")
        });
        Self {
            connection: RwLock::new(ConnectionSnapshot::default()),
            lcu_creds: RwLock::new(None),
            layout: RwLock::new(layout),
            preview_until: RwLock::new(None),
            augments_until: RwLock::new(None),
            side_overlays_visible: AtomicBool::new(true),
            layout_version: AtomicU64::new(1),
            hotkeys,
            storage: Arc::new(storage),
            ddragon: RwLock::new(DDragonCatalog::default()),
            hex_data: RwLock::new(HexDataSnapshot::default()),
        }
    }

    pub fn bump_layout_version(&self) {
        self.layout_version.fetch_add(1, Ordering::Relaxed);
    }
}

pub async fn cancel_preview_and_hide_all(app: &AppHandle, state: &AppRuntimeState) {
    {
        let mut guard = state.preview_until.write().await;
        *guard = None;
    }
    {
        let mut guard = state.augments_until.write().await;
        *guard = None;
    }
    state.hotkeys.set_escape_armed(false);
    state.bump_layout_version();
    overlay::hide_all_overlays(app);
    let phase = state.connection.read().await.phase.clone();
    let _ = app.emit(
        "overlay:state",
        OverlayStateEvent {
            preview_active: false,
            preview_remaining_sec: 0,
            visible_surfaces: Vec::new(),
            phase,
            game_window_found: overlay::find_riot_game_client_rect().is_some(),
            side_overlays_visible: state.side_overlays_visible.load(Ordering::Relaxed),
            augments_active: false,
        },
    );
}

#[derive(Default)]
struct OverlaySyncTracker {
    applied: HashMap<&'static str, Option<(ScreenRect, u64)>>,
}

impl OverlaySyncTracker {
    fn sync_show(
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

    fn sync_hide(&mut self, app: &AppHandle, label: &'static str) {
        if self.applied.get(label).copied().flatten().is_some()
            || !self.applied.contains_key(label)
        {
            overlay::hide_overlay(app, label);
            self.applied.insert(label, None);
        }
    }

    fn hide_all(&mut self, app: &AppHandle) {
        for label in overlay::OVERLAY_LABELS {
            self.sync_hide(app, label);
        }
    }

    fn invalidate(&mut self) {
        self.applied.clear();
    }
}

fn update_tray_window_mode_advisory(app: &AppHandle, install_dir: Option<&std::path::PathBuf>) {
    let check = overlay::check_game_window_mode_with_install_dir(install_dir);
    let _ = app.emit("window-mode:update", &check);
    if let Some(tray) = app.tray_by_id("leaguekit-tray") {
        let tip = if check.found && !check.overlay_compatible {
            "LeagueKit v2 · 警告：游戏为全屏独占，请切无边框以显示悬浮窗"
        } else {
            "LeagueKit v2"
        };
        let _ = tray.set_tooltip(Some(tip));
    }
}

/// Background LCU WebSocket + 6-window FSM + global hotkey coordinator:
/// - LCU WAMP WebSocket drives instant phase/session transitions, with automatic HTTP fallback.
/// - Main window uses 3-second disconnect debounce to avoid UI flicker on WeGame restarts.
/// - Window presence watchdog ticks every 100ms so overlays hide to (-32000, -32000) within 100ms when game ends or RiotWindowClass disappears.
/// - Global hotkeys: F8 (configurable) triggers augment bar for 15s + arms Esc; F6 toggles side overlays; Esc dismisses augment bar.
pub fn spawn_fsm_loop(
    app: AppHandle,
    state: Arc<AppRuntimeState>,
    mut hotkey_rx: mpsc::UnboundedReceiver<HotkeyAction>,
) {
    tauri::async_runtime::spawn(async move {
        let http = match lcu::build_lcu_http_client() {
            Ok(c) => c,
            Err(e) => {
                tracing::error!("Failed to build LCU HTTP client: {e}");
                return;
            }
        };

        let (ws_tx, mut ws_rx) = mpsc::unbounded_channel::<LcuWsEvent>();
        let mut ws_task: Option<JoinHandle<()>> = None;
        let mut ws_creds_key: Option<(u16, String)> = None;
        let mut ws_connected = false;
        let mut ws_next_retry_at: Option<Instant> = None;

        let mut last_emitted_snap = ConnectionSnapshot::default();
        let mut last_overlay_event: Option<OverlayStateEvent> = None;
        let mut disconnect_since: Option<Instant> = None;
        let mut cached_creds: Option<LcuCredentials> = None;
        let mut last_discover_at: Option<Instant> = None;
        let mut last_http_poll_at: Option<Instant> = None;
        let mut force_http_refresh = true;
        let mut last_ok_snap: Option<ConnectionSnapshot> = None;
        let mut tracker = OverlaySyncTracker::default();
        let mut was_preview = false;
        let mut esc_armed_state = false;

        let mut ticker = tokio::time::interval(Duration::from_millis(100));

        loop {
            tokio::select! {
                Some(ws_ev) = ws_rx.recv() => {
                    match ws_ev {
                        LcuWsEvent::Connected => {
                            ws_connected = true;
                            ws_next_retry_at = None;
                            if let Some(ref mut snap) = last_ok_snap {
                                snap.transport = "websocket".to_string();
                            }
                            force_http_refresh = true;
                        }
                        LcuWsEvent::GameflowPhaseChanged(new_phase) => {
                            disconnect_since = None;
                            let prev_phase = last_ok_snap.as_ref().map(|s| s.phase.clone());
                            if let Some(ref mut snap) = last_ok_snap {
                                snap.phase = new_phase.clone();
                                snap.transport = "websocket".to_string();
                                snap.updated_at_ms = lcu::now_ms();
                            } else if let Some(ref creds) = cached_creds {
                                last_ok_snap = Some(ConnectionSnapshot {
                                    connected: true,
                                    source: creds.source.to_string(),
                                    transport: "websocket".to_string(),
                                    port: Some(creds.port),
                                    phase: new_phase.clone(),
                                    queue_id: None,
                                    sgp_ready: false,
                                    sgp_region: None,
                                    summoner: None,
                                    last_error: None,
                                    updated_at_ms: lcu::now_ms(),
                                });
                            }
                            if prev_phase.as_ref() != Some(&new_phase)
                                && matches!(new_phase, GameflowPhase::ChampSelect | GameflowPhase::InProgress)
                            {
                                update_tray_window_mode_advisory(
                                    &app,
                                    cached_creds.as_ref().and_then(|c| c.install_dir.as_ref()),
                                );
                            }
                            if !matches!(new_phase, GameflowPhase::InProgress) {
                                let mut guard = state.augments_until.write().await;
                                *guard = None;
                            }
                            force_http_refresh = true;
                        }
                        LcuWsEvent::GameflowSessionChanged { queue_id } => {
                            if let Some(ref mut snap) = last_ok_snap {
                                snap.queue_id = queue_id;
                                snap.updated_at_ms = lcu::now_ms();
                            }
                        }
                        LcuWsEvent::ChampSelectUpdated => {
                            // Keep draft overlay synced immediately if already in ChampSelect
                            if let Some(ref mut snap) = last_ok_snap {
                                if snap.phase != GameflowPhase::ChampSelect {
                                    snap.phase = GameflowPhase::ChampSelect;
                                    snap.updated_at_ms = lcu::now_ms();
                                }
                            }
                        }
                        LcuWsEvent::Disconnected(reason) => {
                            tracing::debug!("LCU WS disconnected: {reason}");
                            ws_connected = false;
                            ws_task = None;
                            ws_creds_key = None;
                            ws_next_retry_at = Some(Instant::now() + Duration::from_secs(3));
                            if let Some(ref mut snap) = last_ok_snap {
                                snap.transport = "http-poll".to_string();
                            }
                            force_http_refresh = true;
                        }
                    }
                }

                Some(hk) = hotkey_rx.recv() => {
                    let now = Instant::now();
                    match hk {
                        HotkeyAction::TriggerOcr => {
                            let preview_active = state.preview_until.read().await.map(|d| now < d).unwrap_or(false);
                            let in_progress = last_ok_snap
                                .as_ref()
                                .map(|s| s.phase == GameflowPhase::InProgress)
                                .unwrap_or(false);
                            let has_game_win = overlay::find_riot_game_client_rect().is_some();

                            if (in_progress && has_game_win) || preview_active {
                                {
                                    let mut guard = state.augments_until.write().await;
                                    *guard = Some(now + Duration::from_secs(15));
                                }
                                tracker.invalidate();
                                let phase = state.connection.read().await.phase.clone();
                                let _ = app.emit(
                                    "hotkey:ocr-trigger",
                                    OcrTriggerEvent {
                                        timestamp_ms: lcu::now_ms(),
                                        phase,
                                        preview: preview_active,
                                    },
                                );
                            }
                        }
                        HotkeyAction::ToggleSideOverlays => {
                            let prev = state.side_overlays_visible.load(Ordering::Relaxed);
                            state.side_overlays_visible.store(!prev, Ordering::Relaxed);
                            tracker.invalidate();
                        }
                        HotkeyAction::DismissAugments => {
                            {
                                let mut guard = state.augments_until.write().await;
                                *guard = None;
                            }
                            tracker.sync_hide(&app, "overlay-augments");
                            if esc_armed_state {
                                state.hotkeys.set_escape_armed(false);
                                esc_armed_state = false;
                            }
                        }
                    }
                }

                _ = ticker.tick() => {}
            }

            let now = Instant::now();

            // 1. Handle temporary desktop preview timer from Settings
            let preview_rem = {
                let mut guard = state.preview_until.write().await;
                if let Some(deadline) = *guard {
                    if now < deadline {
                        Some((deadline - now).as_secs().max(1))
                    } else {
                        *guard = None;
                        overlay::hide_all_overlays(&app);
                        tracker.invalidate();
                        None
                    }
                } else {
                    None
                }
            };

            // 2. Check 15-second augment overlay auto-dismiss timer
            let augments_active = {
                let mut guard = state.augments_until.write().await;
                if let Some(deadline) = *guard {
                    if now < deadline {
                        true
                    } else {
                        *guard = None;
                        false
                    }
                } else {
                    false
                }
            };

            // 3. Throttled credential discovery, WS lifecycle, & HTTP snapshot reconciliation
            let poll_interval = if ws_connected {
                Duration::from_secs(6)
            } else {
                Duration::from_millis(1200)
            };
            let should_poll = force_http_refresh
                || last_http_poll_at
                    .map(|t| now.duration_since(t) >= poll_interval)
                    .unwrap_or(true);

            if should_poll {
                force_http_refresh = false;
                last_http_poll_at = Some(now);

                if cached_creds.is_none() {
                    let can_discover = last_discover_at
                        .map(|t| now.duration_since(t) >= Duration::from_millis(1500))
                        .unwrap_or(true);
                    if can_discover {
                        last_discover_at = Some(now);
                        cached_creds = lcu::discover_credentials();
                    }
                }

                if let Some(creds) = cached_creds.clone() {
                    match lcu::poll_snapshot(&http, &creds).await {
                        Ok(mut snap) => {
                            let prev_phase = last_ok_snap.as_ref().map(|s| s.phase.clone());
                            if ws_connected {
                                snap.transport = "websocket".to_string();
                            }
                            disconnect_since = None;
                            {
                                let mut cguard = state.lcu_creds.write().await;
                                *cguard = Some(creds.clone());
                            }
                            let entered_match_stage = prev_phase.as_ref() != Some(&snap.phase)
                                && matches!(
                                    snap.phase,
                                    GameflowPhase::ChampSelect | GameflowPhase::InProgress
                                );
                            last_ok_snap = Some(snap);

                            if entered_match_stage {
                                update_tray_window_mode_advisory(&app, creds.install_dir.as_ref());
                            }

                            // Ensure WS connection is running for these credentials
                            let key = (creds.port, creds.token.clone());
                            let can_retry_ws = ws_next_retry_at
                                .map(|t| now >= t)
                                .unwrap_or(true);
                            if ws_creds_key.as_ref() != Some(&key) && can_retry_ws {
                                if let Some(handle) = ws_task.take() {
                                    handle.abort();
                                }
                                ws_connected = false;
                                ws_creds_key = Some(key);
                                ws_task = Some(ws::spawn_lcu_ws(creds, ws_tx.clone()));
                            }
                        }
                        Err(_) => {
                            cached_creds = None;
                            {
                                let mut cguard = state.lcu_creds.write().await;
                                *cguard = None;
                            }
                            ws_connected = false;
                            ws_creds_key = None;
                            if let Some(handle) = ws_task.take() {
                                handle.abort();
                            }
                            disconnect_since.get_or_insert(now);
                            last_ok_snap = None;
                        }
                    }
                } else {
                    disconnect_since.get_or_insert(now);
                    last_ok_snap = None;
                }
            }

            let (effective_snap, hard_disconnected) = if let Some(ref snap) = last_ok_snap {
                (snap.clone(), false)
            } else {
                let started = *disconnect_since.get_or_insert(now);
                if now.duration_since(started) >= Duration::from_secs(3) {
                    (ConnectionSnapshot::default(), true)
                } else {
                    let prev = state.connection.read().await.clone();
                    (prev, true)
                }
            };

            let snap_changed = !effective_snap.semantically_eq(&last_emitted_snap);
            if snap_changed {
                {
                    let mut guard = state.connection.write().await;
                    *guard = effective_snap.clone();
                }
                last_emitted_snap = effective_snap.clone();
                let _ = app.emit("lcu:state", &effective_snap);
            }

            // 4. Drive overlays unless desktop preview is currently active
            let game_rect = overlay::find_riot_game_client_rect();
            let game_window_found = game_rect.is_some();
            let side_visible = state.side_overlays_visible.load(Ordering::Relaxed);

            if let Some(rem) = preview_rem {
                was_preview = true;
                let cfg = state.layout.read().await.clone();
                let mut visible_surfaces = Vec::new();
                if cfg.augments.enabled {
                    visible_surfaces.push("overlay-augments".to_string());
                }
                if cfg.death.enabled {
                    visible_surfaces.push("overlay-death".to_string());
                }
                if cfg.build.enabled {
                    visible_surfaces.push("overlay-build".to_string());
                }
                if cfg.players.enabled {
                    visible_surfaces.push("overlay-players".to_string());
                }
                let ev = OverlayStateEvent {
                    preview_active: true,
                    preview_remaining_sec: rem,
                    visible_surfaces,
                    phase: effective_snap.phase.clone(),
                    game_window_found,
                    side_overlays_visible: side_visible,
                    augments_active,
                };
                if last_overlay_event.as_ref() != Some(&ev) {
                    last_overlay_event = Some(ev.clone());
                    let _ = app.emit("overlay:state", &ev);
                }
                continue;
            }

            if was_preview {
                was_preview = false;
                tracker.invalidate();
            }

            let layout_ver = state.layout_version.load(Ordering::Relaxed);
            let mut visible_surfaces: Vec<String> = Vec::new();
            let mut want_esc_armed = false;

            if hard_disconnected {
                tracker.hide_all(&app);
            } else {
                match effective_snap.phase {
                    GameflowPhase::InProgress => {
                        if let Some(rect) = game_rect {
                            let cfg = state.layout.read().await.clone();
                            tracker.sync_hide(&app, "overlay-draft");
                            tracker.sync_hide(&app, "overlay-death");

                            if augments_active {
                                if tracker.sync_show(
                                    &app,
                                    "overlay-augments",
                                    rect,
                                    &cfg.augments,
                                    layout_ver,
                                ) {
                                    visible_surfaces.push("overlay-augments".to_string());
                                    want_esc_armed = true;
                                }
                            } else {
                                tracker.sync_hide(&app, "overlay-augments");
                            }

                            if side_visible {
                                if tracker.sync_show(
                                    &app,
                                    "overlay-build",
                                    rect,
                                    &cfg.build,
                                    layout_ver,
                                ) {
                                    visible_surfaces.push("overlay-build".to_string());
                                }
                                if tracker.sync_show(
                                    &app,
                                    "overlay-players",
                                    rect,
                                    &cfg.players,
                                    layout_ver,
                                ) {
                                    visible_surfaces.push("overlay-players".to_string());
                                }
                            } else {
                                tracker.sync_hide(&app, "overlay-build");
                                tracker.sync_hide(&app, "overlay-players");
                            }
                        } else {
                            tracker.hide_all(&app);
                        }
                    }
                    GameflowPhase::ChampSelect => {
                        let cfg = state.layout.read().await.clone();
                        tracker.sync_hide(&app, "overlay-augments");
                        tracker.sync_hide(&app, "overlay-death");
                        tracker.sync_hide(&app, "overlay-build");
                        tracker.sync_hide(&app, "overlay-players");
                        let anchor = overlay::find_riot_lobby_client_rect()
                            .unwrap_or_else(|| overlay::primary_monitor_rect(&app));
                        if tracker.sync_show(&app, "overlay-draft", anchor, &cfg.draft, layout_ver)
                        {
                            visible_surfaces.push("overlay-draft".to_string());
                        }
                    }
                    _ => {
                        tracker.hide_all(&app);
                    }
                }
            }

            if want_esc_armed != esc_armed_state {
                state.hotkeys.set_escape_armed(want_esc_armed);
                esc_armed_state = want_esc_armed;
            }

            let ev = OverlayStateEvent {
                preview_active: false,
                preview_remaining_sec: 0,
                visible_surfaces,
                phase: effective_snap.phase.clone(),
                game_window_found,
                side_overlays_visible: side_visible,
                augments_active: want_esc_armed,
            };
            if last_overlay_event.as_ref() != Some(&ev) {
                last_overlay_event = Some(ev.clone());
                let _ = app.emit("overlay:state", &ev);
            }
        }
    });
}
