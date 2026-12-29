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
use tauri::{AppHandle, Emitter, Manager, State};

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
pub async fn get_hotkey_status(state: State<'_, ManagedState>) -> Result<HotkeyBindStatus, String> {
    let hk = Arc::clone(&state.0.hotkeys);
    tokio::task::spawn_blocking(move || hk.status())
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
) -> Result<OverlayLayoutConfig, String> {
    Ok(state.0.layout.read().await.clone())
}

#[tauri::command]
pub fn get_tactical_rule_catalog() -> Vec<tactics::TacticalRuleGroupMeta> {
    tactics::builtin_tactical_rule_catalog()
}

#[tauri::command]
pub async fn save_overlay_layout(
    app: AppHandle,
    state: State<'_, ManagedState>,
    mut config: OverlayLayoutConfig,
) -> Result<OverlayLayoutConfig, String> {
    overlay::sanitize_layout_config(&mut config);
    overlay::save_layout_config(&config)?;
    {
        let mut guard = state.0.layout.write().await;
        *guard = config.clone();
    }
    state.0.bump_layout_version();
    let bind_status = state
        .0
        .hotkeys
        .rebind(&config.ocr_hotkey, &config.toggle_side_hotkey);
    let _ = app.emit("overlay:layout", &config);
    let _ = app.emit_to("main", "hotkeys:status", &bind_status);
    state.0.refresh_live_client_advisories(&app).await;
    Ok(config)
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
            let _ = app.emit("overlay:layout", &live_cfg);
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
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.set_focus();
    }
}
