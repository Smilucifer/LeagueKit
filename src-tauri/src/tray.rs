use crate::commands::ManagedState;
use crate::fsm;
use crate::overlay;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::Manager;

pub fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, "show", "打开 LeagueKit 主窗口", true, None::<&str>)?;
    let hide_ov = MenuItem::with_id(app, "hide-overlays", "立即隐藏全部悬浮窗", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "彻底退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &hide_ov, &quit_item])?;

    let mut builder = TrayIconBuilder::with_id("leaguekit-tray")
        .menu(&menu)
        .tooltip(concat!("LeagueKit v", env!("CARGO_PKG_VERSION")))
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
