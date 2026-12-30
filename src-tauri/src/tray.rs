use crate::commands::ManagedState;
use crate::fsm;
use crate::overlay;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(not(windows))]
use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};
use tauri::{AppHandle, Manager};

#[cfg(not(windows))]
pub(crate) const TRAY_ID: &str = "leaguekit-tray";

const VERSION: &str = concat!("LeagueKit v", env!("CARGO_PKG_VERSION"));
static EXCLUSIVE: AtomicBool = AtomicBool::new(false);

fn tooltip() -> &'static str {
    if EXCLUSIVE.load(Ordering::Relaxed) {
        concat!(
            "LeagueKit v",
            env!("CARGO_PKG_VERSION"),
            " · 警告：游戏为全屏独占，请切无边框以显示悬浮窗"
        )
    } else {
        VERSION
    }
}

const ITEMS: [(&str, &str); 4] = [
    ("show", "打开 LeagueKit 主窗口"),
    ("reload-main", "重新加载主界面（会丢失未保存的内容）"),
    ("hide-overlays", "立即隐藏全部悬浮窗"),
    ("quit", "彻底退出"),
];

pub(crate) fn update_warning(app: &AppHandle, exclusive: bool) {
    EXCLUSIVE.store(exclusive, Ordering::Relaxed);
    #[cfg(windows)]
    worker::post(app, 0);
    #[cfg(not(windows))]
    if let Some(icon) = app.tray_by_id(TRAY_ID) {
        let _ = icon.set_tooltip(Some(tooltip()));
    }
}

#[cfg(windows)]
pub(crate) fn check_registration(app: &AppHandle, ticket: usize) -> bool {
    #[cfg(test)]
    if let Some(tx) = app.try_state::<std::sync::mpsc::Sender<usize>>() {
        return tx.send(ticket).is_ok();
    }
    worker::post(app, ticket)
}

#[cfg(windows)]
pub(crate) fn shutdown(app: &AppHandle) {
    worker::shutdown(app);
}

fn menu_action(app: &AppHandle, id: &str) {
    match id {
        #[cfg(not(windows))]
        "show" => crate::main_window::restore_from_tray(app),
        #[cfg(not(windows))]
        "reload-main" => {
            crate::main_window::restore_from_tray(app);
            if let Some(win) = app.get_webview_window("main") {
                if let Err(err) = win.reload() {
                    tracing::warn!(%err, "Could not reload the main window");
                }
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
            #[cfg(windows)]
            worker::request_stop(app);
            if let Some(managed) = app.try_state::<ManagedState>() {
                managed.0.hotkeys.shutdown();
            }
            overlay::hide_all_overlays(app);
            app.exit(0);
        }
        _ => {}
    }
}

pub fn setup_tray(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(not(windows))]
    {
        app.on_menu_event(|app, event| menu_action(app, event.id.as_ref()));
        app.on_tray_icon_event(|app, event| {
            if event.id().as_ref() == TRAY_ID
                && matches!(
                    event,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                )
            {
                crate::main_window::restore_from_tray(app);
            }
        });

        use tauri::{
            menu::{Menu, MenuItem},
            tray::TrayIconBuilder,
        };
        let menu = Menu::new(app)?;
        for (id, label) in ITEMS {
            menu.append(&MenuItem::with_id(app, id, label, true, None::<&str>)?)?;
        }
        let mut builder = TrayIconBuilder::with_id(TRAY_ID)
            .menu(&menu)
            .show_menu_on_left_click(false)
            .tooltip(tooltip());
        if let Some(icon) = app.default_window_icon() {
            builder = builder.icon(icon.clone());
        }
        builder.build(app)?;
    }
    #[cfg(windows)]
    worker::start(app)?;
    Ok(())
}

#[cfg(windows)]
mod worker;
