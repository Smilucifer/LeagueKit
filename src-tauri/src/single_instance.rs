//! Windows named-mutex single-instance guard so LeagueKit never spawns duplicate tray icons or 12 windows.

#[cfg(windows)]
pub struct SingleInstanceGuard {
    handle: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(not(windows))]
pub struct SingleInstanceGuard;

#[cfg(windows)]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.handle);
            }
            self.handle = std::ptr::null_mut();
        }
    }
}

/// Try to acquire the global single-instance lock.
/// Returns Some(guard) if this is the primary instance, or None after focusing the existing window.
#[cfg(windows)]
pub fn acquire_or_focus_existing() -> Option<SingleInstanceGuard> {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    let mut name: Vec<u16> = "Local\\LeagueKit_v2_SingleInstance"
        .encode_utf16()
        .collect();
    name.push(0);

    let is_relaunch = std::env::args().any(|a| a == "--relaunch");
    let attempts = if is_relaunch { 25 } else { 1 };

    unsafe {
        for attempt in 0..attempts {
            let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            let error = GetLastError();
            // A running elevated instance can own the mutex even if this
            // process cannot open it. Do not launch a second database owner.
            if handle.is_null() && error != ERROR_ACCESS_DENIED {
                return Some(SingleInstanceGuard {
                    handle: std::ptr::null_mut(),
                });
            }
            if handle.is_null() || error == ERROR_ALREADY_EXISTS {
                if !handle.is_null() {
                    windows_sys::Win32::Foundation::CloseHandle(handle);
                }
                if attempt + 1 < attempts {
                    std::thread::sleep(std::time::Duration::from_millis(120));
                    continue;
                }
                if !activation::notify_primary() {
                    activation::show_recovery_hint();
                }
                return None;
            }
            return Some(SingleInstanceGuard { handle });
        }
        None
    }
}

#[cfg(not(windows))]
pub fn acquire_or_focus_existing() -> Option<SingleInstanceGuard> {
    Some(SingleInstanceGuard)
}

#[cfg(windows)]
pub(crate) use crate::main_window::native::listen_for_activation;

#[cfg(windows)]
mod activation {
    use crate::main_window::native::ACTIVATION_MARKER;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, FindWindowExW, GetPropW, GetWindowThreadProcessId, MessageBoxW,
        PostMessageW, RegisterWindowMessageW, MB_ICONINFORMATION, MB_OK,
    };

    // Never modify another process's HWND. Both requests enter the same window
    // message queue, without a second listener thread that can invert their order.
    pub(super) fn notify_primary() -> bool {
        let title: Vec<u16> = "LeagueKit\0".encode_utf16().collect();
        let message = unsafe { RegisterWindowMessageW(ACTIVATION_MARKER) };
        if message == 0 {
            return false;
        }
        // The mutex is acquired before WebView2 and the database are ready.
        // Only the second process waits. Older builds have no protocol marker.
        for _ in 0..30 {
            unsafe {
                let mut hwnd = std::ptr::null_mut();
                loop {
                    hwnd =
                        FindWindowExW(std::ptr::null_mut(), hwnd, std::ptr::null(), title.as_ptr());
                    if hwnd.is_null() {
                        break;
                    }
                    if GetPropW(hwnd, ACTIVATION_MARKER) as usize != message as usize {
                        continue;
                    }
                    let mut pid = 0;
                    GetWindowThreadProcessId(hwnd, &mut pid);
                    if pid != 0 {
                        AllowSetForegroundWindow(pid);
                    }
                    return PostMessageW(hwnd, message, 0, 0) != 0;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(80));
        }
        false
    }

    pub(super) fn show_recovery_hint() {
        let title: Vec<_> = "LeagueKit 已在运行\0".encode_utf16().collect();
        let text: Vec<_> = "暂时无法唤起已有窗口。如果正在启动，请稍候。也可以右键点击托盘图标，选择“打开 LeagueKit 主窗口”。\n\n如果后台运行的是旧版本，请在托盘菜单中选择“彻底退出”，再重新打开新版。\0".encode_utf16().collect();
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }
}
