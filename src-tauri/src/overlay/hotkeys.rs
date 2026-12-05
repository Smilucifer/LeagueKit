//! Real Win32 global hotkey registration & conflict-safe probe running on a dedicated message-pump thread.
//!
//! - Registers user-configured OCR hotkey (default F8) and side-overlay toggle hotkey (default F6).
//! - Dynamically registers Esc ONLY while overlay-augments is visible so normal in-game Esc menu is never hijacked.
//! - Conflict probing runs on the same thread and reports owned_by_self = true for our own bound hotkeys.

use crate::overlay::HotkeyProbeItem;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    TriggerOcr,
    ToggleSideOverlays,
    DismissAugments,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyBindStatus {
    pub ocr_combo: String,
    pub ocr_bound: bool,
    pub ocr_error: u32,
    pub side_combo: String,
    pub side_bound: bool,
    pub side_error: u32,
}

impl Default for HotkeyBindStatus {
    fn default() -> Self {
        Self {
            ocr_combo: "F8".to_string(),
            ocr_bound: false,
            ocr_error: 0,
            side_combo: "F6".to_string(),
            side_bound: false,
            side_error: 0,
        }
    }
}

/// Parse a hotkey combo string (e.g. "F8", "Alt+`", "F7", "F6", "Alt+S", "Ctrl+Shift+F9")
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
        "SPACE" => 0x20,
        "ESC" | "ESCAPE" => 0x1B,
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

#[cfg(windows)]
mod platform {
    use super::*;
    use std::sync::mpsc as std_mpsc;
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_NOREPEAT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetMessageW, PeekMessageW, PostThreadMessageW, MSG, PM_NOREMOVE, WM_APP, WM_HOTKEY,
    };

    const ID_OCR: i32 = 0x5101;
    const ID_SIDE: i32 = 0x5102;
    const ID_ESC: i32 = 0x5103;
    const WM_APP_CMD: u32 = WM_APP + 0x42;

    enum WorkerCmd {
        Rebind {
            ocr: String,
            side: String,
            reply: std_mpsc::SyncSender<HotkeyBindStatus>,
        },
        SetEscArmed(bool),
        Probe {
            reply: std_mpsc::SyncSender<Vec<HotkeyProbeItem>>,
        },
        Shutdown,
    }

    pub struct HotkeyManager {
        thread_id: u32,
        cmd_queue: Arc<Mutex<Vec<WorkerCmd>>>,
        last_status: Arc<Mutex<HotkeyBindStatus>>,
    }

    impl HotkeyManager {
        pub fn start(
            initial_ocr: String,
            initial_side: String,
            action_tx: mpsc::UnboundedSender<HotkeyAction>,
        ) -> Self {
            let cmd_queue: Arc<Mutex<Vec<WorkerCmd>>> = Arc::new(Mutex::new(Vec::new()));
            let last_status = Arc::new(Mutex::new(HotkeyBindStatus::default()));
            let (tid_tx, tid_rx) = std_mpsc::sync_channel::<u32>(1);

            let q_clone = Arc::clone(&cmd_queue);
            let st_clone = Arc::clone(&last_status);
            let ocr_init = initial_ocr.clone();
            let side_init = initial_side.clone();

            let _ = std::thread::Builder::new()
                .name("leaguekit-hotkeys".to_string())
                .spawn(move || unsafe {
                    let mut dummy: MSG = std::mem::zeroed();
                    PeekMessageW(&mut dummy, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
                    let tid = GetCurrentThreadId();

                    let mut bound_ocr: Option<(u32, u32)> = None;
                    let mut bound_side: Option<(u32, u32)> = None;
                    let mut esc_armed = false;

                    let init_status = apply_bindings(
                        &ocr_init,
                        &side_init,
                        &mut bound_ocr,
                        &mut bound_side,
                    );
                    if let Ok(mut guard) = st_clone.lock() {
                        *guard = init_status;
                    }

                    let _ = tid_tx.send(tid);

                    let mut msg: MSG = std::mem::zeroed();
                    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                        if msg.message == WM_HOTKEY {
                            match msg.wParam as i32 {
                                ID_OCR => {
                                    let _ = action_tx.send(HotkeyAction::TriggerOcr);
                                }
                                ID_SIDE => {
                                    let _ = action_tx.send(HotkeyAction::ToggleSideOverlays);
                                }
                                ID_ESC => {
                                    let _ = action_tx.send(HotkeyAction::DismissAugments);
                                }
                                _ => {}
                            }
                        } else if msg.message == WM_APP_CMD {
                            let pending: Vec<WorkerCmd> = {
                                match q_clone.lock() {
                                    Ok(mut guard) => std::mem::take(&mut *guard),
                                    Err(_) => Vec::new(),
                                }
                            };
                            let mut should_exit = false;
                            for cmd in pending {
                                match cmd {
                                    WorkerCmd::Rebind { ocr, side, reply } => {
                                        let st = apply_bindings(
                                            &ocr,
                                            &side,
                                            &mut bound_ocr,
                                            &mut bound_side,
                                        );
                                        if let Ok(mut guard) = st_clone.lock() {
                                            *guard = st.clone();
                                        }
                                        let _ = reply.send(st);
                                    }
                                    WorkerCmd::SetEscArmed(want) => {
                                        if want && !esc_armed {
                                            if RegisterHotKey(
                                                std::ptr::null_mut(),
                                                ID_ESC,
                                                MOD_NOREPEAT,
                                                0x1B,
                                            ) != 0
                                            {
                                                esc_armed = true;
                                            }
                                        } else if !want && esc_armed {
                                            UnregisterHotKey(std::ptr::null_mut(), ID_ESC);
                                            esc_armed = false;
                                        }
                                    }
                                    WorkerCmd::Probe { reply } => {
                                        let items = run_probe(bound_ocr, bound_side);
                                        let _ = reply.send(items);
                                    }
                                    WorkerCmd::Shutdown => {
                                        should_exit = true;
                                    }
                                }
                            }
                            if should_exit {
                                break;
                            }
                        }
                    }

                    if bound_ocr.is_some() {
                        UnregisterHotKey(std::ptr::null_mut(), ID_OCR);
                    }
                    if bound_side.is_some() {
                        UnregisterHotKey(std::ptr::null_mut(), ID_SIDE);
                    }
                    if esc_armed {
                        UnregisterHotKey(std::ptr::null_mut(), ID_ESC);
                    }
                });

            let thread_id = tid_rx.recv().unwrap_or(0);
            Self {
                thread_id,
                cmd_queue,
                last_status,
            }
        }

        fn push_cmd(&self, cmd: WorkerCmd) {
            if self.thread_id == 0 {
                return;
            }
            if let Ok(mut guard) = self.cmd_queue.lock() {
                guard.push(cmd);
            }
            unsafe {
                PostThreadMessageW(self.thread_id, WM_APP_CMD, 0, 0);
            }
        }

        pub fn rebind(&self, ocr_combo: &str, side_combo: &str) -> HotkeyBindStatus {
            if self.thread_id == 0 {
                return self.status();
            }
            let (tx, rx) = std_mpsc::sync_channel(1);
            self.push_cmd(WorkerCmd::Rebind {
                ocr: ocr_combo.to_string(),
                side: side_combo.to_string(),
                reply: tx,
            });
            rx.recv_timeout(std::time::Duration::from_millis(800))
                .unwrap_or_else(|_| self.status())
        }

        pub fn set_escape_armed(&self, armed: bool) {
            self.push_cmd(WorkerCmd::SetEscArmed(armed));
        }

        pub fn probe_conflicts(&self) -> Vec<HotkeyProbeItem> {
            if self.thread_id == 0 {
                return crate::overlay::probe_hotkey_conflicts();
            }
            let (tx, rx) = std_mpsc::sync_channel(1);
            self.push_cmd(WorkerCmd::Probe { reply: tx });
            rx.recv_timeout(std::time::Duration::from_millis(800))
                .unwrap_or_else(|_| crate::overlay::probe_hotkey_conflicts())
        }

        pub fn status(&self) -> HotkeyBindStatus {
            self.last_status
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default()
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
    ) -> HotkeyBindStatus {
        if bound_ocr.is_some() {
            UnregisterHotKey(std::ptr::null_mut(), ID_OCR);
            *bound_ocr = None;
        }
        if bound_side.is_some() {
            UnregisterHotKey(std::ptr::null_mut(), ID_SIDE);
            *bound_side = None;
        }

        let (ocr_bound, ocr_error) = if let Some((mods, vk)) = parse_hotkey_combo(ocr_combo) {
            if RegisterHotKey(std::ptr::null_mut(), ID_OCR, mods, vk) != 0 {
                *bound_ocr = Some((mods, vk));
                (true, 0)
            } else {
                (false, GetLastError())
            }
        } else {
            (false, 87)
        };

        let (side_bound, side_error) = if let Some((mods, vk)) = parse_hotkey_combo(side_combo) {
            if RegisterHotKey(std::ptr::null_mut(), ID_SIDE, mods, vk) != 0 {
                *bound_side = Some((mods, vk));
                (true, 0)
            } else {
                (false, GetLastError())
            }
        } else {
            (false, 87)
        };

        HotkeyBindStatus {
            ocr_combo: ocr_combo.to_string(),
            ocr_bound,
            ocr_error,
            side_combo: side_combo.to_string(),
            side_bound,
            side_error,
        }
    }

    unsafe fn run_probe(
        bound_ocr: Option<(u32, u32)>,
        bound_side: Option<(u32, u32)>,
    ) -> Vec<HotkeyProbeItem> {
        struct Spec {
            id: &'static str,
            label: &'static str,
            combo: &'static str,
            mods: u32,
            vk: u32,
            role: Option<&'static str>,
            hint: Option<&'static str>,
        }

        let specs = [
            Spec { id: "f8", label: "推荐 OCR 键", combo: "F8", mods: MOD_NOREPEAT, vk: 0x77, role: Some("OCR 主热键"), hint: None },
            Spec { id: "alt-backtick", label: "左手速按备选", combo: "Alt+`", mods: MOD_ALT | MOD_NOREPEAT, vk: 0xC0, role: Some("OCR 备选"), hint: None },
            Spec { id: "f7", label: "HexBox 同位备选", combo: "F7", mods: MOD_NOREPEAT, vk: 0x76, role: Some("OCR 备选"), hint: Some("若与 HexBox 双开冲突") },
            Spec { id: "f6", label: "十人/流派显隐", combo: "F6", mods: MOD_NOREPEAT, vk: 0x75, role: Some("侧栏显隐"), hint: None },
            Spec { id: "f9", label: "侧栏备选热键", combo: "F9", mods: MOD_NOREPEAT, vk: 0x78, role: Some("侧栏备选"), hint: None },
            Spec { id: "alt-a", label: "常见冲突对照", combo: "Alt+A", mods: MOD_ALT | MOD_NOREPEAT, vk: 0x41, role: None, hint: Some("微信默认截图") },
            Spec { id: "alt-q", label: "常见冲突对照", combo: "Alt+Q", mods: MOD_ALT | MOD_NOREPEAT, vk: 0x51, role: None, hint: Some("QQ/LoL自施法") },
            Spec { id: "f12", label: "常见冲突对照", combo: "F12", mods: MOD_NOREPEAT, vk: 0x7B, role: None, hint: Some("Steam/LoL截图") },
            Spec { id: "alt-space", label: "常见冲突对照", combo: "Alt+Space", mods: MOD_ALT | MOD_NOREPEAT, vk: 0x20, role: None, hint: Some("PowerToys") },
        ];

        let mut out = Vec::with_capacity(specs.len());
        for (idx, s) in specs.iter().enumerate() {
            let pair = (s.mods, s.vk);
            if bound_ocr == Some(pair) || bound_side == Some(pair) {
                out.push(HotkeyProbeItem {
                    id: s.id.to_string(),
                    label: s.label.to_string(),
                    key_combo: s.combo.to_string(),
                    free: true,
                    owned_by_self: true,
                    win32_error: 0,
                    recommended_role: s.role.map(|r| r.to_string()),
                    conflict_hint: s.hint.map(|h| h.to_string()),
                });
                continue;
            }

            let probe_id = 0x5A00 + idx as i32;
            let ok = RegisterHotKey(std::ptr::null_mut(), probe_id, s.mods, s.vk);
            let err = if ok != 0 {
                UnregisterHotKey(std::ptr::null_mut(), probe_id);
                0
            } else {
                GetLastError()
            };
            out.push(HotkeyProbeItem {
                id: s.id.to_string(),
                label: s.label.to_string(),
                key_combo: s.combo.to_string(),
                free: ok != 0,
                owned_by_self: false,
                win32_error: err,
                recommended_role: s.role.map(|r| r.to_string()),
                conflict_hint: s.hint.map(|h| h.to_string()),
            });
        }
        out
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
                    ocr_combo: initial_ocr,
                    ocr_bound: false,
                    ocr_error: 0,
                    side_combo: initial_side,
                    side_bound: false,
                    side_error: 0,
                }),
            }
        }

        pub fn rebind(&self, ocr_combo: &str, side_combo: &str) -> HotkeyBindStatus {
            let st = HotkeyBindStatus {
                ocr_combo: ocr_combo.to_string(),
                ocr_bound: false,
                ocr_error: 0,
                side_combo: side_combo.to_string(),
                side_bound: false,
                side_error: 0,
            };
            if let Ok(mut g) = self.status.lock() {
                *g = st.clone();
            }
            st
        }

        pub fn set_escape_armed(&self, _armed: bool) {}
        pub fn probe_conflicts(&self) -> Vec<HotkeyProbeItem> {
            Vec::new()
        }
        pub fn status(&self) -> HotkeyBindStatus {
            self.status.lock().map(|g| g.clone()).unwrap_or_default()
        }
        pub fn shutdown(&self) {}
    }
}

pub use platform::HotkeyManager;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_and_modifier_hotkeys() {
        assert_eq!(parse_hotkey_combo("F8"), Some((0x4000, 0x77)));
        assert_eq!(parse_hotkey_combo("f6"), Some((0x4000, 0x75)));
        assert_eq!(parse_hotkey_combo("Alt+`"), Some((0x4001, 0xC0)));
        assert_eq!(parse_hotkey_combo("Alt+S"), Some((0x4001, b'S' as u32)));
        assert_eq!(parse_hotkey_combo("Ctrl+Shift+F9"), Some((0x4006, 0x78)));
        assert_eq!(parse_hotkey_combo("Esc"), Some((0x4000, 0x1B)));
        assert_eq!(parse_hotkey_combo(""), None);
        assert_eq!(parse_hotkey_combo("InvalidKey"), None);
    }
}
