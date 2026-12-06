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
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
    };

    let mut name: Vec<u16> = "Local\\LeagueKit_v2_SingleInstance".encode_utf16().collect();
    name.push(0);

    let is_relaunch = std::env::args().any(|a| a == "--relaunch");
    let attempts = if is_relaunch { 25 } else { 1 };

    unsafe {
        for attempt in 0..attempts {
            let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            if handle.is_null() {
                return Some(SingleInstanceGuard {
                    handle: std::ptr::null_mut(),
                });
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                windows_sys::Win32::Foundation::CloseHandle(handle);
                if attempt + 1 < attempts {
                    std::thread::sleep(std::time::Duration::from_millis(120));
                    continue;
                }
                let mut title: Vec<u16> = "LeagueKit".encode_utf16().collect();
                title.push(0);
                let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
                if !hwnd.is_null() {
                    ShowWindow(hwnd, SW_SHOW);
                    ShowWindow(hwnd, SW_RESTORE);
                    SetForegroundWindow(hwnd);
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
