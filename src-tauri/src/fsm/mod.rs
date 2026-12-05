use crate::lcu::{self, ConnectionSnapshot, GameflowPhase};
use crate::overlay::{self, OverlayLayoutConfig};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::RwLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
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
}

impl AppRuntimeState {
    pub fn new() -> Self {
        Self {
            connection: RwLock::new(ConnectionSnapshot::default()),
            layout: RwLock::new(overlay::load_layout_config()),
            preview_until: RwLock::new(None),
        }
    }
}

/// Background LCU + 6-window FSM loop:
/// - Main window uses 3-second disconnect debounce to avoid UI flicker on WeGame restarts.
/// - Overlays hide to (-32000, -32000) immediately (<100ms) when game ends, disconnects, or RiotWindowClass disappears.
pub fn spawn_fsm_loop(app: AppHandle, state: Arc<AppRuntimeState>) {
    tauri::async_runtime::spawn(async move {
        let http = match lcu::build_lcu_http_client() {
            Ok(c) => c,
            Err(e) => {
                tracing::error!("Failed to build LCU HTTP client: {e}");
                return;
            }
        };

        let mut disconnect_since: Option<Instant> = None;
        let mut last_emitted_phase = GameflowPhase::Disconnected;
        let mut last_connected = false;
        let mut ticker = tokio::time::interval(Duration::from_millis(750));

        loop {
            ticker.tick().await;

            // 1. Handle temporary desktop preview timer from Settings
            let preview_rem = {
                let mut guard = state.preview_until.write().await;
                if let Some(deadline) = *guard {
                    let now = Instant::now();
                    if now < deadline {
                        Some((deadline - now).as_secs().max(1))
                    } else {
                        *guard = None;
                        overlay::hide_all_overlays(&app);
                        None
                    }
                } else {
                    None
                }
            };

            // 2. Discover & poll LCU
            let polled = match lcu::discover_credentials() {
                Some(creds) => lcu::poll_snapshot(&http, &creds).await.ok(),
                None => None,
            };

            let (effective_snap, hard_disconnected) = match polled {
                Some(snap) => {
                    disconnect_since = None;
                    (snap, false)
                }
                None => {
                    let now = Instant::now();
                    let started = *disconnect_since.get_or_insert(now);
                    // Immediately treat overlays as disconnected, but debounce main window state for 3s
                    if now.duration_since(started) >= Duration::from_secs(3) {
                        (ConnectionSnapshot::default(), true)
                    } else {
                        let prev = state.connection.read().await.clone();
                        (prev, true)
                    }
                }
            };

            let phase_changed = effective_snap.phase != last_emitted_phase
                || effective_snap.connected != last_connected;
            {
                let mut guard = state.connection.write().await;
                *guard = effective_snap.clone();
            }
            if phase_changed {
                last_emitted_phase = effective_snap.phase.clone();
                last_connected = effective_snap.connected;
                let _ = app.emit("lcu:state", &effective_snap);
            }

            // 3. Drive overlays unless desktop preview is currently active
            if let Some(rem) = preview_rem {
                let _ = app.emit(
                    "overlay:state",
                    OverlayStateEvent {
                        preview_active: true,
                        preview_remaining_sec: rem,
                        visible_surfaces: vec![
                            "overlay-augments".to_string(),
                            "overlay-death".to_string(),
                            "overlay-build".to_string(),
                            "overlay-players".to_string(),
                        ],
                        phase: effective_snap.phase.clone(),
                        game_window_found: overlay::find_riot_game_client_rect().is_some(),
                    },
                );
                continue;
            }

            let game_rect = overlay::find_riot_game_client_rect();
            if hard_disconnected {
                overlay::hide_all_overlays(&app);
                continue;
            }

            match effective_snap.phase {
                GameflowPhase::InProgress => {
                    if let Some(rect) = game_rect {
                        let cfg = state.layout.read().await.clone();
                        // InProgress: hide draft overlay; position side overlays anchored to RiotWindowClass
                        if let Some(draft) = app.get_webview_window("overlay-draft") {
                            let _ = draft.hide();
                        }
                        overlay::position_and_show_overlay(&app, "overlay-build", rect, &cfg.build);
                        overlay::position_and_show_overlay(&app, "overlay-players", rect, &cfg.players);
                    } else {
                        overlay::hide_all_overlays(&app);
                    }
                }
                GameflowPhase::ChampSelect => {
                    // Draft overlay is mutually exclusive with in-game overlays
                    overlay::hide_all_overlays(&app);
                }
                _ => {
                    overlay::hide_all_overlays(&app);
                }
            }
        }
    });
}
