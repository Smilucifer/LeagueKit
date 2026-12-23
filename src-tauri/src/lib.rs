pub mod commands;
pub mod fsm;
pub mod lcu;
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .try_init();

    let (hotkey_tx, hotkey_rx) = mpsc::unbounded_channel();
    let runtime = Arc::new(AppRuntimeState::new(hotkey_tx));
    let runtime_for_setup = Arc::clone(&runtime);
    let mut hotkey_rx_opt = Some(hotkey_rx);

    tauri::Builder::default()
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
        .setup(move |app| {
            overlay::configure_all_overlays(app.handle());
            if let Err(e) = tray::setup_tray(app) {
                tracing::error!("Failed to initialize system tray: {e}");
            }
            if let Some(rx) = hotkey_rx_opt.take() {
                fsm::spawn_fsm_loop(app.handle().clone(), Arc::clone(&runtime_for_setup), rx);
            }

            // Preload Data Dragon, 101/gtimg KIWI, and High-Elo per-stage big-data independently
            // so a slow CDN never blocks already-cached local catalogs, and empty failures never overwrite valid cache.
            {
                let st = Arc::clone(&runtime_for_setup);
                let ah = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let dd_cat = sources::ddragon::load_or_fetch_catalog(&st.hex_http).await;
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
                        let mut guard = st.ddragon.write().await;
                        *guard = Arc::new(dd_cat);
                        drop(guard);
                        st.bump_catalog_version();
                        let _ = ah.emit("ddragon:ready", &ver);

                        // Pre-warm base champion & item PNGs during lobby idle (pauses automatically on InProgress)
                        let ip_flag = Arc::clone(&st.in_progress_active);
                        tauri::async_runtime::spawn(async move {
                            sources::icon_cache::prewarm_icons_when_idle(icon_urls, ip_flag).await;
                        });
                    }
                });
            }
            {
                let st = Arc::clone(&runtime_for_setup);
                let ah = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let (loaded_hex, he_ranks) = tokio::join!(
                        sources::hex101::load_or_fetch_hex_data(&st.hex_http, false),
                        sources::aramkit::load_or_fetch_high_elo_champion_rankings(&st.hex_http, false)
                    );
                    let existing = Arc::clone(&*st.hex_data.read().await);
                    let hex_snap = commands::catalog::merge_hex_snapshot(&existing, loaded_hex, he_ranks);
                    if !hex_snap.catalog.is_empty()
                        || !hex_snap.augments.is_empty()
                        || !hex_snap.high_elo_heroes.is_empty()
                    {
                        let catalog_for_icons = hex_snap.catalog.clone();
                        let mut guard = st.hex_data.write().await;
                        *guard = Arc::new(hex_snap);
                        drop(guard);
                        st.bump_catalog_version();
                        let _ = ah.emit("hexdata:ready", true);

                        if !catalog_for_icons.is_empty() {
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
                    }
                });
            }
            // Non-blocking startup initialization for pure-Rust PaddleOCR v4 ONNX engine
            // (downloads official Apache-2.0 model on first launch; seamlessly uses WinRT fallback until ready)
            {
                let st = Arc::clone(&runtime_for_setup);
                let ah = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    ocr::paddle::ensure_initialized(st.hex_http.clone()).await;
                    let _ = ah.emit(
                        "ocr:engine-status",
                        ocr::paddle::status_snapshot(ocr::icon_match::loaded_template_count()),
                    );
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
                    // Wait up to 8s for DDragon + 101 catalog to be populated so Chinese names map cleanly to IDs
                    for _ in 0..32 {
                        let dd_ready = !st.ddragon.read().await.champions.is_empty();
                        let hex_ready = !st.hex_data.read().await.catalog.is_empty();
                        if dd_ready && hex_ready {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(250)).await;
                    }
                    let dd = Arc::clone(&*st.ddragon.read().await);
                    let hex = Arc::clone(&*st.hex_data.read().await);
                    let snap = sources::patch_notes::load_or_fetch_patch_notes(
                        &st.sgp_http,
                        &dd,
                        &hex.catalog,
                        false,
                    )
                    .await;
                    if !snap.champions.is_empty() || !snap.augments.is_empty() {
                        let mut guard = st.patch_notes.write().await;
                        *guard = Arc::new(snap.clone());
                        drop(guard);
                        let _ = ah.emit("patchnotes:ready", &snap);
                    }
                });
            }
            {
                let st = Arc::clone(&runtime_for_setup);
                tauri::async_runtime::spawn(async move {
                    let bd_stages =
                        sources::aramkit::load_or_fetch_bigdata_stages(&st.hex_http, false).await;
                    if !bd_stages.by_augment.is_empty() {
                        let mut guard = st.big_data_stages.write().await;
                        *guard = Arc::new(bd_stages);
                    }
                });
            }
            // Non-blocking initial Game.cfg window mode advisory for tray tooltip
            {
                let ah = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Ok(check) = tokio::task::spawn_blocking(overlay::check_game_window_mode).await {
                        if check.found && !check.overlay_compatible {
                            if let Some(tray) = ah.tray_by_id("leaguekit-tray") {
                                let _ = tray.set_tooltip(Some(concat!(
                                    "LeagueKit v",
                                    env!("CARGO_PKG_VERSION"),
                                    " · 警告：游戏为全屏独占，请切无边框以显示悬浮窗"
                                )));
                            }
                        }
                    }
                });
            }

            // Fallback reveal in case frontend_ready IPC is delayed
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(1800)).await;
                if let Some(win) = handle.get_webview_window("main") {
                    if !win.is_visible().unwrap_or(true) {
                        let _ = win.show();
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    // Close button on main window retreats to system tray instead of exiting
                    api.prevent_close();
                    let _ = window.hide();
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
            commands::system::get_connection_snapshot,
            commands::system::probe_hotkey_conflicts,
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
            commands::catalog::get_personal_augment_audit,
            commands::catalog::get_duo_chemistry_report,
            commands::catalog::get_patch_notes,
            commands::matches::sync_player_matches,
            commands::matches::get_match_timeline,
            commands::matches::lookup_summoner,
            commands::matches::save_player_note,
            commands::live::get_live_game_snapshot,
            commands::live::get_live_client_snapshot,
            commands::live::get_hero_build_detail,
            commands::live::refresh_live_game,
            commands::live::get_last_ocr_result,
            commands::live::get_ocr_engine_status,
            commands::system::check_app_update,
            commands::system::get_remote_changelog,
            commands::system::install_app_update,
            commands::live::trigger_augment_ocr,
            commands::live::toggle_picked_augment,
            commands::live::set_augment_round,
            commands::system::frontend_ready,
        ])
        .run(tauri::generate_context!())
        .expect("error while running LeagueKit tauri application");
}
