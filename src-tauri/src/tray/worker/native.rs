//! All native resources are created, used and released on the tray thread.

use super::{tooltip, ICON_ID, ITEMS, NOTIFY};
use std::io;
use std::ptr::null;
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Shell::{
            Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
            NOTIFYICONDATAW,
        },
        WindowsAndMessaging::{
            AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, GetSystemMetrics,
            LoadImageW, PostMessageW, SetForegroundWindow, TrackPopupMenu, HICON, HMENU,
            IMAGE_ICON, MF_STRING, SM_CXSMICON, SM_CYSMICON, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
            WM_NULL,
        },
    },
};

pub(super) struct PopupMenu(pub(super) HMENU);

impl PopupMenu {
    pub(super) fn new() -> io::Result<Self> {
        let handle = unsafe { CreatePopupMenu() };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let menu = Self(handle);
        for (i, (_, label)) in ITEMS.iter().enumerate() {
            let label: Vec<_> = label.encode_utf16().chain(Some(0)).collect();
            if unsafe { AppendMenuW(handle, MF_STRING, i + 1, label.as_ptr()) } == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(menu)
    }

    pub(super) fn show(&self, hwnd: HWND) {
        let mut point = POINT { x: 0, y: 0 };
        unsafe {
            if GetCursorPos(&mut point) == 0 {
                return;
            }
            // Only the user's right-click opens a menu. Its hidden owner
            // needs foreground activation for outside clicks to dismiss it.
            SetForegroundWindow(hwnd);
            TrackPopupMenu(
                self.0,
                TPM_BOTTOMALIGN | TPM_LEFTALIGN,
                point.x,
                point.y,
                0,
                hwnd,
                null(),
            );
            PostMessageW(hwnd, WM_NULL, 0, 0);
        }
    }
}

impl Drop for PopupMenu {
    fn drop(&mut self) {
        unsafe { DestroyMenu(self.0) };
    }
}

pub(super) struct TrayIcon {
    hwnd: HWND,
    icon: HICON,
    registered: bool,
}

impl TrayIcon {
    pub(super) fn new(hwnd: HWND) -> io::Result<Self> {
        // tauri-build embeds the configured .ico at this resource ID.
        let icon = unsafe {
            LoadImageW(
                GetModuleHandleW(null()),
                tauri::utils::platform::WINDOWS_APP_ICON_RESOURCE_ID as *const u16,
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                0,
            )
        };
        if icon.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            hwnd,
            icon,
            registered: false,
        })
    }

    fn data(&self, flags: u32) -> NOTIFYICONDATAW {
        let mut tip = [0u16; 128];
        for (slot, unit) in tip[..127].iter_mut().zip(tooltip().encode_utf16()) {
            *slot = unit;
        }
        NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: ICON_ID,
            uFlags: flags,
            uCallbackMessage: NOTIFY,
            hIcon: self.icon,
            szTip: tip,
            ..unsafe { std::mem::zeroed() }
        }
    }

    pub(super) fn register(&mut self) {
        let data = self.data(NIF_ICON | NIF_MESSAGE | NIF_TIP);
        // TaskbarCreated can also arrive when a registration still exists.
        unsafe {
            if Shell_NotifyIconW(NIM_ADD, &data) == 0 && Shell_NotifyIconW(NIM_MODIFY, &data) == 0 {
                tracing::warn!("Tray registration unavailable, closing will minimize");
            } else {
                self.registered = true;
            }
        }
    }

    pub(super) fn refresh(&self) -> bool {
        // This checks actual shell registration even for an overflow icon.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &self.data(NIF_TIP)) != 0 }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            if self.registered && Shell_NotifyIconW(NIM_DELETE, &self.data(0)) == 0 {
                tracing::warn!("Shell did not confirm tray removal");
            }
            DestroyIcon(self.icon);
        }
    }
}

#[test]
fn embedded_icon_and_tooltip_load_without_invoking_explorer() {
    let icon = TrayIcon::new(std::ptr::null_mut()).unwrap();
    let data = icon.data(NIF_ICON | NIF_MESSAGE | NIF_TIP);
    assert!(!data.hIcon.is_null());
    let tip = data.szTip;
    let end = tip.iter().position(|c| *c == 0).unwrap();
    assert_eq!(String::from_utf16(&tip[..end]).unwrap(), tooltip());
}
