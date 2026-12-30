//! Isolated Windows message-loop regression tests for the main window.
//! Run from src-tauri with `cargo test --locked --offline --lib window_integration_tests -- --ignored --nocapture`.
//!
//! A single Tauri loop owns a non-focusable WebView2 with an in-memory page.
//! Tray inputs enter at the forwarding boundary, and registration replies can
//! be held without a running Explorer, real tray icon or user input.

use crate::{main_window, single_instance};
use std::{
    panic::{catch_unwind, resume_unwind, AssertUnwindSafe},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
        mpsc::{channel, Receiver, RecvTimeoutError},
    },
    thread::{self, sleep},
    time::{Duration, Instant, SystemTime},
};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::ClientToScreen,
    System::SystemInformation::GetTickCount64,
    UI::{
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::{
            DispatchMessageW, EnumChildWindows, GetClassNameW, GetClientRect, GetPropW,
            GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, PeekMessageW,
            PostMessageW, SendMessageTimeoutW, HTCAPTION, MSG, PM_REMOVE, SC_MINIMIZE, SC_RESTORE,
            SMTO_ABORTIFHUNG, WM_APP, WM_CLOSE, WM_NCHITTEST, WM_SYSCOMMAND,
        },
    },
};

const LIMIT: Duration = Duration::from_secs(5);
const FENCE: u32 = WM_APP + 0x4d6;
const BACKLOG: u32 = WM_APP + 0x4d7;
static DRAINED: AtomicUsize = AtomicUsize::new(0);
static BUSY: AtomicBool = AtomicBool::new(false);
static PUMPED: AtomicUsize = AtomicUsize::new(0);
static NAVIGATIONS: AtomicUsize = AtomicUsize::new(0);

const PAGE: &str = concat!(
    r#"<!doctype html><html data-native-drag><style>
       body {margin: 0}
       header {height: 30vh; display: flex}
       header > * {width: 25%}
    "#,
    include_str!("../../src/styles/windowGestures.css"),
    r#"</style><header data-window-drag="deep">
        <span>Grip</span><button>Min</button><button>Max</button><button>Close</button>
       </header><main>Body</main>"#
);

// Probe only visible WebView2 children owned by this process. Relative sample
// points in the 4 equal header cells and body work at any desktop DPI.
fn caption_hits(hwnd: HWND) -> Option<[bool; 5]> {
    struct Probe {
        origin: POINT,
        bounds: RECT,
        hits: [bool; 5],
        timeout: bool,
    }
    unsafe extern "system" fn sample(child: HWND, data: isize) -> i32 {
        let mut pid = 0;
        GetWindowThreadProcessId(child, &mut pid);
        if pid != std::process::id() || IsWindowVisible(child) == 0 {
            return 1;
        }
        let mut class = [0; 64];
        let len = GetClassNameW(child, class.as_mut_ptr(), class.len() as i32);
        let mut rect: RECT = std::mem::zeroed();
        if String::from_utf16_lossy(&class[..len as usize]) != "Chrome_WidgetWin_0"
            || GetWindowRect(child, &mut rect) == 0
        {
            return 1;
        }
        // Each app-region can be a separate child. Sample each point relative
        // to the whole WebView, and query only the children covering it.
        let probe = &mut *(data as *mut Probe);
        for (index, (column, percent)) in [(1, 15), (3, 15), (5, 15), (7, 15), (1, 60)]
            .into_iter()
            .enumerate()
        {
            let x = probe.origin.x + probe.bounds.right * column / 8;
            let y = probe.origin.y + probe.bounds.bottom * percent / 100;
            if x < rect.left || y < rect.top || x >= rect.right || y >= rect.bottom {
                continue;
            }
            let point = ((y << 16) | (x & 0xffff)) as isize;
            let mut hit = 0;
            if SendMessageTimeoutW(
                child,
                WM_NCHITTEST,
                0,
                point,
                SMTO_ABORTIFHUNG,
                120,
                &mut hit,
            ) == 0
            {
                probe.timeout = true;
                return 0;
            }
            probe.hits[index] |= hit == HTCAPTION as usize;
        }
        1
    }
    unsafe {
        let mut probe: Probe = std::mem::zeroed();
        assert_ne!(GetClientRect(hwnd, &mut probe.bounds), 0);
        assert_ne!(ClientToScreen(hwnd, &mut probe.origin), 0);
        EnumChildWindows(hwnd, Some(sample), std::ptr::addr_of_mut!(probe) as isize);
        assert!(!probe.timeout, "WebView2 hit test timed out");
        probe.hits[0].then_some(probe.hits)
    }
}

unsafe extern "system" fn observe(
    hwnd: HWND,
    msg: u32,
    w: usize,
    l: isize,
    _: usize,
    _: usize,
) -> isize {
    match msg {
        FENCE => {
            DRAINED.store(w, SeqCst);
            0
        }
        BACKLOG => {
            if BUSY.load(SeqCst) {
                // Leave another ordinary message waiting, so WM_TIMER is starved
                // even though the UI keeps dispatching posted messages.
                PostMessageW(hwnd, BACKLOG, 0, 0);
                PUMPED.fetch_add(1, SeqCst);
                sleep(Duration::from_millis(1));
            }
            0
        }
        _ => DefSubclassProc(hwnd, msg, w, l),
    }
}

fn wait_for(name: &str, condition: impl Fn() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < LIMIT, "timed out waiting for {name}");
        sleep(Duration::from_millis(2));
    }
}

#[derive(Debug, PartialEq)]
enum State {
    Hidden,
    Minimized,
    Visible,
}

struct Fixture {
    app: AppHandle,
    hwnd: usize,
    activation: u32,
    checks: Receiver<usize>,
    renderer: Receiver<String>,
    failures: Vec<String>,
}

impl Fixture {
    fn state(&self) -> State {
        unsafe {
            if IsWindowVisible(self.hwnd as HWND) == 0 {
                State::Hidden
            } else if IsIconic(self.hwnd as HWND) != 0 {
                State::Minimized
            } else {
                State::Visible
            }
        }
    }

    fn post(&self, msg: u32, w: usize) {
        assert_ne!(unsafe { PostMessageW(self.hwnd as HWND, msg, w, 0) }, 0);
    }

    fn ui<T: Send + 'static>(&self, f: impl FnOnce(&AppHandle) -> T + Send + 'static) -> T {
        let app = self.app.clone();
        let (tx, rx) = channel();
        self.app
            .run_on_main_thread(move || {
                let _ = tx.send(f(&app));
            })
            .unwrap();
        rx.recv_timeout(LIMIT).expect("UI callback")
    }

    fn reply(&self, ticket: usize) {
        main_window::post_registration(&self.app, ticket, true);
        self.fence();
    }

    fn tray_click(&self, tick: u32, reload: bool) {
        main_window::post_tray_action(&self.app, tick, reload);
    }

    fn close(&self) -> usize {
        self.post(WM_CLOSE, 0);
        self.checks.recv_timeout(LIMIT).expect("registration check")
    }

    fn drain(&self) {
        self.fence();
        for ticket in self.checks.try_iter() {
            self.reply(ticket);
        }
    }

    fn fence(&self) {
        // A Tauri callback alone can overtake a queued HWND message. Wait for
        // both queues before fulfilling any probes produced by this case.
        let token = DRAINED.load(SeqCst) + 1;
        self.post(FENCE, token);
        wait_for("window queue", || DRAINED.load(SeqCst) == token);
        self.ui(|_| ());
    }

    fn reset(&self) {
        self.post(self.activation, 0);
        self.drain();
        wait_for("activated", || self.state() == State::Visible);
        // Make the next action distinguishable at Win32 message time resolution.
        sleep(Duration::from_millis(35));
    }

    fn expect(&mut self, name: &str, expected: State) {
        self.drain();
        let actual = self.state();
        eprintln!("{name}: {actual:?} (expected {expected:?})");
        if actual != expected {
            self.failures
                .push(format!("{name}: {actual:?}, expected {expected:?}"));
        }
    }

    fn busy_renderer(&mut self) {
        self.reset();
        let probe = || caption_hits(self.hwnd as HWND);
        wait_for("WebView2 caption", || probe().is_some());
        let expected = Some([true, false, false, false, false]);
        assert_eq!(probe(), expected);
        let win = self.app.get_webview_window("main").unwrap();
        win.eval(
            r#"(() => {
            document.title = "running";
            const until = performance.now() + 900;
            while (performance.now() < until) {}
            document.title = "finished";
        })()"#,
        )
        .unwrap();
        assert_eq!(self.renderer.recv_timeout(LIMIT).unwrap(), "running");
        let start = Instant::now();
        assert_eq!(probe(), expected);
        let ticket = self.close();
        self.reply(ticket);
        self.expect("native close during JS work", State::Hidden);
        assert!(start.elapsed() < Duration::from_millis(750));
        assert!(
            self.renderer.try_recv().is_err(),
            "renderer already finished"
        );
        eprintln!(
            "caption probes and close while renderer busy took {:?}",
            start.elapsed()
        );
        assert_eq!(self.renderer.recv_timeout(LIMIT).unwrap(), "finished");
    }

    fn tray_order(&mut self) {
        use State::*;
        self.reset();
        let start = Instant::now();
        let ticket = self.close();
        self.reply(ticket);
        self.expect("prompt registration", Hidden);
        eprintln!("close with prompt reply took {:?}", start.elapsed());
        sleep(Duration::from_millis(35));
        self.tray_click(unsafe { GetTickCount64() as u32 }, false);
        self.expect("ordinary tray restore", Visible);

        self.reset();
        let ticket = self.close();
        self.ui(move |app| main_window::complete_close(app, ticket, false));
        self.expect("unregistered tray", Minimized);

        for stale in [false, true] {
            self.reset();
            let click = unsafe { GetTickCount64() as u32 };
            sleep(Duration::from_millis(35));
            let ticket = self.close();
            wait_for("timeout", || self.state() == Minimized);
            if stale {
                self.tray_click(click, false);
            }
            self.reply(ticket);
            self.expect(
                if stale {
                    "#01 delayed earlier click"
                } else {
                    "slow reply control"
                },
                Minimized,
            );
        }

        // A queued Tao wake-up can deliver a later click before WM_CLOSE.
        self.reset();
        let (entered, ready) = channel();
        let (release, gate) = channel();
        self.app
            .run_on_main_thread(move || {
                let _ = entered.send(());
                let _ = gate.recv_timeout(LIMIT);
            })
            .unwrap();
        ready.recv_timeout(LIMIT).unwrap();
        self.app.run_on_main_thread(|| {}).unwrap();
        self.post(WM_CLOSE, 0);
        sleep(Duration::from_millis(35));
        self.tray_click(unsafe { GetTickCount64() as u32 }, false);
        release.send(()).unwrap();
        self.expect("#01 queued close then click", Visible);

        self.reset();
        let before = NAVIGATIONS.load(SeqCst);
        let reload = unsafe { GetTickCount64() as u32 };
        sleep(Duration::from_millis(35));
        let ticket = self.close();
        self.tray_click(reload, true);
        self.reply(ticket);
        self.expect("#01 stale reload cannot cancel close", Hidden);
        sleep(Duration::from_millis(180));
        if NAVIGATIONS.load(SeqCst) != before {
            self.failures.push("#01 stale reload navigated".into());
        }
        let before = NAVIGATIONS.load(SeqCst);
        self.tray_click(unsafe { GetTickCount64() as u32 }, true);
        wait_for("fresh reload control", || NAVIGATIONS.load(SeqCst) > before);
        self.expect("fresh reload restores window", Visible);
    }

    fn deadline(&mut self) {
        use State::*;
        self.reset();
        BUSY.store(true, SeqCst);
        self.post(BACKLOG, 0);
        let ticket = self.close();
        sleep(Duration::from_millis(280));
        assert!(PUMPED.load(SeqCst) > 1, "backlog was not dispatched");
        self.expect("#02 timeout during backlog", Minimized);
        self.reply(ticket);
        BUSY.store(false, SeqCst);
        self.expect("#02 late success during backlog", Minimized);

        // Even an already-running callback can deliver success before Windows
        // gets to dispatch the timeout. Elapsed time alone must reject it.
        self.reset();
        let ticket = self.close();
        self.ui(move |app| {
            sleep(Duration::from_millis(210));
            main_window::complete_close(app, ticket, true);
        });
        self.expect("#02 overdue reply inside UI callback", Minimized);

        self.reset();
        let ticket = self.close();
        let hwnd = self.hwnd;
        // Intentionally drain only WM_CLOSE during this nested loop. The
        // second press after expiry must settle the original request even if
        // the ordinary watchdog message has not been dispatched yet.
        let expired = self.ui(move |_| unsafe {
            let hwnd = hwnd as HWND;
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(320) {
                let mut msg: MSG = std::mem::zeroed();
                if PostMessageW(hwnd, WM_CLOSE, 0, 0) == 0
                    || PeekMessageW(&mut msg, hwnd, WM_CLOSE, WM_CLOSE, PM_REMOVE) == 0
                {
                    return false;
                }
                DispatchMessageW(&msg);
                if IsIconic(hwnd) != 0 {
                    return true;
                }
                sleep(Duration::from_millis(25));
            }
            false
        });
        assert!(expired, "repeated close did not enforce original deadline");
        self.expect("#02 repeated close cannot defer timeout", Minimized);
        self.reply(ticket);

        for delay in [0, 220] {
            self.reset();
            self.post(WM_SYSCOMMAND, SC_MINIMIZE as usize);
            wait_for("minimized", || self.state() == Minimized);
            let ticket = self.close();
            sleep(Duration::from_millis(25));
            self.post(WM_SYSCOMMAND, SC_RESTORE as usize);
            wait_for("system restore", || self.state() == Visible);
            sleep(Duration::from_millis(delay));
            self.reply(ticket);
            self.expect(
                &format!("#03 system restore before reply (+{delay}ms)"),
                Visible,
            );
        }
    }

    fn queued_system_restore(&mut self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::SendNotifyMessageW;
        // Synchronously sent commands can be delivered by user32 ahead of
        // already posted messages and do not have their own GetMessageTime.
        for sent in [false, true] {
            self.reset();
            self.post(WM_SYSCOMMAND, SC_MINIMIZE as usize);
            wait_for("minimized", || self.state() == State::Minimized);
            let ticket = if sent { None } else { Some(self.close()) };
            let (entered, ready) = channel();
            let (release, gate) = channel();
            self.app
                .run_on_main_thread(move || {
                    let _ = entered.send(());
                    let _ = gate.recv_timeout(LIMIT);
                })
                .unwrap();
            ready.recv_timeout(LIMIT).unwrap();
            if let Some(ticket) = ticket {
                self.post(WM_SYSCOMMAND, SC_RESTORE as usize);
                main_window::post_registration(&self.app, ticket, true);
            } else {
                sleep(Duration::from_millis(35));
                self.post(WM_CLOSE, 0);
                sleep(Duration::from_millis(35));
                assert_ne!(
                    unsafe {
                        SendNotifyMessageW(self.hwnd as HWND, WM_SYSCOMMAND, SC_RESTORE as usize, 0)
                    },
                    0
                );
            }
            release.send(()).unwrap();
            self.expect(&format!("#03 queued restore, sent={sent}"), State::Visible);
        }
    }

    fn activation_order(&mut self) {
        use State::*;
        for nested in [false, true] {
            for close_first in [true, false] {
                self.reset();
                let mut pair = [WM_CLOSE, self.activation];
                if !close_first {
                    pair.reverse();
                }
                let hwnd = self.hwnd;
                let sent = self.ui(move |_| unsafe {
                    let hwnd = hwnd as HWND;
                    for msg in pair {
                        if PostMessageW(hwnd, msg, 0, 0) == 0 {
                            return false;
                        }
                    }
                    if nested {
                        // Keep Tao's callback borrowed while entering the nested pump.
                        for msg in pair {
                            let mut event: MSG = std::mem::zeroed();
                            if PeekMessageW(&mut event, hwnd, msg, msg, PM_REMOVE) == 0 {
                                return false;
                            }
                            DispatchMessageW(&event);
                        }
                    }
                    true
                });
                assert!(sent, "dispatching close and activation");
                self.expect(
                    &format!("#07 nested={nested}, close_first={close_first}"),
                    if close_first { Visible } else { Hidden },
                );
            }
        }
    }

    fn run(&mut self) {
        self.busy_renderer();
        self.tray_order();
        self.deadline();
        self.queued_system_restore();
        self.activation_order();
        self.reset();
        let hwnd = self.hwnd;
        self.ui(move |_| unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::RemovePropW(
                hwnd as HWND,
                main_window::native::ACTIVATION_MARKER,
            );
        });
        self.post(WM_CLOSE, 0);
        self.expect(
            "missing activation listener keeps taskbar recovery",
            State::Minimized,
        );
        assert!(self.failures.is_empty(), "{}", self.failures.join("\n"));
    }
}

#[test]
#[ignore = "Requires Windows WebView2 with native caption support and a desktop session"]
fn native_window_message_order() {
    // Time-bound even a deadlock inside the event loop. Never terminate other
    // tests in the same process or wait forever on a blocked UI join.
    let (done, finished) = channel();
    let pump = thread::spawn(move || {
        run_window();
        let _ = done.send(());
    });
    if let Err(RecvTimeoutError::Timeout) = finished.recv_timeout(Duration::from_secs(45)) {
        panic!("native window regression exceeded 45 seconds");
    }
    if let Err(err) = pump.join() {
        resume_unwind(err);
    }
}

fn run_window() {
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let profile = std::env::temp_dir().join(format!("leaguekit-window-test-{nonce}"));
    std::fs::create_dir(&profile).unwrap();
    let data_directory = profile.clone();
    let mut context = tauri::generate_context!();
    context.config_mut().app.windows.clear();
    context.config_mut().identifier = "com.leaguekit.windowtest".into();
    let (requests, checks) = channel::<usize>();
    let (done, result) = channel();
    let (events, renderer) = channel();
    let app = tauri::Builder::default()
        .any_thread()
        .register_uri_scheme_protocol("fixture", |_, _| {
            tauri::http::Response::builder()
                .header("Content-Type", "text/html; charset=utf-8")
                .body(PAGE.as_bytes())
                .unwrap()
        })
        .manage(main_window::VisibilityState::default())
        .manage(main_window::DragState::default())
        .manage(requests)
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                main_window::hide_to_tray(window);
            }
        })
        .setup(move |app| {
            let win = WebviewWindowBuilder::new(
                app,
                "main",
                WebviewUrl::CustomProtocol("fixture://localhost/".parse()?),
            )
            .data_directory(data_directory)
            .on_navigation(|_| {
                NAVIGATIONS.fetch_add(1, SeqCst);
                true
            })
            .on_document_title_changed(move |_, title| {
                if matches!(title.as_str(), "running" | "finished") {
                    let _ = events.send(title);
                }
            })
            .title("Window order regression fixture")
            .inner_size(320., 160.)
            .visible(false)
            .decorations(false)
            .focusable(false)
            .focused(false)
            .skip_taskbar(true)
            .build()?;
            // Keep WM_NCHITTEST coordinates within the signed 16-bit range
            // regardless of the host display's scaling factor.
            win.set_position(tauri::PhysicalPosition::new(-20000, -20000))?;
            single_instance::listen_for_activation(app.handle())?;
            let hwnd = win.hwnd()?.0;
            let activation =
                unsafe { GetPropW(hwnd, main_window::native::ACTIVATION_MARKER) as u32 };
            if activation == 0 || unsafe { SetWindowSubclass(hwnd, Some(observe), 1, 0) } == 0 {
                return Err("Cannot observe test HWND".into());
            }
            let mut fixture = Fixture {
                app: app.handle().clone(),
                hwnd: hwnd as usize,
                activation,
                checks,
                renderer,
                failures: vec![],
            };
            thread::spawn(move || {
                let outcome = catch_unwind(AssertUnwindSafe(|| fixture.run()));
                let _ = done.send(outcome);
                // Destroy the only WebView2 before the event loop exits so its
                // browser process can release the temporary profile.
                if win.destroy().is_err() {
                    fixture.app.exit(1);
                }
            });
            Ok(())
        })
        .build(context)
        .unwrap();
    let code = app.run_return(|_, _| {});
    // WebView2 may keep a profile file open briefly during process shutdown.
    wait_for("isolated profile cleanup", || {
        std::fs::remove_dir_all(&profile).is_ok()
    });
    assert_eq!(code, 0);
    if let Err(err) = result.try_recv().expect("window test result") {
        resume_unwind(err);
    }
}
