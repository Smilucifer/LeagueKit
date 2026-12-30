//! Route input through the actual top-level HWND. In particular, WM_CLOSE
//! must be consumed here, before Tao can defer it in a nested message pump.
use super::{dispatch, Input};
use std::collections::VecDeque;
use std::sync::{mpsc, Mutex};
use std::time::Instant;
use tauri::{AppHandle, Manager};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::SystemInformation::GetTickCount64,
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GetMessageTime, GetPropW, InSendMessageEx, PostMessageW, RegisterWindowMessageW,
            RemovePropW, SetPropW, ISMEX_NOSEND, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, WM_CLOSE,
            WM_NCDESTROY, WM_SYSCOMMAND,
        },
    },
};

pub(crate) const ACTIVATION_MARKER: *const u16 =
    windows_sys::w!("LeagueKit_v2_MainWindow_Activate");

const ACTIVATE: usize = 0;
const TRAY: usize = 1;
const TIMEOUT: usize = 2;

pub(super) fn now_tick() -> u64 {
    unsafe { GetTickCount64() }
}

// MSG.time wraps every 49.7 days. Reconstruct it relative to receipt, treating
// small forward clock skew as zero delay rather than a full wrap.
fn expand_tick(raw: u32, now: u64) -> u64 {
    let age = (now as u32).wrapping_sub(raw) as i32;
    now.saturating_sub(age.max(0) as u64)
}

fn message_tick() -> u64 {
    // A cross-thread Send* is dispatched without being dequeued. In that
    // case GetMessageTime is the unrelated, previously dequeued message.
    if unsafe { InSendMessageEx(std::ptr::null()) } != ISMEX_NOSEND {
        now_tick()
    } else {
        expand_tick(unsafe { GetMessageTime() } as u32, now_tick())
    }
}

#[derive(Clone, Copy)]
struct Address {
    hwnd: usize,
    message: u32,
}

impl Address {
    fn post(self, kind: usize, param: usize) -> bool {
        unsafe { PostMessageW(self.hwnd as HWND, self.message, kind, param as isize) != 0 }
    }
}

#[derive(Clone, Copy)]
enum TrayEvent {
    Activate { tick: u64, reload: bool },
    Registration { ticket: usize, ready: bool },
}

impl TrayEvent {
    fn deliver(self, app: &AppHandle) {
        match self {
            Self::Activate { tick, reload } => super::tray_action(app, tick, reload),
            Self::Registration { ticket, ready } => super::complete_close(app, ticket, ready),
        }
    }
}

struct Route {
    address: Address,
    // Keep the action in this process. A posted wakeup alone cannot request
    // a reload or carry a pointer across the lifetime of a native window.
    tray: Mutex<VecDeque<TrayEvent>>,
    watchdog: mpsc::SyncSender<(usize, Instant)>,
}

pub(crate) fn post_tray_action(app: &AppHandle, tick: u32, reload: bool) {
    enqueue(
        app,
        TrayEvent::Activate {
            tick: expand_tick(tick, now_tick()),
            reload,
        },
    );
}

pub(crate) fn post_registration(app: &AppHandle, ticket: usize, ready: bool) {
    enqueue(app, TrayEvent::Registration { ticket, ready });
}

fn enqueue(app: &AppHandle, event: TrayEvent) {
    if let Some(route) = app.try_state::<Route>() {
        let mut pending = route.tray.lock().unwrap_or_else(|e| e.into_inner());
        pending.push_back(event);
        if route.address.post(TRAY, 0) {
            return;
        }
        pending.pop_back();
    }
    // No subclass (e.g. setup failed). The same ordering rules still apply.
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || event.deliver(&handle));
}

pub(super) fn arm_timeout(app: &AppHandle, ticket: usize, deadline: Instant) -> bool {
    app.try_state::<Route>().is_some_and(|r| {
        // Do not hide if the independent activation path is unavailable.
        let id = unsafe { GetPropW(r.address.hwnd as HWND, ACTIVATION_MARKER) };
        id as usize == r.address.message as usize && r.watchdog.try_send((ticket, deadline)).is_ok()
    })
}

// One sleeping worker per main window. It never calls Explorer, waits on
// Tokio or touches a WebView. A new ticket supersedes the previous one.
fn watch(address: Address, rx: mpsc::Receiver<(usize, Instant)>) {
    while let Ok(mut pending) = rx.recv() {
        loop {
            match rx.recv_timeout(pending.1.saturating_duration_since(Instant::now())) {
                Ok(next) => pending = next,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if !address.post(TIMEOUT, pending.0) {
                        // A flooded user32 queue can briefly reject posts. Only
                        // this sleeping worker retries; never block the UI.
                        if unsafe { GetPropW(address.hwnd as HWND, ACTIVATION_MARKER) } as usize
                            != address.message as usize
                        {
                            return;
                        }
                        pending.1 = Instant::now() + std::time::Duration::from_millis(30);
                        continue;
                    }
                    break;
                }
            }
        }
    }
}

pub(super) fn post_close(window: &tauri::Window) -> Result<(), String> {
    let hwnd = window.hwnd().map_err(|e| e.to_string())?.0;
    if unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) } == 0 {
        Err(std::io::Error::last_os_error().to_string())
    } else {
        Ok(())
    }
}

// The AppHandle is boxed on the HWND owner thread, freed on WM_NCDESTROY.
// Clone it before calling out to Tauri, which can reenter this procedure.
unsafe extern "system" fn messages(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    let ptr = data as *mut AppHandle;
    if message == WM_NCDESTROY {
        RemovePropW(hwnd, ACTIVATION_MARKER);
        RemoveWindowSubclass(hwnd, Some(messages), id);
        drop(Box::from_raw(ptr));
    } else if message as usize == id {
        let app = (*ptr).clone();
        match w {
            ACTIVATE => {
                dispatch(&app, Input::Restore(message_tick()));
            }
            TRAY => {
                let action = app.try_state::<Route>().and_then(|route| {
                    route
                        .tray
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .pop_front()
                });
                if let Some(event) = action {
                    event.deliver(&app);
                }
            }
            TIMEOUT => super::complete_close(&app, l as usize, false),
            _ => {}
        }
        return 0;
    } else if message == WM_CLOSE {
        dispatch(&(*ptr).clone(), Input::Close(message_tick()));
        return 0;
    } else if message == WM_SYSCOMMAND
        && matches!((w as u32) & 0xfff0, SC_RESTORE | SC_MINIMIZE | SC_MAXIMIZE)
        && !dispatch(&(*ptr).clone(), Input::System(message_tick()))
    {
        return 0;
    }
    DefSubclassProc(hwnd, message, w, l)
}

pub(crate) fn listen_for_activation(app: &AppHandle) -> std::io::Result<()> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| std::io::Error::other("main window unavailable"))?;
    let hwnd = window.hwnd().map_err(std::io::Error::other)?.0;
    unsafe {
        let id = RegisterWindowMessageW(ACTIVATION_MARKER);
        if id == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let address = Address {
            hwnd: hwnd as usize,
            message: id,
        };
        let (watchdog, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("leaguekit-window-timeout".into())
            .spawn(move || watch(address, rx))?;
        let ptr = Box::into_raw(Box::new(app.clone()));
        if SetWindowSubclass(hwnd, Some(messages), id as usize, ptr as usize) == 0 {
            let error = std::io::Error::last_os_error();
            drop(Box::from_raw(ptr));
            return Err(error);
        }
        if SetPropW(hwnd, ACTIVATION_MARKER, id as usize as _) == 0 {
            // The subclass still owns ptr and can minimize; no recovery route
            // is published until another instance can locate this HWND.
            return Err(std::io::Error::last_os_error());
        }
        app.manage(Route {
            address,
            watchdog,
            tray: Mutex::default(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::expand_tick;

    #[test]
    fn source_times_span_wrap_and_clock_skew() {
        let now = (1_u64 << 32) + 12;
        assert_eq!(expand_tick(u32::MAX - 7, now), now - 20);
        assert_eq!(expand_tick(10, now), now - 2);
        assert_eq!(expand_tick(13, now), now);
    }
}
