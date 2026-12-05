pub mod hotkeys;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize};

pub const OVERLAY_LABELS: [&str; 5] = [
    "overlay-draft",
    "overlay-augments",
    "overlay-build",
    "overlay-players",
    "overlay-death",
];

pub const OFF_SCREEN_COORD: i32 = -32000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayLayoutConfig {
    pub opacity: f64,
    pub ocr_hotkey: String,
    pub toggle_side_hotkey: String,
    pub augments: OverlayBox,
    pub death: OverlayBox,
    pub build: OverlayBox,
    pub players: OverlayBox,
    pub draft: OverlayBox,
}

impl Default for OverlayLayoutConfig {
    fn default() -> Self {
        Self {
            opacity: 0.86,
            ocr_hotkey: "F8".to_string(),
            toggle_side_hotkey: "F6".to_string(),
            augments: OverlayBox {
                // Horizontally centered 1094x104 on 1920x1080 (0.215 + 0.57/2 = 0.500),
                // positioned ~10px directly above the 3 centered native augment cards.
                x: 0.215,
                y: 0.165,
                w: 0.57,
                h: 0.096,
                enabled: true,
            },
            death: OverlayBox {
                x: 0.369,
                y: 0.032,
                w: 0.262,
                h: 0.048,
                enabled: true,
            },
            build: OverlayBox {
                x: 0.768,
                y: 0.18,
                w: 0.216,
                h: 0.42,
                enabled: true,
            },
            players: OverlayBox {
                x: 0.768,
                y: 0.62,
                w: 0.216,
                h: 0.253,
                enabled: true,
            },
            draft: OverlayBox {
                x: 0.04,
                y: 0.10,
                w: 0.92,
                h: 0.80,
                enabled: true,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyProbeItem {
    pub id: String,
    pub label: String,
    pub key_combo: String,
    pub free: bool,
    pub owned_by_self: bool,
    pub win32_error: u32,
    pub recommended_role: Option<String>,
    pub conflict_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowModeCheck {
    pub found: bool,
    pub config_path: Option<String>,
    pub window_mode: Option<i32>,
    pub mode_label: String,
    pub overlay_compatible: bool,
    pub advisory: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl ScreenRect {
    /// Compute centered 16:9 safe box inside an arbitrary aspect-ratio viewport (handles 21:9 ultrawide cleanly).
    pub fn centered_16_9_safe_box(self) -> ScreenRect {
        let target_w = ((self.height as f64) * 16.0 / 9.0).round() as i32;
        if target_w > 0 && target_w < self.width {
            let offset_x = (self.width - target_w) / 2;
            ScreenRect {
                x: self.x + offset_x,
                y: self.y,
                width: target_w,
                height: self.height,
            }
        } else {
            self
        }
    }
}

pub fn config_file_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("LeagueKit").join("overlay_layout.json"))
}

pub fn load_layout_config() -> OverlayLayoutConfig {
    let Some(path) = config_file_path() else {
        return OverlayLayoutConfig::default();
    };
    let mut cfg = std::fs::read_to_string(&path)
        .ok()
        .and_then(|txt| serde_json::from_str::<OverlayLayoutConfig>(&txt).ok())
        .unwrap_or_default();

    // Auto-migrate legacy off-center default augments box (x=0.15) to centered 16:9 alignment (x=0.215)
    if (cfg.augments.x - 0.15).abs() < 0.002 && (cfg.augments.w - 0.57).abs() < 0.002 {
        let def = OverlayLayoutConfig::default();
        cfg.augments.x = def.augments.x;
        cfg.augments.y = def.augments.y;
        cfg.augments.h = def.augments.h;
        let _ = save_layout_config(&cfg);
    }
    cfg
}

pub fn save_layout_config(cfg: &OverlayLayoutConfig) -> Result<(), String> {
    let path = config_file_path().ok_or_else(|| "无法解析本地配置目录".to_string())?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let body = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    std::fs::write(path, body).map_err(|e| e.to_string())
}

/// Apply Win32 click-through, topmost, toolwindow, no-activate extended styles to all 5 overlay windows.
pub fn configure_all_overlays(app: &AppHandle) {
    for label in OVERLAY_LABELS {
        if let Some(win) = app.get_webview_window(label) {
            let _ = win.set_ignore_cursor_events(true);
            apply_win32_overlay_styles(&win);
            let _ = win.set_position(PhysicalPosition::new(OFF_SCREEN_COORD, OFF_SCREEN_COORD));
            let _ = win.hide();
        }
    }
}

/// Hide one overlay immediately by moving it off-screen to (-32000, -32000) without destroying its HWND.
pub fn hide_overlay(app: &AppHandle, label: &str) {
    if let Some(win) = app.get_webview_window(label) {
        let _ = win.set_position(PhysicalPosition::new(OFF_SCREEN_COORD, OFF_SCREEN_COORD));
        let _ = win.hide();
    }
}

/// Hide all overlays immediately by moving them off-screen to (-32000, -32000) without destroying HWNDs.
pub fn hide_all_overlays(app: &AppHandle) {
    for label in OVERLAY_LABELS {
        hide_overlay(app, label);
    }
}

pub fn compute_overlay_rect(anchor: ScreenRect, norm: &OverlayBox) -> ScreenRect {
    let safe = anchor.centered_16_9_safe_box();
    let w = ((safe.width as f64) * norm.w).round().max(180.0) as i32;
    let h = ((safe.height as f64) * norm.h).round().max(44.0) as i32;
    let x = safe.x + ((safe.width as f64) * norm.x).round() as i32;
    let y = safe.y + ((safe.height as f64) * norm.y).round() as i32;
    ScreenRect { x, y, width: w, height: h }
}

pub fn position_and_show_overlay(
    app: &AppHandle,
    label: &str,
    anchor: ScreenRect,
    norm: &OverlayBox,
) -> bool {
    if !norm.enabled {
        hide_overlay(app, label);
        return false;
    }
    let Some(win) = app.get_webview_window(label) else {
        return false;
    };
    let rect = compute_overlay_rect(anchor, norm);

    let _ = win.set_ignore_cursor_events(true);
    apply_win32_overlay_styles(&win);
    let _ = win.set_size(PhysicalSize::new(rect.width as u32, rect.height as u32));
    let _ = win.set_position(PhysicalPosition::new(rect.x, rect.y));
    let _ = win.show();
    true
}

pub fn primary_monitor_rect(app: &AppHandle) -> ScreenRect {
    if let Some(win) = app.get_webview_window("main") {
        if let Ok(Some(mon)) = win.primary_monitor() {
            let pos = mon.position();
            let size = mon.size();
            return ScreenRect {
                x: pos.x,
                y: pos.y,
                width: size.width as i32,
                height: size.height as i32,
            };
        }
    }
    ScreenRect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    }
}

#[cfg(windows)]
fn find_window_client_rect_by_class(class: &str, min_w: i32, min_h: i32) -> Option<ScreenRect> {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, GetClientRect, IsWindowVisible};

    let mut class_name: Vec<u16> = class.encode_utf16().collect();
    class_name.push(0);
    unsafe {
        let hwnd = FindWindowW(class_name.as_ptr(), std::ptr::null());
        if hwnd.is_null() || IsWindowVisible(hwnd) == 0 {
            return None;
        }
        let mut rect: RECT = std::mem::zeroed();
        if GetClientRect(hwnd, &mut rect) == 0 {
            return None;
        }
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        if width < min_w || height < min_h {
            return None;
        }
        let mut origin = POINT { x: 0, y: 0 };
        if ClientToScreen(hwnd, &mut origin) == 0 {
            return None;
        }
        Some(ScreenRect {
            x: origin.x,
            y: origin.y,
            width,
            height,
        })
    }
}

/// Strictly match Riot game window by Win32 class name RiotWindowClass (never by window title).
#[cfg(windows)]
pub fn find_riot_game_client_rect() -> Option<ScreenRect> {
    find_window_client_rect_by_class("RiotWindowClass", 640, 480)
}

#[cfg(not(windows))]
pub fn find_riot_game_client_rect() -> Option<ScreenRect> {
    None
}

/// Match League Client (ChampSelect) window by Win32 class name RCLIENT (never by window title).
#[cfg(windows)]
pub fn find_riot_lobby_client_rect() -> Option<ScreenRect> {
    find_window_client_rect_by_class("RCLIENT", 800, 500)
}

#[cfg(not(windows))]
pub fn find_riot_lobby_client_rect() -> Option<ScreenRect> {
    None
}

#[cfg(windows)]
fn apply_win32_overlay_styles(win: &tauri::WebviewWindow) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    };

    if let Ok(hwnd) = win.hwnd() {
        let raw = hwnd.0 as windows_sys::Win32::Foundation::HWND;
        unsafe {
            let ex = GetWindowLongPtrW(raw, GWL_EXSTYLE);
            let target = ex
                | (WS_EX_TOPMOST as isize)
                | (WS_EX_TOOLWINDOW as isize)
                | (WS_EX_LAYERED as isize)
                | (WS_EX_TRANSPARENT as isize)
                | (WS_EX_NOACTIVATE as isize);
            if target != ex {
                SetWindowLongPtrW(raw, GWL_EXSTYLE, target);
                SetWindowPos(
                    raw,
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }
}

#[cfg(not(windows))]
fn apply_win32_overlay_styles(_win: &tauri::WebviewWindow) {}

/// Non-destructive Win32 RegisterHotKey + UnregisterHotKey conflict probe.
#[cfg(windows)]
pub fn probe_hotkey_conflicts() -> Vec<HotkeyProbeItem> {
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_NOREPEAT,
    };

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
        Spec { id: "alt-a", label: "常见冲突对照", combo: "Alt+A", mods: MOD_ALT | MOD_NOREPEAT, vk: 0x41, role: None, hint: Some("微信默认截图") },
        Spec { id: "alt-q", label: "常见冲突对照", combo: "Alt+Q", mods: MOD_ALT | MOD_NOREPEAT, vk: 0x51, role: None, hint: Some("QQ/LoL自施法") },
        Spec { id: "f12", label: "常见冲突对照", combo: "F12", mods: MOD_NOREPEAT, vk: 0x7B, role: None, hint: Some("Steam/LoL截图") },
        Spec { id: "alt-space", label: "常见冲突对照", combo: "Alt+Space", mods: MOD_ALT | MOD_NOREPEAT, vk: 0x20, role: None, hint: Some("PowerToys") },
    ];

    let mut out = Vec::with_capacity(specs.len());
    for (idx, s) in specs.iter().enumerate() {
        let probe_id = 0x5A00 + idx as i32;
        unsafe {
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
    }
    out
}

#[cfg(not(windows))]
pub fn probe_hotkey_conflicts() -> Vec<HotkeyProbeItem> {
    Vec::new()
}

pub fn parse_window_mode_from_cfg(content: &str) -> Option<i32> {
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(val) = trimmed.strip_prefix("WindowMode=") {
            if let Ok(mode) = val.trim().parse::<i32>() {
                return Some(mode);
            }
        }
    }
    None
}

pub fn default_game_cfg_candidates() -> Vec<PathBuf> {
    vec![
        PathBuf::from(r"C:\WeGameApps\英雄联盟\Game\Config\game.cfg"),
        PathBuf::from(r"D:\WeGameApps\英雄联盟\Game\Config\game.cfg"),
        PathBuf::from(r"E:\WeGameApps\英雄联盟\Game\Config\game.cfg"),
        PathBuf::from(r"F:\WeGameApps\英雄联盟\Game\Config\game.cfg"),
        PathBuf::from(r"C:\Program Files\WeGameApps\英雄联盟\Game\Config\game.cfg"),
        PathBuf::from(r"C:\Riot Games\League of Legends\Config\game.cfg"),
        PathBuf::from(r"D:\Riot Games\League of Legends\Config\game.cfg"),
        PathBuf::from(r"E:\Riot Games\League of Legends\Config\game.cfg"),
    ]
}

/// Read-only inspection of LoL game.cfg WindowMode (0 = Fullscreen, 1 = Windowed, 2 = Borderless).
pub fn check_game_window_mode_with_install_dir(install_dir: Option<&PathBuf>) -> WindowModeCheck {
    let mut candidates = Vec::new();
    if let Some(dir) = install_dir {
        candidates.push(dir.join("Config").join("game.cfg"));
        if let Some(parent) = dir.parent() {
            candidates.push(parent.join("Game").join("Config").join("game.cfg"));
            candidates.push(parent.join("Config").join("game.cfg"));
        }
    }
    candidates.extend(default_game_cfg_candidates());

    for path in candidates {
        if let Ok(content) = std::fs::read_to_string(&path) {
            if let Some(mode) = parse_window_mode_from_cfg(&content) {
                let (label, ok, advisory) = match mode {
                            0 => (
                                "全屏独占 (WindowMode=0)",
                                false,
                                "全屏独占会压住所有进程外透明悬浮窗；请在游戏设置→视频中切换为「无边框」模式。",
                            ),
                            1 => (
                                "窗口模式 (WindowMode=1)",
                                true,
                                "窗口模式兼容覆盖层；推荐无边框以获得最佳视野。",
                            ),
                            2 => (
                                "无边框模式 (WindowMode=2)",
                                true,
                                "最佳配置：所有 Win32 透明置顶覆盖层可正常穿透显示。",
                            ),
                            _ => (
                                "未知窗口模式",
                                true,
                                "无法识别 WindowMode 数值，请在游戏内确认使用无边框模式。",
                            ),
                        };
                return WindowModeCheck {
                    found: true,
                    config_path: Some(path.to_string_lossy().to_string()),
                    window_mode: Some(mode),
                    mode_label: label.to_string(),
                    overlay_compatible: ok,
                    advisory: advisory.to_string(),
                };
            }
        }
    }

    WindowModeCheck {
        found: false,
        config_path: None,
        window_mode: None,
        mode_label: "未在默认路径找到 game.cfg".to_string(),
        overlay_compatible: true,
        advisory: "若游戏安装在自定义盘符，请确保游戏视频设置为「无边框」以便悬浮窗正常显示。".to_string(),
    }
}

pub fn check_game_window_mode() -> WindowModeCheck {
    let dir = crate::lcu::detect_install_dir_from_process();
    check_game_window_mode_with_install_dir(dir.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_game_cfg_paths_contain_windows_separators() {
        for p in default_game_cfg_candidates() {
            let s = p.to_string_lossy();
            assert!(s.contains('\\'), "missing backslash in game.cfg path: {s}");
            assert!(s.ends_with("\\game.cfg"), "unexpected game.cfg path: {s}");
        }
    }

    #[test]
    fn parses_game_cfg_window_mode() {
        let cfg = "[General]
Width=2560
Height=1440
WindowMode=2
";
        assert_eq!(parse_window_mode_from_cfg(cfg), Some(2));
        assert_eq!(parse_window_mode_from_cfg("WindowMode=0"), Some(0));
        assert_eq!(parse_window_mode_from_cfg("[General]
Width=1920"), None);
    }

    #[test]
    fn safe_16_9_box_centers_ultrawide_and_preserves_16_9() {
        let hd = ScreenRect { x: 0, y: 0, width: 1920, height: 1080 };
        assert_eq!(hd.centered_16_9_safe_box(), hd);

        let ultrawide = ScreenRect { x: 0, y: 0, width: 3440, height: 1440 };
        let safe = ultrawide.centered_16_9_safe_box();
        assert_eq!(safe.width, 2560);
        assert_eq!(safe.height, 1440);
        assert_eq!(safe.x, 440);
        assert_eq!(safe.y, 0);
    }
}
