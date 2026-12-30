//! Exercise Win32 queues on message-only windows. No Explorer registration,
//! Tauri runtime, WebView, visible menus or actual input are used.
use super::*;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetMenuItemCount, GetMenuStringW, PeekMessageW, HWND_MESSAGE, MF_BYPOSITION, PM_REMOVE,
};

fn dispatch(id: u32, delay_ms: u64) -> u32 {
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    unsafe {
        assert_ne!(
            PeekMessageW(&mut msg, std::ptr::null_mut(), id, id, PM_REMOVE),
            0
        );
        std::thread::sleep(Duration::from_millis(delay_ms));
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    msg.time
}

#[test]
fn nested_dispatch_preserves_tooltip_and_registration_request() {
    let endpoint = Endpoint::default();
    let window = DispatchWindow::new(HWND_MESSAGE).unwrap();
    assert!(endpoint.publish(window.hwnd));
    assert!(endpoint.post(0));
    assert!(endpoint.post(23));
    // A modal menu dispatches ordinary HWND messages without running
    // the outer pump's thread-specific match on CHECK.
    dispatch(CHECK, 0);
    dispatch(CHECK, 0);
    assert_eq!(window.next(), Some(Request::Refresh(0)));
    assert_eq!(window.next(), Some(Request::Refresh(23)));
    assert_eq!(window.next(), None);
}

#[test]
fn warning_updates_while_a_menu_is_open_need_one_refresh() {
    let endpoint = Endpoint::default();
    let window = DispatchWindow::new(HWND_MESSAGE).unwrap();
    assert!(endpoint.publish(window.hwnd));
    for _ in 0..12 {
        assert!(endpoint.post(0));
        dispatch(CHECK, 0);
    }
    assert_eq!(window.next(), Some(Request::Refresh(0)));
    assert_eq!(window.next(), None);
}

#[test]
fn tray_callbacks_accept_only_our_icon_and_recognized_mouse_events() {
    use windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONDOWN;
    let window = DispatchWindow::new(HWND_MESSAGE).unwrap();
    for (w, l) in [(99, WM_LBUTTONUP), (ICON_ID, WM_LBUTTONDOWN)] {
        assert_ne!(
            unsafe { PostMessageW(window.hwnd, NOTIFY, w as usize, l as isize) },
            0
        );
        dispatch(NOTIFY, 0);
        assert_eq!(window.next(), None);
    }
    assert_ne!(
        unsafe { PostMessageW(window.hwnd, NOTIFY, ICON_ID as usize, WM_RBUTTONUP as isize) },
        0
    );
    dispatch(NOTIFY, 0);
    assert_eq!(window.next(), Some(Request::Menu));
}

#[test]
fn delayed_click_and_menu_selection_keep_the_original_message_time_once() {
    let window = DispatchWindow::new(HWND_MESSAGE).unwrap();
    for (message, w, l, action) in [
        (NOTIFY, ICON_ID as usize, WM_LBUTTONUP as isize, "show"),
        (WM_COMMAND, 1, 0, "show"),
        (WM_COMMAND, 2, 0, "reload-main"),
    ] {
        assert_ne!(unsafe { PostMessageW(window.hwnd, message, w, l) }, 0);
        let tick = dispatch(message, 40);
        assert_eq!(window.next(), Some(Request::Action(action, tick)));
        assert_eq!(window.next(), None);
    }
}

#[test]
fn explorer_restart_is_handled_after_the_callback_returns() {
    let window = DispatchWindow::new(HWND_MESSAGE).unwrap();
    let id = window.inbox.taskbar_created;
    assert_ne!(id, 0);
    assert_ne!(unsafe { PostMessageW(window.hwnd, id, 0, 0) }, 0);
    dispatch(id, 0);
    assert_eq!(window.next(), Some(Request::Register));
}

#[test]
fn menu_preserves_all_commands_and_chinese_labels() {
    let menu = PopupMenu::new().unwrap();
    assert_eq!(unsafe { GetMenuItemCount(menu.0) }, ITEMS.len() as i32);
    for (i, (_, label)) in ITEMS.iter().enumerate() {
        let mut text = [0u16; 128];
        let len =
            unsafe { GetMenuStringW(menu.0, i as u32, text.as_mut_ptr(), 128, MF_BYPOSITION) };
        assert_eq!(String::from_utf16(&text[..len as usize]).unwrap(), *label);
    }
}

#[test]
fn startup_cannot_publish_a_window_after_shutdown() {
    let endpoint = Endpoint::default();
    endpoint.stop();
    let window = DispatchWindow::new(HWND_MESSAGE).unwrap();
    assert!(!endpoint.publish(window.hwnd));
    assert!(!endpoint.post(37));
}

fn exit_with_delay(delay: Duration) -> (bool, Duration) {
    let (ready, rx) = mpsc::channel();
    let (done, ack) = mpsc::channel();
    let worker = Worker::spawn(move |endpoint| {
        let window = DispatchWindow::new(HWND_MESSAGE)?;
        assert!(endpoint.publish(window.hwnd));
        ready.send(()).unwrap();
        while !endpoint.stopping() && pump_one()? {}
        assert!(endpoint.stopping());
        std::thread::sleep(delay);
        done.send(()).unwrap();
        Ok(())
    })
    .unwrap();
    rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let start = Instant::now();
    let stopped = worker.shutdown();
    let elapsed = start.elapsed();
    let cleaned = ack.try_recv().is_ok();
    if !cleaned {
        ack.recv_timeout(Duration::from_secs(2)).unwrap();
    }
    worker.thread.join().unwrap();
    assert_eq!(stopped, cleaned);
    (cleaned, elapsed)
}

#[test]
fn shutdown_waits_for_cleanup_confirmation() {
    let (cleaned, elapsed) = exit_with_delay(Duration::from_millis(35));
    assert!(cleaned, "returned before tray cleanup after {elapsed:?}");
}

#[test]
fn shutdown_stops_waiting_for_a_stalled_shell() {
    let (cleaned, elapsed) = exit_with_delay(Duration::from_millis(1200));
    assert!(!cleaned);
    assert!(elapsed < Duration::from_millis(900), "blocked {elapsed:?}");
}
