//! One thread owns the tray HWND, menu and shell registration. Neither Tauri's
//! UI loop nor a nested TrackPopupMenu callback ever waits on Explorer.

use super::{menu_action, tooltip, ITEMS};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::ptr::{null, null_mut};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use std::thread::JoinHandle;
use tauri::{AppHandle, Manager};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM},
    System::{SystemInformation::GetTickCount64, Threading::WaitForSingleObject},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            ChangeWindowMessageFilterEx, CreateWindowExW, DestroyWindow, DispatchMessageW, EndMenu,
            GetMessageTime, GetMessageW, InSendMessage, PostMessageW, RegisterWindowMessageW,
            TranslateMessage, MSG, MSGFLT_ALLOW, WM_APP, WM_CLOSE, WM_COMMAND, WM_LBUTTONUP,
            WM_NULL, WM_RBUTTONUP, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
        },
    },
};

mod native;
use native::{PopupMenu, TrayIcon};
#[cfg(test)]
mod tests;

const ICON_ID: u32 = 1;
const NOTIFY: u32 = WM_APP + 1;
const CHECK: u32 = WM_APP + 2;
const STOP: u32 = WM_APP + 3;
const STOPPED: usize = usize::MAX;
const EXIT_WAIT_MS: u32 = 300;

pub(super) fn start(app: &tauri::App) -> io::Result<()> {
    let handle = app.handle().clone();
    app.manage(Worker::spawn(move |endpoint| run(&handle, endpoint))?);
    Ok(())
}

pub(super) fn post(app: &AppHandle, ticket: usize) -> bool {
    app.try_state::<Worker>()
        .is_some_and(|worker| worker.endpoint.post(ticket))
}

pub(super) fn request_stop(app: &AppHandle) {
    if let Some(worker) = app.try_state::<Worker>() {
        worker.endpoint.stop();
    }
}

pub(super) fn shutdown(app: &AppHandle) {
    if let Some(worker) = app.try_state::<Worker>() {
        if !worker.shutdown() {
            tracing::warn!(EXIT_WAIT_MS, "Tray cleanup did not finish before exit");
        }
    }
}

// Zero while starting, a live HWND while accepting requests, then STOPPED.
// A slow startup must not publish its HWND after an early exit request.
#[derive(Default)]
struct Endpoint(AtomicUsize);

impl Endpoint {
    fn publish(&self, hwnd: HWND) -> bool {
        self.0
            .compare_exchange(0, hwnd as usize, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    fn post(&self, ticket: usize) -> bool {
        let target = self.0.load(Ordering::Acquire);
        !matches!(target, 0 | STOPPED)
            && unsafe { PostMessageW(target as HWND, CHECK, ticket, 0) != 0 }
    }

    fn stop(&self) {
        let target = self.0.swap(STOPPED, Ordering::AcqRel);
        if !matches!(target, 0 | STOPPED) {
            unsafe { PostMessageW(target as HWND, STOP, 0, 0) };
        }
    }

    fn stopping(&self) -> bool {
        self.0.load(Ordering::Acquire) == STOPPED
    }
}

struct Worker {
    endpoint: Arc<Endpoint>,
    thread: JoinHandle<()>,
}

impl Worker {
    fn spawn(run: impl FnOnce(&Endpoint) -> io::Result<()> + Send + 'static) -> io::Result<Self> {
        let endpoint = Arc::new(Endpoint::default());
        let target = endpoint.clone();
        let thread = std::thread::Builder::new()
            .name("leaguekit-tray".into())
            .spawn(move || {
                let result = run(&target);
                target.0.store(STOPPED, Ordering::Release);
                if let Err(err) = result {
                    tracing::error!(%err, "Tray unavailable, closing will minimize");
                }
            })?;
        Ok(Self { endpoint, thread })
    }

    fn shutdown(&self) -> bool {
        self.endpoint.stop();
        // Thread termination confirms all thread-owned RAII destructors ran,
        // including NIM_DELETE. Never join indefinitely if the shell is hung.
        unsafe { WaitForSingleObject(self.thread.as_raw_handle(), EXIT_WAIT_MS) == WAIT_OBJECT_0 }
    }
}

fn run(app: &AppHandle, endpoint: &Endpoint) -> io::Result<()> {
    let window = DispatchWindow::new(null_mut())?;
    let menu = PopupMenu::new()?;
    let mut icon = TrayIcon::new(window.hwnd)?;
    if !endpoint.publish(window.hwnd) {
        return Ok(());
    }
    icon.register();
    while !endpoint.stopping() {
        match window.next() {
            Some(Request::Register) => icon.register(),
            Some(Request::Refresh(ticket)) => {
                let ready = icon.refresh();
                if ticket != 0 && !endpoint.stopping() {
                    crate::main_window::post_registration(app, ticket, ready);
                }
            }
            Some(Request::Action(action @ ("show" | "reload-main"), tick)) => {
                crate::main_window::post_tray_action(app, tick, action == "reload-main");
            }
            Some(Request::Action(action, _)) => {
                let handle = app.clone();
                let _ = app.run_on_main_thread(move || menu_action(&handle, action));
            }
            Some(Request::Menu) => {
                window.inbox.menu_open.set(true);
                menu.show(window.hwnd);
                window.inbox.menu_open.set(false);
            }
            None if !pump_one()? => break,
            None => {}
        }
    }
    Ok(())
}

fn pump_one() -> io::Result<bool> {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        match GetMessageW(&mut msg, null_mut(), 0, 0) {
            -1 => Err(io::Error::last_os_error()),
            0 => Ok(false),
            _ => {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
                Ok(true)
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum Request {
    Refresh(usize),
    Register,
    Action(&'static str, u32),
    Menu,
}

struct Inbox {
    taskbar_created: u32,
    menu_open: Cell<bool>,
    pending: RefCell<VecDeque<Request>>,
}

struct DispatchWindow {
    hwnd: HWND,
    inbox: Box<Inbox>,
}

impl DispatchWindow {
    fn new(parent: HWND) -> io::Result<Self> {
        unsafe {
            // A hidden top-level window receives Explorer's TaskbarCreated
            // broadcast, unlike HWND_MESSAGE. Tests use the latter.
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                windows_sys::w!("STATIC"),
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                parent,
                null_mut(),
                null_mut(),
                null(),
            );
            if hwnd.is_null() {
                return Err(io::Error::last_os_error());
            }
            let taskbar_created = RegisterWindowMessageW(windows_sys::w!("TaskbarCreated"));
            let inbox = Box::new(Inbox {
                taskbar_created,
                menu_open: Cell::new(false),
                pending: RefCell::default(),
            });
            let window = Self { hwnd, inbox };
            let data = &*window.inbox as *const Inbox as usize;
            if SetWindowSubclass(hwnd, Some(receive), 1, data) == 0 {
                return Err(io::Error::last_os_error());
            }
            // An elevated build can receive callbacks from a non-elevated
            // Explorer. Allow only its two notifications on this specific HWND,
            // never menu commands or internal control messages.
            for message in [taskbar_created, NOTIFY] {
                if message == 0
                    || ChangeWindowMessageFilterEx(hwnd, message, MSGFLT_ALLOW, null_mut()) == 0
                {
                    tracing::warn!(message, "Unable to allow Explorer tray notifications");
                }
            }
            Ok(window)
        }
    }

    fn next(&self) -> Option<Request> {
        self.inbox.pending.borrow_mut().pop_front()
    }
}

impl Drop for DispatchWindow {
    fn drop(&mut self) {
        unsafe {
            RemoveWindowSubclass(self.hwnd, Some(receive), 1);
            DestroyWindow(self.hwnd);
        }
    }
}

fn message_tick() -> u32 {
    match unsafe { GetMessageTime() } as u32 {
        0 => unsafe { GetTickCount64() as u32 },
        tick => tick,
    }
}

unsafe extern "system" fn receive(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    // The owning thread removes the subclass before dropping the boxed inbox.
    // Keep all RefCell borrows shorter than any call back into user32.
    let inbox = &*(data as *const Inbox);
    let request = match message {
        CHECK => Request::Refresh(w),
        NOTIFY if w == ICON_ID as usize => match l {
            event if event == WM_LBUTTONUP as LPARAM => Request::Action("show", message_tick()),
            event if event == WM_RBUTTONUP as LPARAM && !inbox.menu_open.get() => Request::Menu,
            _ => return 0,
        },
        WM_COMMAND if l == 0 && (1..=ITEMS.len()).contains(&w) => {
            Request::Action(ITEMS[w - 1].0, message_tick())
        }
        STOP => {
            if inbox.menu_open.get() {
                EndMenu();
            }
            return 0;
        }
        WM_CLOSE => return 0,
        id if id != 0 && id == inbox.taskbar_created => Request::Register,
        _ => return DefSubclassProc(hwnd, message, w, l),
    };
    // A warning reads the latest shared tooltip, so it can wait for an open
    // menu and subsequent warnings need no extra shell calls. A real close
    // has a short deadline and should not wait for an arbitrary menu dwell.
    let warning = request == Request::Refresh(0);
    if warning && inbox.pending.borrow().back() == Some(&request) {
        return 0;
    }
    inbox.pending.borrow_mut().push_back(request);
    if !warning && inbox.menu_open.get() {
        EndMenu();
    }
    // GetMessage can process a synchronous broadcast without returning.
    if message == inbox.taskbar_created || InSendMessage() != 0 {
        PostMessageW(hwnd, WM_NULL, 0, 0);
    }
    0
}
