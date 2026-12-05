pub mod fsm;
pub mod lcu;
pub mod overlay;
pub mod scoring;
pub mod single_instance;
pub mod sources;
pub mod storage;

use fsm::AppRuntimeState;
use lcu::matches::PlayerMatchOverview;
use lcu::{ConnectionSnapshot, SummonerBrief};
use sources::ddragon::DDragonCatalog;
use sources::hex101::HexDataSnapshot;
use overlay::hotkeys::HotkeyBindStatus;
use overlay::{HotkeyProbeItem, OverlayLayoutConfig, WindowModeCheck};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tokio::sync::mpsc;

struct ManagedState(Arc<AppRuntimeState>);

#[tauri::command]
async fn get_connection_snapshot(
    state: State<'_, ManagedState>,
) -> Result<ConnectionSnapshot, String> {
    Ok(state.0.connection.read().await.clone())
}

#[tauri::command]
fn probe_hotkey_conflicts(state: State<'_, ManagedState>) -> Vec<HotkeyProbeItem> {
    state.0.hotkeys.probe_conflicts()
}

#[tauri::command]
fn get_hotkey_status(state: State<'_, ManagedState>) -> HotkeyBindStatus {
    state.0.hotkeys.status()
}

#[tauri::command]
fn check_game_window_mode() -> WindowModeCheck {
    overlay::check_game_window_mode()
}

#[tauri::command]
async fn get_overlay_layout(
    state: State<'_, ManagedState>,
) -> Result<OverlayLayoutConfig, String> {
    Ok(state.0.layout.read().await.clone())
}

#[tauri::command]
async fn save_overlay_layout(
    app: AppHandle,
    state: State<'_, ManagedState>,
    config: OverlayLayoutConfig,
) -> Result<OverlayLayoutConfig, String> {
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
    let _ = app.emit("hotkeys:status", &bind_status);
    Ok(config)
}

#[tauri::command]
async fn preview_overlays(
    app: AppHandle,
    state: State<'_, ManagedState>,
    seconds: Option<u64>,
    config: Option<OverlayLayoutConfig>,
) -> Result<(), String> {
    let secs = seconds.unwrap_or(8).clamp(2, 30);
    let anchor = overlay::find_riot_game_client_rect()
        .unwrap_or_else(|| overlay::primary_monitor_rect(&app));
    let cfg = match config {
        Some(live_cfg) => {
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
    let phase = state.0.connection.read().await.phase.clone();
    let _ = app.emit(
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
async fn hide_all_overlays(app: AppHandle, state: State<'_, ManagedState>) -> Result<(), String> {
    fsm::cancel_preview_and_hide_all(&app, &state.0).await;
    Ok(())
}

#[tauri::command]
async fn get_ddragon_meta(state: State<'_, ManagedState>) -> Result<DDragonCatalog, String> {
    let current = state.0.ddragon.read().await.clone();
    if !current.champions.is_empty() {
        return Ok(current);
    }
    let loaded = sources::ddragon::load_or_fetch_catalog().await;
    {
        let mut guard = state.0.ddragon.write().await;
        *guard = loaded.clone();
    }
    Ok(loaded)
}

#[tauri::command]
async fn get_hex_data(
    state: State<'_, ManagedState>,
    force_refresh: Option<bool>,
) -> Result<HexDataSnapshot, String> {
    let force = force_refresh.unwrap_or(false);
    if !force {
        let current = state.0.hex_data.read().await.clone();
        if !current.augments.is_empty() {
            return Ok(current);
        }
    }
    let loaded = sources::hex101::load_or_fetch_hex_data(force).await;
    {
        let mut guard = state.0.hex_data.write().await;
        *guard = loaded.clone();
    }
    Ok(loaded)
}

#[tauri::command]
async fn sync_player_matches(
    state: State<'_, ManagedState>,
    puuid: String,
    queue_filter: String,
    force_refresh: Option<bool>,
    start_index: Option<usize>,
    pages: Option<usize>,
    display_limit: Option<usize>,
) -> Result<PlayerMatchOverview, String> {
    let http = lcu::build_lcu_http_client().map_err(|e| e.to_string())?;
    let creds = {
        let existing = state.0.lcu_creds.read().await.clone();
        existing.or_else(lcu::discover_credentials)
    };
    let catalog = {
        let cur = state.0.ddragon.read().await.clone();
        if cur.champions.is_empty() {
            let loaded = sources::ddragon::load_or_fetch_catalog().await;
            let mut guard = state.0.ddragon.write().await;
            *guard = loaded.clone();
            loaded
        } else {
            cur
        }
    };
    let hex_data = state.0.hex_data.read().await.clone();
    lcu::matches::sync_and_score_player(
        &http,
        creds.as_ref(),
        &state.0.storage,
        &catalog,
        &hex_data,
        &puuid,
        &queue_filter,
        force_refresh.unwrap_or(false),
        start_index.unwrap_or(0),
        pages.unwrap_or(3),
        display_limit.unwrap_or(60),
    )
    .await
}

#[tauri::command]
async fn lookup_summoner(
    state: State<'_, ManagedState>,
    query: String,
) -> Result<SummonerBrief, String> {
    let http = lcu::build_lcu_http_client().map_err(|e| e.to_string())?;
    let creds = {
        let existing = state.0.lcu_creds.read().await.clone();
        existing.or_else(lcu::discover_credentials)
    }
    .ok_or_else(|| "尚未连接到英雄联盟客户端，无法搜索召唤师".to_string())?;
    lcu::matches::lookup_summoner_by_query(&http, &creds, &query).await
}

#[tauri::command]
async fn get_match_timeline(
    state: State<'_, ManagedState>,
    game_id: i64,
    platform_match_id: Option<String>,
) -> Result<lcu::timeline::MatchTimelinePayload, String> {
    let http = lcu::build_lcu_http_client().map_err(|e| e.to_string())?;
    let creds = {
        let existing = state.0.lcu_creds.read().await.clone();
        existing.or_else(lcu::discover_credentials)
    }
    .ok_or_else(|| "尚未连接到英雄联盟客户端，无法拉取时间线".to_string())?;
    lcu::timeline::fetch_match_timeline(&http, &creds, game_id, platform_match_id.as_deref()).await
}

#[tauri::command]
async fn save_player_note(
    state: State<'_, ManagedState>,
    puuid: String,
    note: String,
) -> Result<(), String> {
    state
        .0
        .storage
        .set_player_note(&puuid, &note, lcu::now_ms() as i64)
}

/// Hidden-until-ready reveal: main window starts invisible and only shows once Vue finishes mounting.
#[tauri::command]
fn frontend_ready(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.set_focus();
    }
}

fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, "show", "打开 LeagueKit 主窗口", true, None::<&str>)?;
    let hide_ov = MenuItem::with_id(app, "hide-overlays", "立即隐藏全部悬浮窗", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "彻底退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &hide_ov, &quit_item])?;

    let initial_mode = overlay::check_game_window_mode();
    let tooltip = if initial_mode.found && !initial_mode.overlay_compatible {
        "LeagueKit v2 · 警告：游戏为全屏独占，请切无边框以显示悬浮窗"
    } else {
        "LeagueKit v2"
    };

    let mut builder = TrayIconBuilder::with_id("leaguekit-tray")
        .menu(&menu)
        .tooltip(tooltip)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.unminimize();
                    let _ = win.set_focus();
                }
            }
            "hide-overlays" => {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(managed) = handle.try_state::<ManagedState>() {
                        fsm::cancel_preview_and_hide_all(&handle, &managed.0).await;
                    } else {
                        overlay::hide_all_overlays(&handle);
                    }
                });
            }
            "quit" => {
                if let Some(managed) = app.try_state::<ManagedState>() {
                    managed.0.hotkeys.shutdown();
                }
                overlay::hide_all_overlays(app);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.unminimize();
                    let _ = win.set_focus();
                }
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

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
        .manage(ManagedState(runtime))
        .setup(move |app| {
            overlay::configure_all_overlays(app.handle());
            let _ = setup_tray(app);
            if let Some(rx) = hotkey_rx_opt.take() {
                fsm::spawn_fsm_loop(app.handle().clone(), Arc::clone(&runtime_for_setup), rx);
            }

            // Preload Data Dragon + 101/gtimg KIWI catalogs asynchronously on startup
            let dd_state = Arc::clone(&runtime_for_setup);
            let dd_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let (dd_cat, hex_snap) = tokio::join!(
                    sources::ddragon::load_or_fetch_catalog(),
                    sources::hex101::load_or_fetch_hex_data(false),
                );
                {
                    let mut guard = dd_state.ddragon.write().await;
                    *guard = dd_cat.clone();
                }
                {
                    let mut guard = dd_state.hex_data.write().await;
                    *guard = hex_snap;
                }
                let _ = dd_app.emit("ddragon:ready", &dd_cat.version);
                let _ = dd_app.emit("hexdata:ready", true);
            });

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
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_connection_snapshot,
            probe_hotkey_conflicts,
            get_hotkey_status,
            check_game_window_mode,
            get_overlay_layout,
            save_overlay_layout,
            preview_overlays,
            hide_all_overlays,
            get_ddragon_meta,
            get_hex_data,
            sync_player_matches,
            get_match_timeline,
            lookup_summoner,
            save_player_note,
            frontend_ready,
        ])
        .run(tauri::generate_context!())
        .expect("error while running LeagueKit tauri application");
}
