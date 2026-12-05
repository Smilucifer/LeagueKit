pub mod fsm;
pub mod lcu;
pub mod overlay;
pub mod scoring;

use fsm::AppRuntimeState;
use lcu::ConnectionSnapshot;
use overlay::{HotkeyProbeItem, OverlayLayoutConfig, WindowModeCheck};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, State, WindowEvent};

struct ManagedState(Arc<AppRuntimeState>);

#[tauri::command]
async fn get_connection_snapshot(state: State<'_, ManagedState>) -> Result<ConnectionSnapshot, String> {
    Ok(state.0.connection.read().await.clone())
}

#[tauri::command]
fn probe_hotkey_conflicts() -> Vec<HotkeyProbeItem> {
    overlay::probe_hotkey_conflicts()
}

#[tauri::command]
fn check_game_window_mode() -> WindowModeCheck {
    overlay::check_game_window_mode()
}

#[tauri::command]
async fn get_overlay_layout(state: State<'_, ManagedState>) -> Result<OverlayLayoutConfig, String> {
    Ok(state.0.layout.read().await.clone())
}

#[tauri::command]
async fn save_overlay_layout(
    state: State<'_, ManagedState>,
    config: OverlayLayoutConfig,
) -> Result<OverlayLayoutConfig, String> {
    overlay::save_layout_config(&config)?;
    {
        let mut guard = state.0.layout.write().await;
        *guard = config.clone();
    }
    Ok(config)
}

#[tauri::command]
async fn preview_overlays(
    app: AppHandle,
    state: State<'_, ManagedState>,
    seconds: Option<u64>,
) -> Result<(), String> {
    let secs = seconds.unwrap_or(8).clamp(2, 30);
    let anchor = overlay::find_riot_game_client_rect()
        .unwrap_or_else(|| overlay::primary_monitor_rect(&app));
    let cfg = state.0.layout.read().await.clone();

    overlay::position_and_show_overlay(&app, "overlay-augments", anchor, &cfg.augments);
    overlay::position_and_show_overlay(&app, "overlay-death", anchor, &cfg.death);
    overlay::position_and_show_overlay(&app, "overlay-build", anchor, &cfg.build);
    overlay::position_and_show_overlay(&app, "overlay-players", anchor, &cfg.players);

    {
        let mut guard = state.0.preview_until.write().await;
        *guard = Some(Instant::now() + Duration::from_secs(secs));
    }
    Ok(())
}

#[tauri::command]
async fn hide_all_overlays(app: AppHandle, state: State<'_, ManagedState>) -> Result<(), String> {
    {
        let mut guard = state.0.preview_until.write().await;
        *guard = None;
    }
    overlay::hide_all_overlays(&app);
    Ok(())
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

    let mut builder = TrayIconBuilder::with_id("leaguekit-tray")
        .menu(&menu)
        .tooltip("LeagueKit v2")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.unminimize();
                    let _ = win.set_focus();
                }
            }
            "hide-overlays" => {
                overlay::hide_all_overlays(app);
            }
            "quit" => {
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

    let runtime = Arc::new(AppRuntimeState::new());
    let runtime_for_setup = Arc::clone(&runtime);

    tauri::Builder::default()
        .manage(ManagedState(runtime))
        .setup(move |app| {
            overlay::configure_all_overlays(app.handle());
            let _ = setup_tray(app);
            fsm::spawn_fsm_loop(app.handle().clone(), Arc::clone(&runtime_for_setup));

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
            // Close button on main window retreats to system tray instead of exiting
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_connection_snapshot,
            probe_hotkey_conflicts,
            check_game_window_mode,
            get_overlay_layout,
            save_overlay_layout,
            preview_overlays,
            hide_all_overlays,
            frontend_ready,
        ])
        .run(tauri::generate_context!())
        .expect("error while running LeagueKit tauri application");
}
