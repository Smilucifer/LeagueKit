//! Triple-engine Win32 global hotkey listener & elevation diagnostics on a dedicated message-pump thread.
//!
//! - Engine 1: Win32 `RegisterHotKey` (`WM_HOTKEY`) for OCR (default F8) and side-overlays (default F6).
//! - Engine 2: Win32 Raw Input (`RIDEV_INPUTSINK` on `HWND_MESSAGE`) receiving passive `WM_INPUT`.
//! - Engine 3: Lightweight 30ms `WM_TIMER` + `GetAsyncKeyState` rising-edge detector (resilient against
//!   DirectInput / Tencent ACE `SGuard64` filtering `WM_HOTKEY` & `WM_INPUT` while LoL is focused).
//! - Never hooks or intercepts `Esc` so the game's native Esc menu is never disrupted.
//! - 250ms per-action deduplication guarantees each keypress fires strictly once.

use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    TriggerOcr,
    ToggleSideOverlays,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyBindStatus {
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub pending: bool,
    pub ocr_combo: String,
    pub ocr_bound: bool,
    pub ocr_error: u32,
    pub side_combo: String,
    pub side_bound: bool,
    pub side_error: u32,
    pub raw_input_active: bool,
    pub self_elevated: bool,
    pub riot_elevated: bool,
}

impl Default for HotkeyBindStatus {
    fn default() -> Self {
        Self {
            revision: 0,
            pending: false,
            ocr_combo: String::new(),
            ocr_bound: false,
            ocr_error: 0,
            side_combo: "F6".to_string(),
            side_bound: false,
            side_error: 0,
            raw_input_active: false,
            self_elevated: false,
            riot_elevated: false,
        }
    }
}

impl HotkeyBindStatus {
    fn replace_bindings(&mut self, mut next: Self) {
        next.revision = self.revision + 1;
        next.self_elevated = self.self_elevated;
        next.riot_elevated = self.riot_elevated;
        *self = next;
    }
}

/// Parse a hotkey combo string (e.g. "F8", "Alt+`", "F7", "F6", "Alt+S", "Ctrl+Shift+F9", "Numpad1")
/// into Win32 (modifiers, virtual_key). Always sets MOD_NOREPEAT (0x4000).
pub fn parse_hotkey_combo(raw: &str) -> Option<(u32, u32)> {
    const MOD_ALT: u32 = 0x0001;
    const MOD_CONTROL: u32 = 0x0002;
    const MOD_SHIFT: u32 = 0x0004;
    const MOD_NOREPEAT: u32 = 0x4000;

    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut mods = MOD_NOREPEAT;
    let mut key_part: Option<&str> = None;

    for token in trimmed.split('+').map(|s| s.trim()).filter(|s| !s.is_empty()) {
        match token.to_ascii_lowercase().as_str() {
            "alt" => mods |= MOD_ALT,
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "shift" => mods |= MOD_SHIFT,
            _ => key_part = Some(token),
        }
    }

    let key = key_part?;
    let upper = key.to_ascii_uppercase();
    let vk: u32 = match upper.as_str() {
        "F1" => 0x70,
        "F2" => 0x71,
        "F3" => 0x72,
        "F4" => 0x73,
        "F5" => 0x74,
        "F6" => 0x75,
        "F7" => 0x76,
        "F8" => 0x77,
        "F9" => 0x78,
        "F10" => 0x79,
        "F11" => 0x7A,
        "F12" => 0x7B,
        "`" | "BACKTICK" | "OEM_3" | "TILDE" => 0xC0,
        "-" | "MINUS" => 0xBD,
        "=" | "EQUAL" => 0xBB,
        "[" | "BRACKETLEFT" => 0xDB,
        "]" | "BRACKETRIGHT" => 0xDD,
        "\\" | "BACKSLASH" => 0xDC,
        ";" | "SEMICOLON" => 0xBA,
        "'" | "QUOTE" => 0xDE,
        "," | "COMMA" => 0xBC,
        "." | "PERIOD" => 0xBE,
        "/" | "SLASH" => 0xBF,
        "SPACE" => 0x20,
        "TAB" => 0x09,
        "INSERT" => 0x2D,
        "DELETE" | "DEL" => 0x2E,
        "HOME" => 0x24,
        "END" => 0x23,
        "PAGEUP" => 0x21,
        "PAGEDOWN" => 0x22,
        "UP" | "ARROWUP" => 0x26,
        "DOWN" | "ARROWDOWN" => 0x28,
        "LEFT" | "ARROWLEFT" => 0x25,
        "RIGHT" | "ARROWRIGHT" => 0x27,
        "ESC" | "ESCAPE" => 0x1B,
        "NUMPAD0" => 0x60,
        "NUMPAD1" => 0x61,
        "NUMPAD2" => 0x62,
        "NUMPAD3" => 0x63,
        "NUMPAD4" => 0x64,
        "NUMPAD5" => 0x65,
        "NUMPAD6" => 0x66,
        "NUMPAD7" => 0x67,
        "NUMPAD8" => 0x68,
        "NUMPAD9" => 0x69,
        "NUMPADMULTIPLY" => 0x6A,
        "NUMPADADD" => 0x6B,
        "NUMPADSUBTRACT" => 0x6D,
        "NUMPADDECIMAL" => 0x6E,
        "NUMPADDIVIDE" => 0x6F,
        s if s.len() == 1 => {
            let b = s.as_bytes()[0];
            if b.is_ascii_uppercase() || b.is_ascii_digit() {
                b as u32
            } else {
                return None;
            }
        }
        _ => return None,
    };

    Some((mods, vk))
}

/// Keep the game's Esc menu and Windows' Alt+F4 available, even for old settings.
pub fn parse_bindable_hotkey_combo(raw: &str) -> Option<(u32, u32)> {
    let (mods, vk) = parse_hotkey_combo(raw)?;
    if matches!((mods & 0x0007, vk), (0, 0x1B) | (1, 0x73)) {
        return None;
    }
    Some((mods, vk))
}

#[cfg(windows)]
pub fn is_current_process_elevated() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elev: TOKEN_ELEVATION = std::mem::zeroed();
        let mut ret_len: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elev as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        );
        CloseHandle(token);
        ok != 0 && elev.TokenIsElevated != 0
    }
}

#[cfg(not(windows))]
pub fn is_current_process_elevated() -> bool {
    false
}

#[cfg(windows)]
pub fn is_riot_process_elevated() -> bool {
    use sysinfo::{ProcessesToUpdate, System};
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);

    let targets = [
        "league of legends.exe",
        "leagueclientux.exe",
        "leagueclient.exe",
        "wegame.exe",
    ];
    let self_elev = is_current_process_elevated();

    for proc_info in sys.processes().values() {
        let name = proc_info.name().to_string_lossy().to_ascii_lowercase();
        if !targets.iter().any(|t| name == *t) {
            continue;
        }
        let pid = proc_info.pid().as_u32();
        unsafe {
            let hp = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if hp.is_null() {
                if !self_elev && GetLastError() == ERROR_ACCESS_DENIED {
                    return true;
                }
                continue;
            }
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(hp, TOKEN_QUERY, &mut token) == 0 {
                let err = GetLastError();
                CloseHandle(hp);
                if !self_elev && err == ERROR_ACCESS_DENIED {
                    return true;
                }
                continue;
            }
            let mut elev: TOKEN_ELEVATION = std::mem::zeroed();
            let mut ret_len: u32 = 0;
            let ok = GetTokenInformation(
                token,
                TokenElevation,
                &mut elev as *mut _ as *mut _,
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut ret_len,
            );
            CloseHandle(token);
            CloseHandle(hp);
            if ok != 0 && elev.TokenIsElevated != 0 {
                return true;
            }
        }
    }
    false
}

#[cfg(not(windows))]
pub fn is_riot_process_elevated() -> bool {
    false
}

/// Launch a fresh elevated copy of the executable via UAC (`ShellExecuteW("runas")`).
/// In debug (`tauri dev`) builds, exiting the current process kills the Vite dev server on 127.0.0.1:1420,
/// so we automatically prefer a sibling standalone `release/leaguekit.exe` when present, and refuse to
/// orphan a debug exe onto a dead dev port.
#[cfg(windows)]
pub fn relaunch_as_admin() -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let current_exe = std::env::current_exe().map_err(|e| format!("无法获取当前程序路径: {e}"))?;
    let exe = if cfg!(debug_assertions) {
        let release_candidate = current_exe
            .parent()
            .and_then(|p| p.parent())
            .map(|target_dir| target_dir.join("release").join("leaguekit.exe"));
        match release_candidate {
            Some(ref p) if p.is_file() => p.clone(),
            _ => {
                return Err(
                    "当前为开发模式 (tauri dev)，直接提权重启会同时关闭 1420 前端开发服务器。请改用管理员终端运行 pnpm tauri dev，或启动 Release 独立版 leaguekit.exe。"
                        .to_string(),
                );
            }
        }
    } else {
        current_exe
    };

    let mut verb: Vec<u16> = "runas".encode_utf16().collect();
    verb.push(0);
    let mut file: Vec<u16> = exe.as_os_str().encode_wide().collect();
    file.push(0);
    let mut params: Vec<u16> = "--relaunch".encode_utf16().collect();
    params.push(0);
    let cwd_w: Option<Vec<u16>> = exe.parent().map(|p| {
        let mut v: Vec<u16> = p.as_os_str().encode_wide().collect();
        v.push(0);
        v
    });

    let ret = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            cwd_w.as_ref().map(|v| v.as_ptr()).unwrap_or(std::ptr::null()),
            SW_SHOWNORMAL,
        )
    };
    if (ret as isize) > 32 {
        Ok(())
    } else {
        Err(format!(
            "管理员提权请求被取消或失败（ShellExecuteW 返回 {}）",
            ret as isize
        ))
    }
}

#[cfg(not(windows))]
pub fn relaunch_as_admin() -> Result<(), String> {
    Err("仅 Windows 支持管理员重启".to_string())
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::sync::mpsc as std_mpsc;
    use std::time::{Duration, Instant};
    use tokio::sync::watch;
    use windows_sys::Win32::Foundation::{
        GetLastError, ERROR_GEN_FAILURE, HWND, LPARAM, LRESULT, WPARAM,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_SHIFT,
        VK_CONTROL, VK_MENU, VK_SHIFT,
    };
    use windows_sys::Win32::UI::Input::{
        GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE,
        RAWINPUTHEADER, RIDEV_INPUTSINK, RID_INPUT, RIM_TYPEKEYBOARD,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, KillTimer,
        PeekMessageW, PostThreadMessageW, RegisterClassW, SetTimer, UnregisterClassW, HWND_MESSAGE,
        MSG, PM_NOREMOVE, RI_KEY_BREAK, WM_APP, WM_HOTKEY, WM_INPUT, WM_TIMER, WNDCLASSW,
    };

    const ID_OCR: i32 = 0x5101;
    const ID_SIDE: i32 = 0x5102;
    const ID_POLL_TIMER: usize = 0x51A0;
    const WM_APP_CMD: u32 = WM_APP + 0x42;
    const DEDUP_WINDOW: Duration = Duration::from_millis(250);
    const WORKER_TIMEOUT: Duration = Duration::from_millis(2000);

    enum WorkerCmd {
        Rebind {
            ocr: String,
            side: String,
            deadline: Instant,
            reply: std_mpsc::SyncSender<HotkeyBindStatus>,
        },
        Shutdown,
    }

    #[derive(Default)]
    struct ActionDedup {
        last_ocr: Option<Instant>,
        last_side: Option<Instant>,
    }

    impl ActionDedup {
        fn allow(&mut self, action: HotkeyAction, now: Instant) -> bool {
            let slot = match action {
                HotkeyAction::TriggerOcr => &mut self.last_ocr,
                HotkeyAction::ToggleSideOverlays => &mut self.last_side,
            };
            if let Some(prev) = *slot {
                if now.duration_since(prev) < DEDUP_WINDOW {
                    return false;
                }
            }
            *slot = Some(now);
            true
        }
    }

    unsafe extern "system" fn sink_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    unsafe fn create_raw_input_sink_window() -> (HWND, Vec<u16>, bool) {
        let mut cls_name: Vec<u16> = format!("LeagueKitRawSink_{}", GetCurrentThreadId())
            .encode_utf16()
            .collect();
        cls_name.push(0);

        let hinstance = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(sink_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls_name.as_ptr(),
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            0,
            cls_name.as_ptr(),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return (std::ptr::null_mut(), cls_name, false);
        }

        let rid = RAWINPUTDEVICE {
            usUsagePage: 0x01, // HID_USAGE_PAGE_GENERIC
            usUsage: 0x06,     // HID_USAGE_GENERIC_KEYBOARD
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd,
        };
        let ok = RegisterRawInputDevices(&rid, 1, std::mem::size_of::<RAWINPUTDEVICE>() as u32) != 0;
        (hwnd, cls_name, ok)
    }

    unsafe fn current_modifier_mask() -> u32 {
        let mut mask = 0u32;
        if (GetAsyncKeyState(VK_MENU as i32) as u16 & 0x8000) != 0 {
            mask |= MOD_ALT;
        }
        if (GetAsyncKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0 {
            mask |= MOD_CONTROL;
        }
        if (GetAsyncKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0 {
            mask |= MOD_SHIFT;
        }
        mask
    }

    unsafe fn extract_raw_keydown_vk(lparam: LPARAM) -> Option<u32> {
        let mut raw: RAWINPUT = std::mem::zeroed();
        let mut size = std::mem::size_of::<RAWINPUT>() as u32;
        let ret = GetRawInputData(
            lparam as HRAWINPUT,
            RID_INPUT,
            &mut raw as *mut _ as *mut _,
            &mut size,
            std::mem::size_of::<RAWINPUTHEADER>() as u32,
        );
        if ret == u32::MAX || raw.header.dwType != RIM_TYPEKEYBOARD {
            return None;
        }
        let kb = raw.data.keyboard;
        // Key down only (RI_KEY_BREAK == 1 means key up)
        if (kb.Flags as u32 & RI_KEY_BREAK) != 0 {
            return None;
        }
        let vk = kb.VKey as u32;
        if vk == 0 || vk == 0xFF {
            return None;
        }
        Some(vk)
    }

    pub(super) fn matches_combo_with_peer(
        target: Option<(u32, u32)>,
        peer: Option<(u32, u32)>,
        vk: u32,
        active_mods: u32,
    ) -> bool {
        let Some((mods, target_vk)) = target else {
            return false;
        };
        if target_vk != vk {
            return false;
        }
        let want_mods = mods & (MOD_ALT | MOD_CONTROL | MOD_SHIFT);
        let peer_claims_shift_same_vk = peer.is_some_and(|(p_mods, p_vk)| {
            p_vk == vk && (p_mods & (MOD_ALT | MOD_CONTROL | MOD_SHIFT)) == MOD_SHIFT
        });
        if want_mods == 0 && (0x70..=0x7B).contains(&vk) && !peer_claims_shift_same_vk {
            // Bare F1..F12 hotkeys: ignore transient Shift held during combat unless the other
            // bound action explicitly uses `Shift + same F-key`.
            (active_mods & (MOD_ALT | MOD_CONTROL)) == 0
        } else {
            want_mods == active_mods
        }
    }

    #[derive(Default)]
    struct WorkerControl {
        /// Non-zero once the worker thread has created its Win32 message queue.
        thread_id: u32,
        /// True only if thread spawning failed or the worker loop has exited.
        dead: bool,
        queue: Vec<WorkerCmd>,
    }

    pub struct HotkeyManager {
        control: Arc<Mutex<WorkerControl>>,
        last_status: watch::Sender<HotkeyBindStatus>,
    }

    fn pending_status(ocr: &str, side: &str) -> HotkeyBindStatus {
        HotkeyBindStatus {
            pending: true,
            ocr_combo: ocr.to_owned(),
            side_combo: side.to_owned(),
            ..Default::default()
        }
    }

    // Claim the request atomically with the deadline check. A timeout sees
    // either the previous keys (not started) or this exact pending request.
    // Never retain the watch lock while calling Win32 or emitting events.
    fn begin_rebind(
        status: &watch::Sender<HotkeyBindStatus>,
        deadline: Instant,
        ocr: &str,
        side: &str,
    ) -> bool {
        status.send_if_modified(|snapshot| {
            if Instant::now() >= deadline {
                return false;
            }
            snapshot.replace_bindings(pending_status(ocr, side));
            true
        })
    }

    struct WorkerLoopState<'a> {
        st_clone: &'a watch::Sender<HotkeyBindStatus>,
        bound_ocr: &'a mut Option<(u32, u32)>,
        bound_side: &'a mut Option<(u32, u32)>,
        target_ocr: &'a mut Option<(u32, u32)>,
        target_side: &'a mut Option<(u32, u32)>,
        prev_ocr_down: &'a mut bool,
        prev_side_down: &'a mut bool,
        raw_input_active: bool,
        applied_rebind: &'a mut bool,
        should_exit: &'a mut bool,
    }

    unsafe fn process_worker_cmds(cmds: Vec<WorkerCmd>, state: &mut WorkerLoopState<'_>) {
        for cmd in cmds {
            match cmd {
                WorkerCmd::Rebind { ocr, side, deadline, reply } => {
                    if !begin_rebind(state.st_clone, deadline, &ocr, &side) {
                        continue;
                    }
                    *state.target_side = parse_bindable_hotkey_combo(&side);
                    *state.target_ocr = parse_bindable_hotkey_combo(&ocr);
                    if state.target_ocr.is_some() && *state.target_ocr == *state.target_side {
                        *state.target_ocr = None;
                    }
                    *state.prev_ocr_down = false;
                    *state.prev_side_down = false;
                    let st = apply_bindings(
                        &ocr,
                        &side,
                        state.bound_ocr,
                        state.bound_side,
                        state.raw_input_active,
                    );
                    state.st_clone.send_modify(|status| status.replace_bindings(st));
                    let confirmed = state.st_clone.borrow().clone();
                    let _ = reply.send(confirmed);
                    *state.applied_rebind = true;
                }
                WorkerCmd::Shutdown => {
                    *state.should_exit = true;
                    break;
                }
            }
        }
    }

    impl HotkeyManager {
        pub fn start(
            initial_ocr: String,
            initial_side: String,
            action_tx: mpsc::UnboundedSender<HotkeyAction>,
        ) -> Self {
            let control: Arc<Mutex<WorkerControl>> = Arc::new(Mutex::new(WorkerControl::default()));
            let last_status = watch::Sender::new(pending_status(&initial_ocr, &initial_side));

            let ctrl_clone = Arc::clone(&control);
            let st_clone = last_status.clone();
            let ocr_init = initial_ocr;
            let side_init = initial_side;

            let spawned = std::thread::Builder::new()
                .name("leaguekit-hotkeys".to_string())
                .spawn(move || unsafe {
                    // Create the Win32 thread message queue at normal priority first so cold-start
                    // contention cannot starve initialization; lower priority once bindings are ready.
                    let mut dummy: MSG = std::mem::zeroed();
                    PeekMessageW(&mut dummy, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
                    let self_tid = GetCurrentThreadId();

                    let (sink_hwnd, sink_cls, raw_input_active) = create_raw_input_sink_window();
                    let mut bound_ocr: Option<(u32, u32)> = None;
                    let mut bound_side: Option<(u32, u32)> = None;
                    let mut target_ocr: Option<(u32, u32)> = None;
                    let mut target_side: Option<(u32, u32)> = None;
                    let mut prev_ocr_down = false;
                    let mut prev_side_down = false;
                    let mut dedup = ActionDedup::default();

                    // Publish our thread_id atomically with draining any early commands queued
                    // before the worker finished initializing its Win32 message queue.
                    let early_cmds = match ctrl_clone.lock() {
                        Ok(mut guard) => {
                            guard.thread_id = self_tid;
                            std::mem::take(&mut guard.queue)
                        }
                        Err(_) => Vec::new(),
                    };

                    let mut applied_rebind = false;
                    let mut should_exit = false;
                    process_worker_cmds(
                        early_cmds,
                        &mut WorkerLoopState {
                            st_clone: &st_clone,
                            bound_ocr: &mut bound_ocr,
                            bound_side: &mut bound_side,
                            target_ocr: &mut target_ocr,
                            target_side: &mut target_side,
                            prev_ocr_down: &mut prev_ocr_down,
                            prev_side_down: &mut prev_side_down,
                            raw_input_active,
                            applied_rebind: &mut applied_rebind,
                            should_exit: &mut should_exit,
                        },
                    );

                    if !should_exit && !applied_rebind {
                        target_ocr = parse_bindable_hotkey_combo(&ocr_init);
                        target_side = parse_bindable_hotkey_combo(&side_init);
                        if target_ocr.is_some() && target_ocr == target_side {
                            target_ocr = None;
                        }
                        let init_status = apply_bindings(
                            &ocr_init,
                            &side_init,
                            &mut bound_ocr,
                            &mut bound_side,
                            raw_input_active,
                        );
                        st_clone.send_modify(|status| status.replace_bindings(init_status));
                    }

                    // Lower priority to BELOW_NORMAL after initial registration so LoL's render
                    // thread is never preempted by key polling during gameplay.
                    let _ = windows_sys::Win32::System::Threading::SetThreadPriority(
                        windows_sys::Win32::System::Threading::GetCurrentThread(),
                        windows_sys::Win32::System::Threading::THREAD_PRIORITY_BELOW_NORMAL,
                    );

                    // Engine 3: 70ms WM_TIMER + GetAsyncKeyState rising-edge detector (immune to DirectInput / ACE filtering)
                    let poll_timer_id = if should_exit {
                        0
                    } else {
                        SetTimer(sink_hwnd, ID_POLL_TIMER, 70, None)
                    };

                    let mut msg: MSG = std::mem::zeroed();
                    while !should_exit && GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                        if msg.message == WM_HOTKEY {
                            let now = Instant::now();
                            let act = match msg.wParam as i32 {
                                ID_OCR => Some(HotkeyAction::TriggerOcr),
                                ID_SIDE => Some(HotkeyAction::ToggleSideOverlays),
                                _ => None,
                            };
                            if let Some(a) = act {
                                if dedup.allow(a, now) {
                                    tracing::info!("Hotkey fired via WM_HOTKEY: {:?}", a);
                                    let _ = action_tx.send(a);
                                }
                            }
                        } else if msg.message == WM_INPUT {
                            if let Some(vk) = extract_raw_keydown_vk(msg.lParam) {
                                // Fast-path reject: skip 3x GetAsyncKeyState modifier syscalls on every Q/W/E/R/D/F keypress!
                                let vk_matches_any = target_ocr.is_some_and(|(_, tvk)| tvk == vk)
                                    || target_side.is_some_and(|(_, tvk)| tvk == vk);
                                if vk_matches_any {
                                    let mods = current_modifier_mask();
                                    let now = Instant::now();
                                    let act = if matches_combo_with_peer(
                                        target_ocr,
                                        target_side,
                                        vk,
                                        mods,
                                    ) {
                                        Some(HotkeyAction::TriggerOcr)
                                    } else if matches_combo_with_peer(
                                        target_side,
                                        target_ocr,
                                        vk,
                                        mods,
                                    ) {
                                        Some(HotkeyAction::ToggleSideOverlays)
                                    } else {
                                        None
                                    };
                                    if let Some(a) = act {
                                        if dedup.allow(a, now) {
                                            tracing::info!("Hotkey fired via WM_INPUT: {:?}", a);
                                            let _ = action_tx.send(a);
                                        }
                                    }
                                }
                            }
                            DispatchMessageW(&msg);
                        } else if msg.message == WM_TIMER {
                            if target_ocr.is_none() && target_side.is_none() {
                                prev_ocr_down = false;
                                prev_side_down = false;
                                continue;
                            }
                            // Check target VKs first; only query modifier keys if a target key is actually held!
                            let ocr_vk_down = target_ocr
                                .is_some_and(|(_, tvk)| (GetAsyncKeyState(tvk as i32) as u16 & 0x8000) != 0);
                            let side_vk_down = target_side
                                .is_some_and(|(_, tvk)| (GetAsyncKeyState(tvk as i32) as u16 & 0x8000) != 0);
                            let (ocr_down, side_down) = if ocr_vk_down || side_vk_down {
                                let mods = current_modifier_mask();
                                (
                                    ocr_vk_down
                                        && target_ocr.is_some_and(|(_, tvk)| {
                                            matches_combo_with_peer(
                                                target_ocr,
                                                target_side,
                                                tvk,
                                                mods,
                                            )
                                        }),
                                    side_vk_down
                                        && target_side.is_some_and(|(_, tvk)| {
                                            matches_combo_with_peer(
                                                target_side,
                                                target_ocr,
                                                tvk,
                                                mods,
                                            )
                                        }),
                                )
                            } else {
                                (false, false)
                            };
                            let now = Instant::now();
                            if ocr_down && !prev_ocr_down && dedup.allow(HotkeyAction::TriggerOcr, now) {
                                tracing::info!("Hotkey fired via WM_TIMER GetAsyncKeyState: TriggerOcr");
                                let _ = action_tx.send(HotkeyAction::TriggerOcr);
                            }
                            if side_down
                                && !prev_side_down
                                && dedup.allow(HotkeyAction::ToggleSideOverlays, now)
                            {
                                tracing::info!("Hotkey fired via WM_TIMER GetAsyncKeyState: ToggleSideOverlays");
                                let _ = action_tx.send(HotkeyAction::ToggleSideOverlays);
                            }
                            prev_ocr_down = ocr_down;
                            prev_side_down = side_down;
                        } else if msg.message == WM_APP_CMD {
                            let pending: Vec<WorkerCmd> = {
                                match ctrl_clone.lock() {
                                    Ok(mut guard) => std::mem::take(&mut guard.queue),
                                    Err(_) => Vec::new(),
                                }
                            };
                            process_worker_cmds(
                                pending,
                                &mut WorkerLoopState {
                                    st_clone: &st_clone,
                                    bound_ocr: &mut bound_ocr,
                                    bound_side: &mut bound_side,
                                    target_ocr: &mut target_ocr,
                                    target_side: &mut target_side,
                                    prev_ocr_down: &mut prev_ocr_down,
                                    prev_side_down: &mut prev_side_down,
                                    raw_input_active,
                                    applied_rebind: &mut applied_rebind,
                                    should_exit: &mut should_exit,
                                },
                            );
                            if should_exit {
                                break;
                            }
                        } else {
                            DispatchMessageW(&msg);
                        }
                    }

                    if let Ok(mut guard) = ctrl_clone.lock() {
                        guard.dead = true;
                        guard.thread_id = 0;
                    }
                    if poll_timer_id != 0 {
                        KillTimer(sink_hwnd, poll_timer_id);
                    }
                    if bound_ocr.is_some() {
                        UnregisterHotKey(std::ptr::null_mut(), ID_OCR);
                    }
                    if bound_side.is_some() {
                        UnregisterHotKey(std::ptr::null_mut(), ID_SIDE);
                    }
                    if !sink_hwnd.is_null() {
                        DestroyWindow(sink_hwnd);
                        UnregisterClassW(sink_cls.as_ptr(), GetModuleHandleW(std::ptr::null()));
                    }
                });

            if let Err(err) = spawned {
                tracing::error!("Failed to spawn hotkey worker thread: {err}");
                if let Ok(mut guard) = control.lock() {
                    guard.dead = true;
                }
                last_status.send_modify(|status| {
                    status.pending = false;
                    if !status.side_combo.is_empty() {
                        status.side_error = ERROR_GEN_FAILURE;
                    }
                    if !status.ocr_combo.is_empty() {
                        status.ocr_error = ERROR_GEN_FAILURE;
                    }
                });
            }
            Self {
                control,
                last_status,
            }
        }

        fn push_cmd(&self, cmd: WorkerCmd) -> bool {
            let tid = match self.control.lock() {
                Ok(mut guard) => {
                    if guard.dead {
                        return false;
                    }
                    guard.queue.push(cmd);
                    guard.thread_id
                }
                Err(_) => return false,
            };
            if tid != 0 {
                unsafe {
                    PostThreadMessageW(tid, WM_APP_CMD, 0, 0);
                }
            }
            true
        }

        pub fn rebind(&self, ocr_combo: &str, side_combo: &str) -> HotkeyBindStatus {
            let current = self.status();
            if current.ocr_combo == ocr_combo
                && current.side_combo == side_combo
                && (current.pending
                    || ((ocr_combo.is_empty() || current.ocr_bound)
                        && (side_combo.is_empty() || current.side_bound)))
            {
                return current;
            }
            let (tx, rx) = std_mpsc::sync_channel(1);
            if !self.push_cmd(WorkerCmd::Rebind {
                ocr: ocr_combo.to_string(),
                side: side_combo.to_string(),
                deadline: Instant::now() + WORKER_TIMEOUT,
                reply: tx,
            }) {
                return current;
            }
            self.wait_for_rebind(rx, WORKER_TIMEOUT)
        }

        fn wait_for_rebind(
            &self,
            rx: std_mpsc::Receiver<HotkeyBindStatus>,
            timeout: Duration,
        ) -> HotkeyBindStatus {
            rx.recv_timeout(timeout).unwrap_or_else(|_| self.status())
        }

        pub fn status(&self) -> HotkeyBindStatus {
            self.last_status.borrow().clone()
        }

        pub fn subscribe(&self) -> watch::Receiver<HotkeyBindStatus> {
            self.last_status.subscribe()
        }

        pub fn refresh_permissions(&self) -> HotkeyBindStatus {
            // Merge into the latest binding after the scan, outside the slow path.
            let self_elevated = is_current_process_elevated();
            let riot_elevated = is_riot_process_elevated();
            self.last_status.send_if_modified(|status| {
                if (status.self_elevated, status.riot_elevated) == (self_elevated, riot_elevated) {
                    return false;
                }
                status.self_elevated = self_elevated;
                status.riot_elevated = riot_elevated;
                status.revision += 1;
                true
            });
            self.status()
        }

        pub fn shutdown(&self) {
            self.push_cmd(WorkerCmd::Shutdown);
        }
    }

    unsafe fn apply_bindings(
        ocr_combo: &str,
        side_combo: &str,
        bound_ocr: &mut Option<(u32, u32)>,
        bound_side: &mut Option<(u32, u32)>,
        raw_input_active: bool,
    ) -> HotkeyBindStatus {
        if bound_ocr.is_some() {
            UnregisterHotKey(std::ptr::null_mut(), ID_OCR);
            *bound_ocr = None;
        }
        if bound_side.is_some() {
            UnregisterHotKey(std::ptr::null_mut(), ID_SIDE);
            *bound_side = None;
        }

        // Bind side toggle first (primary hotkey); allow empty string as intentionally unbound (error = 0)
        let side_trimmed = side_combo.trim();
        let (side_bound, side_error) = if side_trimmed.is_empty() {
            (false, 0)
        } else if let Some((mods, vk)) = parse_bindable_hotkey_combo(side_trimmed) {
            if RegisterHotKey(std::ptr::null_mut(), ID_SIDE, mods, vk) != 0 {
                *bound_side = Some((mods, vk));
                (true, 0)
            } else {
                (false, GetLastError())
            }
        } else {
            (false, 87)
        };

        // Bind optional OCR fallback hotkey (1B: empty by default -> intentionally unbound, error = 0)
        let ocr_trimmed = ocr_combo.trim();
        let (ocr_bound, ocr_error) = if ocr_trimmed.is_empty() {
            (false, 0)
        } else if let Some((mods, vk)) = parse_bindable_hotkey_combo(ocr_trimmed) {
            if *bound_side == Some((mods, vk)) {
                (false, 1409)
            } else if RegisterHotKey(std::ptr::null_mut(), ID_OCR, mods, vk) != 0 {
                *bound_ocr = Some((mods, vk));
                (true, 0)
            } else {
                (false, GetLastError())
            }
        } else {
            (false, 87)
        };

        HotkeyBindStatus {
            ocr_combo: ocr_trimmed.to_string(),
            ocr_bound,
            ocr_error,
            side_combo: side_trimmed.to_string(),
            side_bound,
            side_error,
            raw_input_active,
            ..Default::default()
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn timeout_reads_pending_without_waiting_for_win32_and_late_result_is_published() {
            let manager = HotkeyManager {
                control: Arc::new(Mutex::new(WorkerControl {
                    thread_id: unsafe { GetCurrentThreadId() },
                    dead: false,
                    queue: Vec::new(),
                })),
                last_status: watch::Sender::new(HotkeyBindStatus::default()),
            };
            let deadline = Instant::now() + Duration::from_secs(1);
            let mut updates = manager.subscribe();
            assert!(begin_rebind(&manager.last_status, deadline, "", "F9"));
            let (_tx, rx) = std_mpsc::sync_channel(1);
            let waiting = manager.wait_for_rebind(rx, Duration::ZERO);
            assert_eq!(waiting.side_combo, "F9");
            assert!(waiting.pending && !waiting.side_bound);
            assert_eq!(*updates.borrow_and_update(), waiting);
            assert_eq!(manager.rebind("", "F9"), waiting);
            assert!(manager.control.lock().unwrap().queue.is_empty());
            manager.last_status.send_modify(|current| {
                current.replace_bindings(HotkeyBindStatus {
                    side_combo: "F9".into(),
                    side_bound: true,
                    ..Default::default()
                });
            });
            assert!(updates.has_changed().unwrap());
            let finished = updates.borrow_and_update().clone();
            assert!(finished.revision > waiting.revision);
            assert!(finished.side_bound && !finished.pending);
            assert_eq!(finished.side_combo, "F9");
        }

        #[test]
        fn an_expired_request_does_not_override_an_earlier_pending_registration() {
            let state = watch::Sender::new(pending_status("", "F9"));
            assert!(!begin_rebind(&state, Instant::now(), "", "F10"));
            assert_eq!(*state.borrow(), pending_status("", "F9"));
        }

        #[test]
        fn commands_queued_before_worker_ready_are_preserved_until_tid_published() {
            let manager = HotkeyManager {
                control: Arc::new(Mutex::new(WorkerControl::default())),
                last_status: watch::Sender::new(pending_status("", "F6")),
            };
            let (tx, _rx) = std_mpsc::sync_channel(1);
            assert!(manager.push_cmd(WorkerCmd::Rebind {
                ocr: String::new(),
                side: "F10".into(),
                deadline: Instant::now() + WORKER_TIMEOUT,
                reply: tx,
            }));
            let guard = manager.control.lock().unwrap();
            assert_eq!(guard.thread_id, 0);
            assert_eq!(guard.queue.len(), 1);
            assert!(!guard.dead);
        }

        #[test]
        fn real_worker_starts_nonblocking_and_handles_immediate_rebind_without_error_31() {
            let (action_tx, _action_rx) = mpsc::unbounded_channel();
            let manager = HotkeyManager::start(String::new(), "Ctrl+Alt+F12".into(), action_tx);
            // Immediate rebind right after start (potentially before worker publishes thread_id)
            let rebound = manager.rebind("", "Ctrl+Alt+F11");
            assert_ne!(rebound.side_error, ERROR_GEN_FAILURE);
            assert_eq!(rebound.side_combo, "Ctrl+Alt+F11");
            assert!(!rebound.pending);

            let cleared = manager.rebind("", "");
            assert_eq!(cleared.side_combo, "");
            assert_eq!(cleared.side_error, 0);
            assert!(!cleared.pending);

            manager.shutdown();
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;

    pub struct HotkeyManager {
        status: Mutex<HotkeyBindStatus>,
    }

    impl HotkeyManager {
        pub fn start(
            initial_ocr: String,
            initial_side: String,
            _action_tx: mpsc::UnboundedSender<HotkeyAction>,
        ) -> Self {
            Self {
                status: Mutex::new(HotkeyBindStatus {
                    revision: 1,
                    pending: false,
                    ocr_combo: initial_ocr,
                    ocr_bound: false,
                    ocr_error: 0,
                    side_combo: initial_side,
                    side_bound: false,
                    side_error: 0,
                    raw_input_active: false,
                    self_elevated: false,
                    riot_elevated: false,
                }),
            }
        }

        pub fn rebind(&self, ocr_combo: &str, side_combo: &str) -> HotkeyBindStatus {
            let Ok(mut status) = self.status.lock() else {
                return HotkeyBindStatus::default();
            };
            status.replace_bindings(HotkeyBindStatus {
                ocr_combo: ocr_combo.to_string(),
                side_combo: side_combo.to_string(),
                ..Default::default()
            });
            status.clone()
        }

        pub fn status(&self) -> HotkeyBindStatus {
            self.status.lock().map(|g| g.clone()).unwrap_or_default()
        }
        pub fn refresh_permissions(&self) -> HotkeyBindStatus {
            self.status()
        }
        pub fn shutdown(&self) {}
    }
}

pub use platform::HotkeyManager;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_bindings_retains_diagnostics_and_advances_the_ipc_revision() {
        let mut status = HotkeyBindStatus {
            self_elevated: true,
            riot_elevated: true,
            ..Default::default()
        };
        let before = serde_json::to_value(&status).unwrap();
        status.replace_bindings(HotkeyBindStatus {
            side_combo: "F9".into(),
            side_bound: true,
            ..Default::default()
        });
        let after = serde_json::to_value(&status).unwrap();
        assert_eq!(after["sideCombo"], "F9");
        assert_eq!(after["sideBound"], true);
        assert_eq!(after["selfElevated"], true);
        assert_eq!(after["riotElevated"], true);
        assert!(after["revision"].as_u64() > before["revision"].as_u64());
    }

    #[test]
    fn parses_standard_and_modifier_hotkeys() {
        assert_eq!(parse_hotkey_combo("F8"), Some((0x4000, 0x77)));
        assert_eq!(parse_hotkey_combo("f6"), Some((0x4000, 0x75)));
        assert_eq!(parse_hotkey_combo("Alt+`"), Some((0x4001, 0xC0)));
        assert_eq!(parse_hotkey_combo("Alt+S"), Some((0x4001, b'S' as u32)));
        assert_eq!(parse_hotkey_combo("Ctrl+Shift+F9"), Some((0x4006, 0x78)));
        assert_eq!(parse_hotkey_combo("Esc"), Some((0x4000, 0x1B)));
        assert_eq!(parse_hotkey_combo("Numpad5"), Some((0x4000, 0x65)));
        assert_eq!(parse_hotkey_combo("Ctrl+["), Some((0x4002, 0xDB)));
        assert_eq!(parse_hotkey_combo("Alt+PageDown"), Some((0x4001, 0x22)));
        assert_eq!(parse_hotkey_combo(""), None);
        assert_eq!(parse_hotkey_combo("InvalidKey"), None);
        // Bindable parser rejects bare Esc and empty string, but allows modifier+Esc if ever desired
        assert_eq!(parse_bindable_hotkey_combo("Esc"), None);
        assert_eq!(parse_bindable_hotkey_combo("Alt+F4"), None);
        assert!(parse_bindable_hotkey_combo("Ctrl+Alt+F4").is_some());
        assert_eq!(parse_bindable_hotkey_combo(""), None);
        assert_eq!(parse_bindable_hotkey_combo("F6"), Some((0x4000, 0x75)));
        assert_eq!(parse_bindable_hotkey_combo("Alt+["), Some((0x4001, 0xDB)));
    }

    #[cfg(windows)]
    #[test]
    fn bare_f_key_and_shift_same_f_key_do_not_collide() {
        let f6 = parse_bindable_hotkey_combo("F6");
        let shift_f6 = parse_bindable_hotkey_combo("Shift+F6");
        let f9 = parse_bindable_hotkey_combo("F9");
        let vk_f6 = 0x75u32;
        const SHIFT: u32 = 0x0004;

        // When paired with a different VK (F9), bare F6 still tolerates combat Shift
        assert!(platform::matches_combo_with_peer(f6, f9, vk_f6, SHIFT));
        assert!(platform::matches_combo_with_peer(f6, f9, vk_f6, 0));

        // When paired with Shift+F6, Shift+F6 triggers ONLY shift_f6 and never shadows/dual-fires bare F6
        assert!(!platform::matches_combo_with_peer(f6, shift_f6, vk_f6, SHIFT));
        assert!(platform::matches_combo_with_peer(shift_f6, f6, vk_f6, SHIFT));
        assert!(platform::matches_combo_with_peer(f6, shift_f6, vk_f6, 0));
        assert!(!platform::matches_combo_with_peer(shift_f6, f6, vk_f6, 0));
    }
}
