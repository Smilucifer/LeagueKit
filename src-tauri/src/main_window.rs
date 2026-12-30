//! The main window has one visibility controller. Native input, titlebar IPC,
//! startup and tray checks all pass through it on the window thread.
mod controller;
pub(crate) mod diagnostics;
mod legacy_drag;
#[cfg(windows)]
pub(crate) mod native;

use controller::{Controller, Effect, Input};
pub(crate) use legacy_drag::DragState;
#[cfg(windows)]
pub(crate) use native::{post_registration, post_tray_action};

use std::{sync::Mutex, time::Instant};
use tauri::{AppHandle, Manager, Window};

#[derive(Default)]
pub(crate) struct VisibilityState(Mutex<Controller>);

impl VisibilityState {
    // Never keep the lock while calling Win32 or Tauri: show/hide can re-enter
    // the native procedure while an earlier command is still unwinding.
    fn update<T>(&self, f: impl FnOnce(&mut Controller) -> T) -> T {
        f(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

fn tick() -> u64 {
    #[cfg(windows)]
    {
        native::now_tick()
    }
    #[cfg(not(windows))]
    {
        0
    } // No other input queue on these platforms.
}

pub(crate) fn reveal_on_startup(app: &AppHandle) {
    let handle = app.clone();
    if let Err(err) = app.run_on_main_thread(move || {
        dispatch(&handle, Input::Startup);
    }) {
        tracing::warn!(%err, "Could not schedule startup reveal");
    }
}

#[cfg(not(windows))]
pub(crate) fn restore_from_tray(app: &AppHandle) {
    dispatch(app, Input::Restore(tick()));
}

#[cfg(windows)]
fn tray_action(app: &AppHandle, tick: u64, reload: bool) {
    diagnostics::record(app, format_args!("tray tick={tick} reload={reload}"));
    if dispatch(app, Input::Restore(tick)) && reload {
        if let Some(win) = app.get_webview_window("main") {
            if let Err(err) = win.reload() {
                tracing::warn!(%err, "Could not reload the main window");
            }
        }
    }
}

// Programmatic CloseRequested and the safety path when no subclass could
// be installed. Ordinary Windows WM_CLOSE is consumed in native::messages.
pub(crate) fn hide_to_tray(window: &Window) {
    dispatch(window.app_handle(), Input::Close(tick()));
}

fn dispatch(app: &AppHandle, input: Input) -> bool {
    let state = app.state::<VisibilityState>();
    let effect = state.update(|s| s.apply(input, Instant::now()));
    if !matches!(effect, Effect::Ignore) && !matches!(input, Input::Startup) {
        if let Some(drag) = app.try_state::<DragState>() {
            drag.interrupt();
        }
    }
    diagnostics::record(app, format_args!("input={input:?} effect={effect:?}"));
    tracing::debug!(?input, ?effect, "Window input");
    match effect {
        Effect::Ignore => return false,
        Effect::Pass => {}
        Effect::Show => {
            let Some(win) = app.get_webview_window("main") else {
                state.update(Controller::startup_failed);
                return false;
            };
            // Reconcile Tao's internal flag with the actual HWND. An external
            // SW_HIDE or SW_SHOW can leave these two out of sync.
            if !try_show(
                || win.show().is_ok(),
                || win.is_visible().ok(),
                || win.hide().is_ok(),
            ) {
                state.update(Controller::startup_failed);
                tracing::warn!("Could not verify main window restored");
                return false;
            }
            if matches!(input, Input::Restore(_)) {
                let _ = win.unminimize();
            }
            // Respect foreground restrictions. Tao's Windows set_focus fallback
            // can synthesize an Alt key while another application is active.
            #[cfg(all(windows, not(test)))]
            if let Ok(hwnd) = win.hwnd() {
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd.0);
                }
            }
            #[cfg(not(windows))]
            let _ = win.set_focus();
            diagnostics::record(app, format_args!("shown confirmed"));
        }
        Effect::Probe { ticket, deadline } => {
            #[cfg(windows)]
            if !native::arm_timeout(app, ticket, deadline)
                || !crate::tray::check_registration(app, ticket)
            {
                complete_close(app, ticket, false);
            }
            #[cfg(not(windows))]
            {
                let _ = deadline;
                complete_close(app, ticket, app.tray_by_id(crate::tray::TRAY_ID).is_some());
            }
        }
        Effect::Minimize | Effect::Hide => apply_close(app, effect),
    }
    true
}

pub(crate) fn complete_close(app: &AppHandle, ticket: usize, registered: bool) {
    let effect = app
        .state::<VisibilityState>()
        .update(|s| s.finish(ticket, registered, Instant::now()));
    tracing::debug!(ticket, registered, ?effect, "Window tray check");
    diagnostics::record(
        app,
        format_args!("complete ticket={ticket} registered={registered} effect={effect:?}"),
    );
    apply_close(app, effect);
}

fn apply_close(app: &AppHandle, effect: Effect) {
    if !matches!(effect, Effect::Hide | Effect::Minimize) {
        return;
    }
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if effect == Effect::Hide
        && try_hide(
            || window.hide().is_ok(),
            || window.is_visible().ok(),
            || window.show().is_ok(),
        )
    {
        diagnostics::record(app, format_args!("hidden confirmed"));
        return;
    }
    // If Explorer is unavailable, preserve a recoverable taskbar entry.
    if let Err(err) = window.minimize() {
        tracing::error!(%err, "Could not minimize LeagueKit");
    }
    diagnostics::record(
        app,
        format_args!("minimized={:?}", window.is_minimized().ok()),
    );
}

fn try_show(
    show: impl Fn() -> bool,
    visible: impl Fn() -> Option<bool>,
    resync: impl FnOnce() -> bool,
) -> bool {
    if !show() {
        return false;
    }
    match visible() {
        Some(true) => true,
        Some(false) => resync() && show() && visible() == Some(true),
        None => false,
    }
}

fn try_hide(
    mut hide: impl FnMut() -> bool,
    visible: impl Fn() -> Option<bool>,
    resync: impl FnOnce() -> bool,
) -> bool {
    if !hide() {
        return false;
    }
    match visible() {
        Some(false) => true,
        Some(true) => resync() && hide() && visible() == Some(false),
        None => false,
    }
}

// Window controls must not queue behind asynchronous game and storage work.
// The synchronous IPC handler only dispatches window operations, never waits for input.
#[tauri::command]
pub(crate) fn main_window_action(
    window: Window,
    action: &str,
    delta: Option<legacy_drag::DragDelta>,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Only the main window has titlebar controls".into());
    }
    if matches!(action, "close" | "toggle_maximize" | "minimize") {
        diagnostics::record(window.app_handle(), format_args!("titlebar {action}"));
    }
    if matches!(action, "minimize" | "toggle_maximize")
        && !dispatch(window.app_handle(), Input::System(tick()))
    {
        return Ok(());
    }
    match action {
        #[cfg(windows)]
        "close" => return native::post_close(&window),
        #[cfg(not(windows))]
        "close" => window.close(),
        "minimize" => window.minimize(),
        "toggle_maximize" => window.is_maximized().and_then(|maximized| {
            if maximized {
                window.unmaximize()
            } else {
                window.maximize()
            }
        }),
        "drag" => return legacy_drag::dispatch(&window, delta.ok_or("Missing drag displacement")?),
        _ => return Err("Unknown window action".into()),
    }
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::try_hide;
    use std::cell::Cell;

    #[test]
    fn show_repairs_a_window_hidden_outside_tao() {
        let repaired = Cell::new(false);
        assert!(super::try_show(
            || true,
            || Some(repaired.get()),
            || {
                repaired.set(true);
                true
            }
        ));
        assert!(repaired.get());
        assert!(!super::try_show(|| true, || Some(false), || true));
        assert!(super::try_show(
            || true,
            || Some(true),
            || panic!("already shown")
        ));
    }

    #[test]
    fn a_stale_visibility_flag_is_repaired_once() {
        let hidden = Cell::new(false);
        let synced = Cell::new(false);
        assert!(try_hide(
            || {
                hidden.set(synced.get());
                true
            },
            || Some(!hidden.get()),
            || {
                synced.set(true);
                true
            }
        ));
        assert!(hidden.get());
        assert!(!try_hide(|| true, || Some(true), || true));
        assert!(!try_hide(
            || false,
            || Some(true),
            || panic!("do not show on hide error")
        ));
        assert!(!try_hide(|| true, || None, || panic!("visibility unknown")));
        assert!(try_hide(
            || true,
            || Some(false),
            || panic!("already hidden")
        ));
    }
}
