use crate::commands::ManagedState;
use crate::fsm;
use crate::lcu::ConnectionSnapshot;
use crate::overlay::hotkeys::HotkeyBindStatus;
use crate::overlay::{self, OverlayLayoutConfig, WindowModeCheck};
use crate::tactics;
use crate::updater;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};

// Queue in arrival order before scheduling work. The blocking task keeps its turn
// even if its caller goes away while the file or SQLite write is in progress.
pub(super) async fn ordered_write<T: Send + 'static>(
    queue: &'static tokio::sync::Mutex<()>,
    write: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let turn = queue.lock().await;
    tokio::task::spawn_blocking(move || {
        let _turn = turn;
        write()
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn get_connection_snapshot(
    state: State<'_, ManagedState>,
    force: Option<bool>,
) -> Result<ConnectionSnapshot, String> {
    if force.unwrap_or(false) {
        let (tx, rx) = tokio::sync::oneshot::channel();
        match state.0.refresh_tx.send(tx) {
            Ok(()) => match tokio::time::timeout(Duration::from_millis(5000), rx).await {
                Ok(Ok(snap)) => return Ok(snap),
                Ok(Err(e)) => {
                    tracing::warn!("get_connection_snapshot(force=true) oneshot recv failed: {e}");
                }
                Err(_) => {
                    tracing::warn!(
                        "get_connection_snapshot(force=true) timed out after 5000ms; returning cached snapshot"
                    );
                }
            },
            Err(e) => {
                tracing::warn!(
                    "get_connection_snapshot(force=true) refresh channel send failed: {e}"
                );
            }
        }
    }
    Ok(state.0.connection.read().await.clone())
}

#[tauri::command]
pub async fn get_hotkey_status(
    state: State<'_, ManagedState>,
    refresh_permissions: Option<bool>,
) -> Result<HotkeyBindStatus, String> {
    let hk = Arc::clone(&state.0.hotkeys);
    tokio::task::spawn_blocking(move || {
        if refresh_permissions.unwrap_or(true) {
            hk.refresh_permissions()
        } else {
            hk.status()
        }
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn relaunch_as_admin(
    app: AppHandle,
    state: State<'_, ManagedState>,
) -> Result<(), String> {
    overlay::hotkeys::relaunch_as_admin()?;
    state.0.hotkeys.shutdown();
    overlay::hide_all_overlays(&app);
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub async fn check_game_window_mode() -> Result<WindowModeCheck, String> {
    tokio::task::spawn_blocking(overlay::check_game_window_mode)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_overlay_layout(
    state: State<'_, ManagedState>,
) -> Result<fsm::OverlayLayoutSnapshot, String> {
    Ok(state.0.saved_layout_snapshot().await)
}

#[tauri::command]
pub fn get_tactical_rule_catalog() -> Vec<tactics::TacticalRuleGroupMeta> {
    tactics::builtin_tactical_rule_catalog()
}

fn persist_layout(
    config: &OverlayLayoutConfig,
    previous: &OverlayLayoutConfig,
    mut write: impl FnMut(&OverlayLayoutConfig) -> Result<(), String>,
    rebind: impl FnOnce(&str, &str) -> HotkeyBindStatus,
) -> Result<HotkeyBindStatus, String> {
    write(config)?;
    let status = rebind(&config.ocr_hotkey, &config.toggle_side_hotkey);
    // A started request may still be pending at the deadline. Keep that
    // configuration, but roll back requests that expired before they started.
    if status.ocr_combo != config.ocr_hotkey || status.side_combo != config.toggle_side_hotkey {
        write(previous).map_err(|e| format!("热键未更新，恢复原配置也失败了：{e}"))?;
        return Err("热键线程未响应，已恢复原设置，请重试".into());
    }
    Ok(status)
}

#[tauri::command]
pub async fn save_overlay_layout(
    app: AppHandle,
    state: State<'_, ManagedState>,
    mut config: OverlayLayoutConfig,
) -> Result<fsm::OverlayLayoutSnapshot, String> {
    static LAYOUT_WRITES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let runtime = Arc::clone(&state.0);
    let events = app.clone();
    let saved = ordered_write(&LAYOUT_WRITES, move || {
        overlay::sanitize_layout_config(&mut config);
        let previous = runtime.layout.blocking_read().clone();
        let hotkey_status = persist_layout(
            &config,
            &previous,
            overlay::save_layout_config,
            |ocr, side| runtime.hotkeys.rebind(ocr, side),
        )?;
        let saved = {
            let mut layout = runtime.layout.blocking_write();
            *layout = config.clone();
            runtime.bump_layout_version();
            fsm::OverlayLayoutSnapshot::new(config, Some(hotkey_status.clone()))
        };
        let _ = events.emit("overlay:layout", &saved);
        #[cfg(not(windows))]
        let _ = events.emit("hotkeys:status", &hotkey_status);
        Ok(saved)
    })
    .await?;
    state.0.refresh_live_client_advisories(&app).await;
    Ok(saved)
}

#[tauri::command]
pub async fn preview_overlays(
    app: AppHandle,
    state: State<'_, ManagedState>,
    seconds: Option<u64>,
    config: Option<OverlayLayoutConfig>,
) -> Result<(), String> {
    state.0.dismiss_augments_watch();
    let secs = seconds.unwrap_or(8).clamp(2, 30);
    let anchor = overlay::find_riot_game_client_rect()
        .unwrap_or_else(|| overlay::primary_monitor_rect(&app));
    let cfg = match config {
        Some(mut live_cfg) => {
            overlay::sanitize_layout_config(&mut live_cfg);
            let _ = app.emit("overlay:layout", state.0.layout_snapshot(live_cfg.clone()));
            live_cfg
        }
        None => state.0.layout.read().await.clone(),
    };

    overlay::hide_overlay(&app, "overlay-draft");
    let mut visible_surfaces = Vec::new();
    if overlay::position_and_show_overlay(&app, "overlay-augments", anchor, &cfg.augments) {
        visible_surfaces.push("overlay-augments".to_string());
    }
    if overlay::position_and_show_overlay(&app, "overlay-death", anchor, &cfg.death) {
        visible_surfaces.push("overlay-death".to_string());
    }
    if overlay::position_and_show_overlay(&app, "overlay-build", anchor, &cfg.build) {
        visible_surfaces.push("overlay-build".to_string());
    }
    if overlay::position_and_show_overlay(&app, "overlay-players", anchor, &cfg.players) {
        visible_surfaces.push("overlay-players".to_string());
    }

    {
        let mut guard = state.0.preview_until.write().await;
        *guard = Some(Instant::now() + Duration::from_secs(secs));
    }
    {
        let mut guard = state.0.preview_surfaces.write().await;
        *guard = visible_surfaces.clone();
    }
    fsm::emit_overlay_preview(&app, true);
    let phase = state.0.connection.read().await.phase.clone();
    let _ = app.emit_to(
        "main",
        "overlay:state",
        fsm::OverlayStateEvent {
            preview_active: true,
            preview_remaining_sec: secs,
            visible_surfaces,
            phase,
            game_window_found: overlay::find_riot_game_client_rect().is_some(),
            side_overlays_visible: state.0.side_overlays_visible.load(Ordering::Relaxed),
            augments_active: false,
        },
    );
    Ok(())
}

#[tauri::command]
pub async fn hide_all_overlays(app: AppHandle, state: State<'_, ManagedState>) -> Result<(), String> {
    fsm::cancel_preview_and_hide_all(&app, &state.0).await;
    Ok(())
}

#[tauri::command]
pub async fn get_overlay_preview_active(state: State<'_, ManagedState>) -> Result<bool, String> {
    let active = state
        .0
        .preview_until
        .read()
        .await
        .map(|deadline| Instant::now() < deadline)
        .unwrap_or(false);
    Ok(active)
}

#[tauri::command]
pub async fn check_app_update(
    state: State<'_, ManagedState>,
) -> Result<updater::UpdateCheckResult, String> {
    Ok(updater::check_for_updates(&state.0.hex_http).await)
}

#[tauri::command]
pub async fn get_remote_changelog(
    state: State<'_, ManagedState>,
) -> Result<Option<Vec<updater::ChangelogEntry>>, String> {
    Ok(updater::fetch_remote_changelog(&state.0.hex_http).await)
}

#[tauri::command]
pub async fn install_app_update(
    app: AppHandle,
    state: State<'_, ManagedState>,
    info: Option<updater::UpdateCheckResult>,
) -> Result<(), String> {
    let target = match info {
        Some(i) if i.update_available && i.expected_sha256.is_some() => i,
        _ => updater::check_for_updates(&state.0.hex_http).await,
    };
    updater::download_and_prepare_update(&app, &state.0.hex_http, &target).await?;
    // Gracefully release global hotkeys and overlays so the silent NSIS handoff script can overwrite & relaunch
    state.0.hotkeys.shutdown();
    overlay::hide_all_overlays(&app);
    tokio::time::sleep(Duration::from_millis(200)).await;
    app.exit(0);
    Ok(())
}

/// Hidden-until-ready reveal: main window starts invisible and only shows once Vue finishes mounting.
#[tauri::command]
pub fn frontend_ready(app: AppHandle, state: State<'_, ManagedState>) {
    state.0.frontend_booted.store(true, Ordering::Release);
    crate::main_window::reveal_on_startup(&app);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::Mutex;

    #[test]
    fn layout_wire_metadata_is_ordered_and_never_written_to_config() {
        let config = OverlayLayoutConfig::default();
        let preview = fsm::OverlayLayoutSnapshot::new(config.clone(), None);
        let saved = fsm::OverlayLayoutSnapshot::new(config, Some(HotkeyBindStatus::default()));
        let wire = serde_json::to_value(&saved).unwrap();
        assert!(wire["layoutRevision"].as_u64().unwrap() > preview.layout_revision);
        assert_eq!(wire["toggleSideHotkey"], "F6");
        assert_eq!(wire["hotkeyStatus"]["sideCombo"], "F6");
        let roundtrip: OverlayLayoutConfig = serde_json::from_value(wire).unwrap();
        let disk = serde_json::to_value(roundtrip).unwrap();
        assert!(disk.get("layoutRevision").is_none());
        assert!(disk.get("hotkeyStatus").is_none());
    }

    #[test]
    fn a_rebind_timeout_restores_the_previous_layout_and_reports_an_error() {
        let previous = OverlayLayoutConfig::default();
        let next = OverlayLayoutConfig {
            toggle_side_hotkey: "F9".into(),
            opacity: 0.7,
            ..previous.clone()
        };
        let mut disk = previous.clone();
        let result = persist_layout(
            &next,
            &previous,
            |cfg| {
                disk = cfg.clone();
                Ok(())
            },
            |_, _| HotkeyBindStatus {
                side_bound: true,
                ..Default::default()
            },
        );
        assert_eq!(disk.toggle_side_hotkey, previous.toggle_side_hotkey);
        assert_eq!(disk.opacity, previous.opacity);
        assert!(result.is_err());
    }

    #[test]
    fn a_started_registration_keeps_the_desired_config_while_confirmation_is_pending() {
        let previous = OverlayLayoutConfig::default();
        let next = OverlayLayoutConfig {
            toggle_side_hotkey: "F9".into(),
            ..previous.clone()
        };
        let mut disk = previous.clone();
        let result = persist_layout(
            &next,
            &previous,
            |cfg| {
                disk = cfg.clone();
                Ok(())
            },
            |_, side| HotkeyBindStatus {
                pending: true,
                side_combo: side.into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(disk.toggle_side_hotkey, "F9");
        assert!(result.pending && !result.side_bound);
    }

    #[test]
    fn a_failed_layout_write_leaves_native_bindings_untouched() {
        let config = OverlayLayoutConfig::default();
        let result = persist_layout(
            &config,
            &config,
            |_| Err("disk full".into()),
            |_, _| panic!("unexpected rebind"),
        );
        assert_eq!(result.unwrap_err(), "disk full");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn ordered_writes_leave_the_only_runtime_thread_free() {
        static WRITES: Mutex<()> = Mutex::const_new(());
        let runtime = std::thread::current().id();
        let worker = ordered_write(&WRITES, || Ok(std::thread::current().id()))
            .await
            .unwrap();
        assert_ne!(worker, runtime);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_cancelled_caller_cannot_release_the_write_queue_before_sqlite_finishes() {
        static NOTES: Mutex<()> = Mutex::const_new(());
        let db = Arc::new(crate::storage::MatchStorage::open_in_memory().unwrap());
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (resume_tx, resume_rx) = std::sync::mpsc::channel();
        let first_db = Arc::clone(&db);
        let first = tokio::spawn(ordered_write(&NOTES, move || {
            started_tx.send(()).unwrap();
            resume_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            first_db.set_player_note("owner", "first", 1)
        }));
        started_rx.await.unwrap();
        first.abort();
        let _ = first.await;
        assert!(NOTES.try_lock().is_err());
        let second_db = Arc::clone(&db);
        let second = tokio::spawn(ordered_write(&NOTES, move || {
            second_db.set_player_note("owner", "second", 2)
        }));
        resume_tx.send(()).unwrap();
        second.await.unwrap().unwrap();
        assert_eq!(db.get_player_note("owner").as_deref(), Some("second"));
    }
}
