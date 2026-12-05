use crate::lcu::{self, ConnectionSnapshot, GameflowPhase, LcuCredentials};
use crate::overlay::{self, OverlayBox, OverlayLayoutConfig, ScreenRect};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::RwLock;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayStateEvent {
    pub preview_active: bool,
    pub preview_remaining_sec: u64,
    pub visible_surfaces: Vec<String>,
    pub phase: GameflowPhase,
    pub game_window_found: bool,
}

pub struct AppRuntimeState {
    pub connection: RwLock<ConnectionSnapshot>,
    pub layout: RwLock<OverlayLayoutConfig>,
    pub preview_until: RwLock<Option<Instant>>,
    pub layout_version: AtomicU64,
}

impl AppRuntimeState {
    pub fn new() -> Self {
        Self {
            connection: RwLock::new(ConnectionSnapshot::default()),
            layout: RwLock::new(overlay::load_layout_config()),
            preview_until: RwLock::new(None),
            layout_version: AtomicU64::new(1),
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

/// Background LCU + 6-window FSM loop:
/// - Main window uses 3-second disconnect debounce to avoid UI flicker on WeGame restarts.
/// - Process credential discovery is throttled (1.5s when disconnected, cached while healthy) to avoid CPU spikes.
/// - Window presence watchdog ticks every 100ms so overlays hide to (-32000, -32000) within 100ms when game ends or RiotWindowClass disappears.
pub fn spawn_fsm_loop(app: AppHandle, state: Arc<AppRuntimeState>) {
    tauri::async_runtime::spawn(async move {
        let http = match lcu::build_lcu_http_client() {
            Ok(c) => c,
            Err(e) => {
                tracing::error!("Failed to build LCU HTTP client: {e}");
                return;
            }
        };

        let mut last_emitted_snap = ConnectionSnapshot::default();
        let mut last_overlay_event: Option<OverlayStateEvent> = None;
        let mut disconnect_since: Option<Instant> = None;
        let mut cached_creds: Option<LcuCredentials> = None;
        let mut last_discover_at: Option<Instant> = None;
        let mut last_http_poll_at: Option<Instant> = None;
        let mut last_ok_snap: Option<ConnectionSnapshot> = None;
        let mut tracker = OverlaySyncTracker::default();
        let mut was_preview = false;

        let mut ticker = tokio::time::interval(Duration::from_millis(100));

        loop {
            ticker.tick().await;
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

            // 2. Throttled credential discovery & LCU snapshot refresh
            let should_poll = last_http_poll_at
                .map(|t| now.duration_since(t) >= Duration::from_millis(900))
                .unwrap_or(true);

            if should_poll {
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

                let polled = if let Some(creds) = cached_creds.clone() {
                    match lcu::poll_snapshot(&http, &creds).await {
                        Ok(snap) => Some(snap),
                        Err(_) => {
                            cached_creds = None;
                            None
                        }
                    }
                } else {
                    None
                };

                match polled {
                    Some(snap) => {
                        disconnect_since = None;
                        last_ok_snap = Some(snap);
                    }
                    None => {
                        disconnect_since.get_or_insert(now);
                        last_ok_snap = None;
                    }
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

            // 3. Drive overlays unless desktop preview is currently active
            let game_rect = overlay::find_riot_game_client_rect();
            let game_window_found = game_rect.is_some();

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

            if hard_disconnected {
                tracker.hide_all(&app);
            } else {
                match effective_snap.phase {
                    GameflowPhase::InProgress => {
                        if let Some(rect) = game_rect {
                            let cfg = state.layout.read().await.clone();
                            tracker.sync_hide(&app, "overlay-draft");
                            tracker.sync_hide(&app, "overlay-augments");
                            tracker.sync_hide(&app, "overlay-death");
                            if tracker.sync_show(&app, "overlay-build", rect, &cfg.build, layout_ver)
                            {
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

            let ev = OverlayStateEvent {
                preview_active: false,
                preview_remaining_sec: 0,
                visible_surfaces,
                phase: effective_snap.phase.clone(),
                game_window_found,
            };
            if last_overlay_event.as_ref() != Some(&ev) {
                last_overlay_event = Some(ev.clone());
                let _ = app.emit("overlay:state", &ev);
            }
        }
    });
}
