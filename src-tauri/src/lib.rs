pub mod commands;
pub mod fsm;
pub mod lcu;
mod main_window;
#[cfg(all(test, windows))]
mod window_integration_tests;
pub mod ocr;
pub mod overlay;
pub mod scoring;
pub mod single_instance;
pub mod sources;
pub mod storage;
pub mod tactics;
pub mod tray;
pub mod updater;

use commands::ManagedState;
use fsm::AppRuntimeState;
use std::sync::Arc;
use std::time::Duration;
use tauri::{Emitter, Manager, WindowEvent};
use tokio::sync::mpsc;

fn open_persistent_storage(
    mut open: impl FnMut() -> Result<storage::MatchStorage, String>,
    mut retry: impl FnMut(&str) -> bool,
) -> Option<storage::MatchStorage> {
    loop {
        match open() {
            Ok(db) => return Some(db),
            Err(error) => {
                tracing::error!("Unable to initialize persistent storage: {error}");
                if !retry(&error) {
                    return None;
                }
            }
        }
    }
}

#[cfg(windows)]
fn prompt_storage_retry(error: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDRETRY, MB_ICONERROR, MB_RETRYCANCEL,
    };
    let title: Vec<_> = "LeagueKit 数据库打开失败\0".encode_utf16().collect();
    let message: Vec<_> = format!(
        "无法安全打开战绩库，已暂停启动。\n\n{error}\n\n请检查磁盘空间和文件权限，并关闭其他占用数据库的程序。请保留原库及备份文件。\n选择“重试”重新打开数据库，或选择“取消”退出。\0"
    ).encode_utf16().collect();
    // Both UTF-16 buffers are NUL-terminated and live until the dialog closes.
    unsafe {
        MessageBoxW(std::ptr::null_mut(), message.as_ptr(), title.as_ptr(), MB_RETRYCANCEL | MB_ICONERROR)
            == IDRETRY
    }
}

#[cfg(not(windows))]
fn prompt_storage_retry(error: &str) -> bool {
    eprintln!("无法打开战绩数据库，已停止启动。{error}");
    false
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .try_init();

    let Some(storage) = open_persistent_storage(storage::MatchStorage::open_default, prompt_storage_retry) else {
        return;
    };
    let (hotkey_tx, hotkey_rx) = mpsc::unbounded_channel();
    let (refresh_tx, refresh_rx) = mpsc::unbounded_channel();
    let runtime = Arc::new(AppRuntimeState::new(hotkey_tx, refresh_tx, storage));
    let runtime_for_setup = Arc::clone(&runtime);
    let mut hotkey_rx_opt = Some(hotkey_rx);
    let mut refresh_rx_opt = Some(refresh_rx);

    let app = tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol("lkicon", |_ctx, req, responder| {
            let uri = req.uri().to_string();
            tauri::async_runtime::spawn(async move {
                let resp = match sources::icon_cache::extract_target_url(&uri) {
                    Some(target) => match sources::icon_cache::load_or_fetch_icon(&target).await {
                        Ok((bytes, mime)) => tauri::http::Response::builder()
                            .status(200)
                            .header("Content-Type", mime)
                            .header("Cache-Control", "public, max-age=604800, immutable")
                            .header("Access-Control-Allow-Origin", "*")
                            .body(bytes)
                            .unwrap_or_default(),
                        Err((status, msg)) => tauri::http::Response::builder()
                            .status(status)
                            .header("Access-Control-Allow-Origin", "*")
                            .body(msg.into_bytes())
                            .unwrap_or_default(),
                    },
                    None => tauri::http::Response::builder()
                        .status(400)
                        .header("Access-Control-Allow-Origin", "*")
                        .body(b"missing u query param".to_vec())
                        .unwrap_or_default(),
                };
                responder.respond(resp);
            });
        })
        .manage(ManagedState(runtime))
        .manage(main_window::VisibilityState::default())
        .manage(main_window::DragState::default())
        .setup(move |app| {
            main_window::diagnostics::start(app.handle());
            #[cfg(windows)]
            if let Err(err) = single_instance::listen_for_activation(app.handle()) {
                tracing::warn!(%err, "Second-launch activation unavailable");
            }
            overlay::configure_all_overlays(app.handle());
            if let Err(e) = tray::setup_tray(app) {
                tracing::error!("Failed to initialize system tray: {e}");
            }
            if let (Some(rx), Some(refresh_rx)) = (hotkey_rx_opt.take(), refresh_rx_opt.take()) {
                fsm::spawn_fsm_loop(
                    app.handle().clone(),
                    Arc::clone(&runtime_for_setup),
                    rx,
                    refresh_rx,
                );
            }

            // Preload Data Dragon, 101/gtimg KIWI, and High-Elo per-stage big-data independently
            // so a slow CDN never blocks already-cached local catalogs, and empty failures never overwrite valid cache.
            {
                let st = Arc::clone(&runtime_for_setup);
                let ah = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let (dd_cat, _) = st.ensure_ddragon_loaded(Some(&ah)).await;
                    if !dd_cat.champions.is_empty() {
                        let ver = dd_cat.version.clone();
                        let mut icon_urls: Vec<String> = dd_cat
                            .champions
                            .values()
                            .filter(|c| !c.icon_url.is_empty())
                            .map(|c| c.icon_url.clone())
                            .collect();
                        for (&iid, it) in &dd_cat.items {
                            if iid < 10000 && it.gold_total >= 300 && !it.icon_url.is_empty() {
                                icon_urls.push(it.icon_url.clone());
                            }
                        }
                        // Pre-warm base champion & item PNGs during lobby idle (pauses automatically on InProgress)
                        let ip_flag = Arc::clone(&st.in_progress_active);
                        tauri::async_runtime::spawn(async move {
                            sources::icon_cache::prewarm_icons_when_idle(icon_urls, ip_flag).await;
                        });

                        // Non-blocking background version check: hot-upgrades DDragon ONLY when Riot publishes a newer patch
                        let st_bg = Arc::clone(&st);
                        let ah_bg = ah.clone();
                        tauri::async_runtime::spawn(async move {
                            if let Some(newer) =
                                sources::ddragon::refresh_catalog_if_newer(&st_bg.hex_http, Some(&ver))
                                    .await
                            {
                                if !newer.champions.is_empty() {
                                    let new_ver = newer.version.clone();
                                    let mut guard = st_bg.ddragon.write().await;
                                    *guard = Arc::new(newer);
                                    drop(guard);
                                    st_bg.bump_catalog_version();
                                    let _ = ah_bg.emit("ddragon:ready", &new_ver);
                                }
                            }
                        });
                    }
                });
            }
            {
                let st = Arc::clone(&runtime_for_setup);
                let ah = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let (hex_snap, _) = st.ensure_hex_data_loaded(false, Some(&ah)).await;
                    if !hex_snap.catalog.is_empty() {
                        let catalog_for_icons = hex_snap.catalog.clone();
                        // Build or load official large_Icon 32x32 template cache for Channel 2 OCR recovery
                        // AND pre-warm any missing augment icon PNGs into the shared lkicon disk cache during lobby idle.
                        let aug_icon_urls: Vec<String> = catalog_for_icons
                            .values()
                            .filter(|a| !a.icon_url.is_empty())
                            .map(|a| a.icon_url.clone())
                            .collect();
                        let http_icons = st.hex_http.clone();
                        let ah_icons = ah.clone();
                        let ip_flag = Arc::clone(&st.in_progress_active);
                        tauri::async_runtime::spawn(async move {
                            ocr::icon_match::ensure_templates_ready(http_icons, catalog_for_icons).await;
                            let _ = ah_icons.emit(
                                "ocr:engine-status",
                                ocr::paddle::status_snapshot(ocr::icon_match::loaded_template_count()),
                            );
                            sources::icon_cache::prewarm_icons_when_idle(aug_icon_urls, ip_flag).await;
                        });
                    }
                });
            }
            // Non-blocking startup initialization for bundled PP-OCRv5 + v4 ONNX Runtime engines
            // (loads bundled resources offline first; falls back to verified mirror download for portable exe)
            {
                ocr::paddle::set_resource_dir(app.path().resource_dir().ok());
                let st = Arc::clone(&runtime_for_setup);
                let ah = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    for delay_secs in [0u64, 10, 30] {
                        if delay_secs > 0 {
                            tokio::time::sleep(Duration::from_secs(delay_secs)).await;
                        }
                        let ah_cb = ah.clone();
                        ocr::paddle::ensure_initialized_with_callback(
                            st.hex_http.clone(),
                            move || {
                                let _ = ah_cb.emit(
                                    "ocr:engine-status",
                                    ocr::paddle::status_snapshot(
                                        ocr::icon_match::loaded_template_count(),
                                    ),
                                );
                            },
                        )
                        .await;
                        if ocr::paddle::is_fully_ready() {
                            break;
                        }
                    }
                });
            }
            // One-shot silent startup update check (5s delayed; never auto-installs without user click)
            {
                let st = Arc::clone(&runtime_for_setup);
                let ah = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    let info = updater::check_for_updates(&st.hex_http).await;
                    if info.update_available {
                        let _ = ah.emit("updater:available", &info);
                    }
                });
            }
            {
                let st = Arc::clone(&runtime_for_setup);
                let ah = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let _ = st.ensure_patch_notes_loaded(false, Some(&ah)).await;
                });
            }
            {
                let st = Arc::clone(&runtime_for_setup);
                st.spawn_big_data_stages_refresh(false);
            }
            // Non-blocking initial Game.cfg window mode advisory for tray tooltip
            {
                let ah = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Ok(check) = tokio::task::spawn_blocking(|| {
                        let _prio = ocr::BgThreadPriorityGuard::enter();
                        overlay::check_game_window_mode()
                    })
                    .await
                    {
                        if check.found && !check.overlay_compatible {
                            tray::update_warning(&ah, true);
                        }
                    }
                });
            }

            // Fallback reveal in case frontend_ready IPC is delayed
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(1800)).await;
                main_window::reveal_on_startup(&handle);
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    // Close button on main window retreats to system tray instead of exiting
                    api.prevent_close();
                    main_window::hide_to_tray(window);
                } else if overlay::OVERLAY_LABELS.contains(&window.label()) {
                    // Never destroy overlay HWNDs; move off-screen to (-32000, -32000) and hide
                    api.prevent_close();
                    overlay::hide_overlay(window.app_handle(), window.label());
                    if let Some(st) = window.app_handle().try_state::<ManagedState>() {
                        st.0.bump_layout_version();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            main_window::main_window_action,
            commands::system::get_connection_snapshot,
            commands::system::get_hotkey_status,
            commands::system::relaunch_as_admin,
            commands::system::check_game_window_mode,
            commands::system::get_overlay_layout,
            commands::system::get_tactical_rule_catalog,
            commands::system::save_overlay_layout,
            commands::system::preview_overlays,
            commands::system::hide_all_overlays,
            commands::system::get_overlay_preview_active,
            commands::catalog::get_ddragon_meta,
            commands::catalog::get_hex_data,
            commands::catalog::read_hex_data_snapshot,
            commands::catalog::get_personal_augment_audit,
            commands::catalog::get_duo_chemistry_report,
            commands::catalog::get_patch_notes,
            commands::matches::sync_player_matches,
            commands::matches::get_match_timeline,
            commands::matches::lookup_summoner,
            commands::matches::save_player_note,
            commands::matches::get_annual_report_status,
            commands::matches::sync_and_build_annual_report,
            commands::matches::read_player_lobby,
            commands::matches::read_annual_lobby,
            commands::matches::cancel_annual_report_sync,
            commands::matches::resolve_report_images_data_uri,
            commands::matches::export_annual_report_png,
            commands::live::get_live_game_snapshot,
            commands::live::get_live_client_snapshot,
            commands::live::get_live_augment_status,
            commands::live::correct_live_augments,
            commands::live::get_hero_build_detail,
            commands::live::refresh_live_game,
            commands::live::get_last_ocr_result,
            commands::live::get_ocr_engine_status,
            commands::system::check_app_update,
            commands::system::get_remote_changelog,
            commands::system::install_app_update,
            commands::live::trigger_augment_ocr,
            commands::system::frontend_ready,
        ])
        .build(tauri::generate_context!())
        .expect("error while running LeagueKit tauri application");

    // Register before the setup tasks start. Keep the handle on the run stack:
    // storing a strong AppHandle in the database would retain its own ManagedState.
    let handle = Arc::new(app.handle().clone());
    let weak = Arc::downgrade(&handle);
    app.state::<ManagedState>()
        .0
        .storage
        .set_lobby_invalidator(move |players| {
            if let Some(app) = weak.upgrade() {
                if let Err(error) = app.emit_to("main", "matches:lobby-invalidated", players) {
                    tracing::warn!(%error, "Could not invalidate KIWI summaries");
                }
            }
        });
    app.run(|_app, _event| {
        #[cfg(windows)]
        if matches!(_event, tauri::RunEvent::Exit) {
            tray::shutdown(_app);
        }
    });
}

#[cfg(test)]
mod startup_tests {
    use super::*;

    #[test]
    fn storage_failure_requires_explicit_retry_and_never_starts_a_blank_session() {
        assert!(open_persistent_storage(|| Err("disk full".into()), |_| false).is_none());
        let mut tries = 0;
        let db = open_persistent_storage(
            || {
                tries += 1;
                if tries == 1 {
                    return Err("busy".into());
                }
                let db = storage::MatchStorage::open_in_memory()?;
                db.set_player_note("owner", "existing", 1)?;
                Ok(db)
            },
            |e| e == "busy",
        ).unwrap();
        assert_eq!(tries, 2);
        assert_eq!(db.get_player_note("owner").as_deref(), Some("existing"));
    }
}
