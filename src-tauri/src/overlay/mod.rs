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

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecialBuildRule {
    pub id: String,
    pub enabled: bool,
    pub title: String,
    /// Match augment CN name if any keyword is contained (e.g. "装甲冲击", "暴击飞弹")
    pub augment_keywords: Vec<String>,
    /// Optional tooltip semantic match: all groups in an entry must match (e.g. ["攻击", "魔法伤害"])
    #[serde(default)]
    pub tooltip_all_keywords: Vec<String>,
    pub recommended_item_ids: Vec<u32>,
    pub advice: String,
    /// When true, prioritize recommended item in death gold-deficit guidance before completing core items
    #[serde(default)]
    pub priority_before_core: bool,
}

pub fn default_special_build_rules() -> Vec<SpecialBuildRule> {
    vec![
        SpecialBuildRule {
            id: "armor_crash_chain_vest".to_string(),
            enabled: true,
            title: "装甲冲击 → 多锁子甲开局".to_string(),
            augment_keywords: vec!["装甲冲击".to_string()],
            tooltip_all_keywords: Vec::new(),
            recommended_item_ids: vec![1031], // 锁子甲 (800G)
            advice: "抓到「装甲冲击」先连买 2~3 件锁子甲 (800G) 拉满护甲收益，再转反甲/日炎/兰顿".to_string(),
            priority_before_core: true,
        },
        SpecialBuildRule {
            id: "onhit_magic_terminus".to_string(),
            enabled: true,
            title: "攻击附带法伤 / 飞弹 → 推荐界弓".to_string(),
            augment_keywords: vec![
                "暴击飞弹".to_string(),
                "点亮他们".to_string(),
                "注魔".to_string(),
                "嗡嗡怪兽".to_string(),
                "鼓声暴起".to_string(),
                "深红钴蓝闪光".to_string(),
                "将他们放倒".to_string(),
            ],
            tooltip_all_keywords: vec!["攻击".to_string(), "魔法伤害".to_string()],
            recommended_item_ids: vec![3302], // 界弓 (3000G)
            advice: "拥有攻击附带法伤/飞弹类强化，推荐出「界弓」(3000G) 吃满攻速与双穿".to_string(),
            priority_before_core: false,
        },
    ]
}

fn default_draft_rating_source() -> String {
    "highElo".to_string()
}

fn default_build_dock() -> String {
    "right".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OverlayLayoutConfig {
    #[serde(default)]
    pub layout_schema_version: u32,
    pub opacity: f64,
    pub ocr_hotkey: String,
    pub toggle_side_hotkey: String,
    #[serde(default = "default_true")]
    pub auto_detect_augments: bool,
    /// Hero rating source on ChampSelect overlay: "highElo" (global aramkit high-elo) | "hex101" (CN 101 all-elo)
    #[serde(default = "default_draft_rating_source")]
    pub draft_rating_source: String,
    /// Horizontal dock side for in-game build overlay: "right" (default) | "left" (for left-side minimap users)
    #[serde(default = "default_build_dock")]
    pub build_dock: String,
    /// Built-in tactical build rule group IDs explicitly muted by the user (Morph A: unified engine catalog)
    #[serde(default)]
    pub disabled_tactical_rule_groups: Vec<String>,
    /// Legacy <v6 config field kept deserialize-only for one-time migration; no longer persisted or sent via IPC.
    #[serde(default, skip_serializing)]
    pub special_build_rules: Vec<SpecialBuildRule>,
    pub augments: OverlayBox,
    pub death: OverlayBox,
    pub build: OverlayBox,
    pub players: OverlayBox,
    pub draft: OverlayBox,
}

impl Default for OverlayLayoutConfig {
    fn default() -> Self {
        Self {
            layout_schema_version: 6,
            opacity: 0.94,
            ocr_hotkey: String::new(),
            toggle_side_hotkey: "F6".to_string(),
            auto_detect_augments: true,
            draft_rating_source: default_draft_rating_source(),
            build_dock: default_build_dock(),
            disabled_tactical_rule_groups: Vec::new(),
            special_build_rules: Vec::new(),
            augments: OverlayBox {
                // Horizontally centered ~1132x145 on 1920x1080 (0.205 + 0.59/2 = 0.500),
                // raised cleanly above the 3 native augment cards & coin piles (bottom 0.182 < native card top ~0.19).
                x: 0.205,
                y: 0.048,
                w: 0.59,
                h: 0.134,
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
                // HexBox+ right-side dynamic build card (~372x459 on 1920x1080; bottom 0.570 well above minimap)
                x: 0.796,
                y: 0.145,
                w: 0.194,
                h: 0.425,
                enabled: true,
            },
            players: OverlayBox {
                // Disabled by default per user preference (keep right-side build only; opt-in via Settings)
                x: 0.012,
                y: 0.045,
                w: 0.195,
                h: 0.275,
                enabled: false,
            },
            draft: OverlayBox {
                // Transparent full-client canvas anchored 1:1 to RCLIENT; only micro-badges paint
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 1.0,
                enabled: true,
            },
        }
    }
}

impl OverlayLayoutConfig {
    /// Return authoritative built-in special build rules with enabled states synced from `disabled_tactical_rule_groups`.
    pub fn effective_special_build_rules(&self) -> Vec<SpecialBuildRule> {
        let mut rules = default_special_build_rules();
        for rule in &mut rules {
            let group_id = match rule.id.as_str() {
                "armor_crash_chain_vest" => "mech_armor_crash",
                "onhit_magic_terminus" => "mech_onhit_terminus",
                _ => continue,
            };
            if self
                .disabled_tactical_rule_groups
                .iter()
                .any(|d| d == group_id)
            {
                rule.enabled = false;
            }
        }
        rules
    }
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
    /// Compute centered 16:9 safe box inside an arbitrary aspect-ratio viewport:
    /// - 16:9 (within ±2px rounding such as 1366×768): unchanged.
    /// - Wider than 16:9 (21:9, 24:10, 32:9): horizontally centered `H * 16/9 × H`.
    /// - Taller than 16:9 (16:10, 3:2, 4:3, 5:4): vertically centered `W × W * 9/16`.
    pub fn centered_16_9_safe_box(self) -> ScreenRect {
        if self.width <= 0 || self.height <= 0 {
            return self;
        }
        let target_w = ((self.height as f64) * 16.0 / 9.0).round() as i32;
        if target_w > 0 && self.width - target_w > 2 {
            let offset_x = (self.width - target_w) / 2;
            return ScreenRect {
                x: self.x + offset_x,
                y: self.y,
                width: target_w,
                height: self.height,
            };
        }
        let target_h = ((self.width as f64) * 9.0 / 16.0).round() as i32;
        if target_h > 0 && self.height - target_h > 2 {
            let offset_y = (self.height - target_h) / 2;
            return ScreenRect {
                x: self.x,
                y: self.y + offset_y,
                width: self.width,
                height: target_h,
            };
        }
        self
    }
}

pub fn config_file_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("LeagueKit").join("overlay_layout.json"))
}

fn sanitize_box(b: &mut OverlayBox) {
    if !b.x.is_finite() { b.x = 0.0; }
    if !b.y.is_finite() { b.y = 0.0; }
    if !b.w.is_finite() { b.w = 0.2; }
    if !b.h.is_finite() { b.h = 0.1; }
    b.x = b.x.clamp(0.0, 0.95);
    b.y = b.y.clamp(0.0, 0.95);
    b.w = b.w.clamp(0.05, 1.0);
    b.h = b.h.clamp(0.03, 1.0);
}

pub fn sanitize_layout_config(cfg: &mut OverlayLayoutConfig) {
    if !cfg.opacity.is_finite() {
        cfg.opacity = 0.94;
    }
    cfg.opacity = cfg.opacity.clamp(0.55, 1.0);
    cfg.ocr_hotkey = cfg.ocr_hotkey.trim().to_string();
    cfg.toggle_side_hotkey = cfg.toggle_side_hotkey.trim().to_string();
    cfg.build_dock = if cfg.build_dock.eq_ignore_ascii_case("left") {
        "left".to_string()
    } else {
        "right".to_string()
    };

    // Deduplicate and clean disabled tactical rule group IDs
    let mut seen = std::collections::HashSet::new();
    cfg.disabled_tactical_rule_groups.retain(|id| {
        let trimmed = id.trim();
        !trimmed.is_empty() && seen.insert(trimmed.to_string())
    });

    // Authoritative auto-calibrated overlay boxes (preserve each surface's enabled flag)
    let def = OverlayLayoutConfig::default();
    let aug_en = cfg.augments.enabled;
    let death_en = cfg.death.enabled;
    let build_en = cfg.build.enabled;
    let players_en = cfg.players.enabled;
    let draft_en = cfg.draft.enabled;

    cfg.augments = OverlayBox { enabled: aug_en, ..def.augments };
    cfg.death = OverlayBox { enabled: death_en, ..def.death };
    cfg.draft = OverlayBox { enabled: draft_en, ..def.draft };
    if cfg.build_dock == "left" {
        cfg.build = OverlayBox {
            x: 0.012,
            enabled: build_en,
            ..def.build
        };
        cfg.players = OverlayBox {
            x: 0.793,
            enabled: players_en,
            ..def.players
        };
    } else {
        cfg.build = OverlayBox { enabled: build_en, ..def.build };
        cfg.players = OverlayBox { enabled: players_en, ..def.players };
    }

    sanitize_box(&mut cfg.augments);
    sanitize_box(&mut cfg.death);
    sanitize_box(&mut cfg.build);
    sanitize_box(&mut cfg.players);
    sanitize_box(&mut cfg.draft);

    // Legacy field is deserialize-only for <v6 migration; keep empty in memory after sanitization
    cfg.special_build_rules.clear();
}

pub fn load_layout_config() -> OverlayLayoutConfig {
    let Some(path) = config_file_path() else {
        return OverlayLayoutConfig::default();
    };
    let mut cfg = match std::fs::read_to_string(&path) {
        Ok(txt) => match serde_json::from_str::<OverlayLayoutConfig>(&txt) {
            Ok(parsed) => parsed,
            Err(e) => {
                tracing::warn!("overlay_layout.json parse failed ({e}); falling back to default");
                OverlayLayoutConfig::default()
            }
        },
        Err(_) => OverlayLayoutConfig::default(),
    };

    let def = OverlayLayoutConfig::default();
    let mut migrated = false;

    // Preserve legacy user intents BEFORE v6 auto-geometry normalization
    if cfg.layout_schema_version < 3 {
        cfg.players.enabled = false;
        migrated = true;
    }
    if cfg.layout_schema_version < 4 && cfg.opacity < 0.80 {
        cfg.opacity = def.opacity;
        migrated = true;
    }
    if cfg.layout_schema_version < 6 {
        // 1B migration: clear legacy default F8 so OCR runs silently without occupying a global hotkey
        if cfg.ocr_hotkey.trim().eq_ignore_ascii_case("F8") {
            cfg.ocr_hotkey.clear();
        }
        // Preserve left-docked build panel preference if the user previously dragged it left
        if cfg.build.x < 0.40 {
            cfg.build_dock = "left".to_string();
        } else {
            cfg.build_dock = "right".to_string();
        }
        // Carry over disabled state of legacy built-in rules into Morph A group mute list
        for r in &cfg.special_build_rules {
            if !r.enabled {
                let group = match r.id.as_str() {
                    "armor_crash_chain_vest" => Some("mech_armor_crash"),
                    "onhit_magic_terminus" => Some("mech_onhit_terminus"),
                    _ => None,
                };
                if let Some(g) = group {
                    if !cfg.disabled_tactical_rule_groups.iter().any(|x| x == g) {
                        cfg.disabled_tactical_rule_groups.push(g.to_string());
                    }
                }
            }
        }
        cfg.layout_schema_version = 6;
        migrated = true;
    }

    sanitize_layout_config(&mut cfg);
    if migrated {
        let _ = save_layout_config(&cfg);
    }
    cfg
}

pub fn save_layout_config(cfg: &OverlayLayoutConfig) -> Result<(), String> {
    let mut clean = cfg.clone();
    sanitize_layout_config(&mut clean);
    let path = config_file_path().ok_or_else(|| "无法解析本地配置目录".to_string())?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let body = serde_json::to_string_pretty(&clean).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, &body).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).or_else(|_| std::fs::write(&path, body)).map_err(|e| e.to_string())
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
/// For the full-viewport `overlay-draft` surface, also shrink it to 16×16 while hidden so Chromium
/// releases its 1080p/1440p transparent compositor surface from VRAM during `InProgress`.
pub fn hide_overlay(app: &AppHandle, label: &str) {
    if let Some(win) = app.get_webview_window(label) {
        let _ = win.set_position(PhysicalPosition::new(OFF_SCREEN_COORD, OFF_SCREEN_COORD));
        let _ = win.hide();
        if label == "overlay-draft" {
            let _ = win.set_size(PhysicalSize::new(16, 16));
        }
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

/// Aspect-aware overlay rect calculator by surface role:
/// - `overlay-augments`: centered 16:9 modal strictly aligned above native LoL augment cards.
/// - `overlay-draft`: anchored 1:1 to raw `RCLIENT` client area (no vertical/horizontal letterbox shift).
/// - `overlay-death`: horizontally centered in 16:9 safe box, vertically anchored to top edge of `anchor`.
/// - `overlay-build` / `overlay-players`: sized to safe box, anchored to real screen edges so 16:10/3:2/4:3
///   displays never push HUD panels down into center gameplay and 21:9/32:9 keep side panels docked cleanly.
pub fn compute_overlay_rect_for_label(
    label: &str,
    anchor: ScreenRect,
    norm: &OverlayBox,
) -> ScreenRect {
    if label == "overlay-draft" {
        let w = ((anchor.width as f64) * norm.w).round().max(180.0) as i32;
        let h = ((anchor.height as f64) * norm.h).round().max(44.0) as i32;
        let x = anchor.x + ((anchor.width as f64) * norm.x).round() as i32;
        let y = anchor.y + ((anchor.height as f64) * norm.y).round() as i32;
        return ScreenRect { x, y, width: w, height: h };
    }

    let safe = anchor.centered_16_9_safe_box();
    let w = ((safe.width as f64) * norm.w).round().max(180.0) as i32;
    let h = ((safe.height as f64) * norm.h).round().max(44.0) as i32;

    if label == "overlay-augments" {
        let x = safe.x + ((safe.width as f64) * norm.x).round() as i32;
        let y = safe.y + ((safe.height as f64) * norm.y).round() as i32;
        return ScreenRect { x, y, width: w, height: h };
    }

    if label == "overlay-death" {
        let x = safe.x + ((safe.width as f64) * norm.x).round() as i32;
        let y = anchor.y + ((safe.height as f64) * norm.y).round() as i32;
        return ScreenRect { x, y, width: w, height: h };
    }

    // Side-docked panels (`overlay-build`, `overlay-players`): anchor to real left/right & top screen edges
    let y = anchor.y + ((safe.height as f64) * norm.y).round() as i32;
    let x = if norm.x + norm.w * 0.5 >= 0.5 {
        let right_margin = ((1.0 - (norm.x + norm.w)).max(0.0) * (safe.width as f64)).round() as i32;
        (anchor.x + anchor.width - w - right_margin).max(anchor.x)
    } else {
        let left_margin = (norm.x.max(0.0) * (safe.width as f64)).round() as i32;
        anchor.x + left_margin
    };
    ScreenRect { x, y, width: w, height: h }
}

/// Transparent downward headroom multiplier for `overlay-augments` so hover tooltips below
/// the card bar render without clipping while keeping the lower area 100% invisible & click-through.
pub const AUGMENTS_TOOLTIP_PAD_RATIO: f64 = 1.90;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OverlayCursorEvent {
    pub inside: bool,
    /// Normalized cursor X in `[0.0, 1.0]` inside the overlay window rect.
    pub nx: f64,
    /// Normalized cursor Y in `[0.0, 1.0]` inside the overlay window rect.
    pub ny: f64,
}

/// Read-only Win32 cursor sampler for click-through overlays (`WS_EX_TRANSPARENT`).
/// Allows rich hover tooltips over small buff/nerf badges without ever intercepting mouse clicks.
#[cfg(windows)]
pub fn sample_cursor_in_overlay(app: &AppHandle, label: &str) -> Option<OverlayCursorEvent> {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect};

    let win = app.get_webview_window(label)?;
    let hwnd = win.hwnd().ok()?;
    let raw = hwnd.0 as windows_sys::Win32::Foundation::HWND;

    unsafe {
        let mut pt = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut pt) == 0 {
            return None;
        }
        let mut rect: RECT = std::mem::zeroed();
        if GetWindowRect(raw, &mut rect) == 0 {
            return None;
        }
        let w = (rect.right - rect.left) as f64;
        let h = (rect.bottom - rect.top) as f64;
        if w < 16.0 || h < 16.0 || rect.left <= OFF_SCREEN_COORD / 2 {
            return Some(OverlayCursorEvent {
                inside: false,
                nx: -1.0,
                ny: -1.0,
            });
        }
        let inside = pt.x >= rect.left && pt.x <= rect.right && pt.y >= rect.top && pt.y <= rect.bottom;
        if !inside {
            return Some(OverlayCursorEvent {
                inside: false,
                nx: -1.0,
                ny: -1.0,
            });
        }
        // Quantize to 0.002 (~3.8px on 1080p) so micro-jitter doesn't flood IPC
        let q = |v: f64| (v.clamp(0.0, 1.0) * 500.0).round() / 500.0;
        Some(OverlayCursorEvent {
            inside: true,
            nx: q((pt.x - rect.left) as f64 / w),
            ny: q((pt.y - rect.top) as f64 / h),
        })
    }
}

#[cfg(not(windows))]
pub fn sample_cursor_in_overlay(_app: &AppHandle, _label: &str) -> Option<OverlayCursorEvent> {
    None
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
    let mut rect = compute_overlay_rect_for_label(label, anchor, norm);
    if label == "overlay-augments" {
        rect.height = ((rect.height as f64) * AUGMENTS_TOOLTIP_PAD_RATIO).round() as i32;
    }

    let _ = win.set_ignore_cursor_events(true);
    apply_win32_overlay_styles(&win);
    // Position before size so moving onto a different-DPI monitor applies target DPI before resizing
    let _ = win.set_position(PhysicalPosition::new(rect.x, rect.y));
    let _ = win.set_size(PhysicalSize::new(rect.width as u32, rect.height as u32));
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
const RIOT_WINDOW_CLASS_W: &[u16] = &[
    b'R' as u16, b'i' as u16, b'o' as u16, b't' as u16, b'W' as u16, b'i' as u16, b'n' as u16,
    b'd' as u16, b'o' as u16, b'w' as u16, b'C' as u16, b'l' as u16, b'a' as u16, b's' as u16,
    b's' as u16, 0,
];

#[cfg(windows)]
const RCLIENT_CLASS_W: &[u16] = &[
    b'R' as u16, b'C' as u16, b'L' as u16, b'I' as u16, b'E' as u16, b'N' as u16, b'T' as u16, 0,
];

#[cfg(windows)]
fn find_window_client_rect_by_class_w(class_w: &[u16], min_w: i32, min_h: i32) -> Option<ScreenRect> {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetClientRect, IsIconic, IsWindowVisible,
    };

    unsafe {
        let hwnd = FindWindowW(class_w.as_ptr(), std::ptr::null());
        if hwnd.is_null() || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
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
    find_window_client_rect_by_class_w(RIOT_WINDOW_CLASS_W, 640, 480)
}

#[cfg(not(windows))]
pub fn find_riot_game_client_rect() -> Option<ScreenRect> {
    None
}

/// Match League Client (ChampSelect) window by Win32 class name RCLIENT (never by window title).
#[cfg(windows)]
pub fn find_riot_lobby_client_rect() -> Option<ScreenRect> {
    find_window_client_rect_by_class_w(RCLIENT_CLASS_W, 800, 500)
}

#[cfg(not(windows))]
pub fn find_riot_lobby_client_rect() -> Option<ScreenRect> {
    None
}

#[cfg(windows)]
fn apply_win32_overlay_styles(win: &tauri::WebviewWindow) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, HWND_TOPMOST,
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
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
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }
}

#[cfg(not(windows))]
fn apply_win32_overlay_styles(_win: &tauri::WebviewWindow) {}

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
    let mut out = Vec::new();
    for drive in ['C', 'D', 'E', 'F', 'G', 'H'] {
        out.push(PathBuf::from(format!(r"{drive}:\WeGameApps\英雄联盟\Game\Config\game.cfg")));
        out.push(PathBuf::from(format!(r"{drive}:\Program Files\WeGameApps\英雄联盟\Game\Config\game.cfg")));
        out.push(PathBuf::from(format!(r"{drive}:\Tencent\WeGameApps\英雄联盟\Game\Config\game.cfg")));
        out.push(PathBuf::from(format!(r"{drive}:\Riot Games\League of Legends\Config\game.cfg")));
    }
    out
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
        if let Some(content) = crate::lcu::read_file_shared_lossy(&path) {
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
        // Standard 16:9 (including 1366x768 1px rounding) stays untouched
        for (w, h) in [
            (1280, 720),
            (1366, 768),
            (1600, 900),
            (1920, 1080),
            (2560, 1440),
            (3840, 2160),
        ] {
            let r = ScreenRect { x: 0, y: 0, width: w, height: h };
            assert_eq!(r.centered_16_9_safe_box(), r, "16:9 {w}x{h} should be preserved");
        }

        // Ultrawide / super-ultrawide (21:9, 24:10, 32:9): horizontally centered
        let ultrawide = ScreenRect { x: 0, y: 0, width: 3440, height: 1440 };
        let safe = ultrawide.centered_16_9_safe_box();
        assert_eq!(safe.width, 2560);
        assert_eq!(safe.height, 1440);
        assert_eq!(safe.x, 440);
        assert_eq!(safe.y, 0);

        let uw_1080 = ScreenRect { x: 0, y: 0, width: 2560, height: 1080 }.centered_16_9_safe_box();
        assert_eq!(uw_1080, ScreenRect { x: 320, y: 0, width: 1920, height: 1080 });

        let super_uw = ScreenRect { x: 0, y: 0, width: 5120, height: 1440 }.centered_16_9_safe_box();
        assert_eq!(super_uw, ScreenRect { x: 1280, y: 0, width: 2560, height: 1440 });

        // 16:10 laptop displays (1920x1200, 2560x1600, 2880x1800, 3840x2400): vertically centered
        let wuxga = ScreenRect { x: 0, y: 0, width: 1920, height: 1200 }.centered_16_9_safe_box();
        assert_eq!(wuxga, ScreenRect { x: 0, y: 60, width: 1920, height: 1080 });

        let wqxga = ScreenRect { x: 0, y: 0, width: 2560, height: 1600 }.centered_16_9_safe_box();
        assert_eq!(wqxga, ScreenRect { x: 0, y: 80, width: 2560, height: 1440 });

        let laptop_2880 = ScreenRect { x: 0, y: 0, width: 2880, height: 1800 }.centered_16_9_safe_box();
        assert_eq!(laptop_2880, ScreenRect { x: 0, y: 90, width: 2880, height: 1620 });

        let uhd_16_10 = ScreenRect { x: 0, y: 0, width: 3840, height: 2400 }.centered_16_9_safe_box();
        assert_eq!(uhd_16_10, ScreenRect { x: 0, y: 120, width: 3840, height: 2160 });

        // 3:2 / 4:3 / 5:4 displays: vertically centered
        let r_3_2 = ScreenRect { x: 0, y: 0, width: 2160, height: 1440 }.centered_16_9_safe_box();
        assert_eq!(r_3_2, ScreenRect { x: 0, y: 112, width: 2160, height: 1215 });

        let r_4_3 = ScreenRect { x: 0, y: 0, width: 1600, height: 1200 }.centered_16_9_safe_box();
        assert_eq!(r_4_3, ScreenRect { x: 0, y: 150, width: 1600, height: 900 });

        let r_5_4 = ScreenRect { x: 0, y: 0, width: 1280, height: 1024 }.centered_16_9_safe_box();
        assert_eq!(r_5_4, ScreenRect { x: 0, y: 152, width: 1280, height: 720 });
    }

    #[test]
    fn overlay_rect_for_label_anchors_edge_hud_and_draft_without_letterbox_push() {
        let cfg = OverlayLayoutConfig::default();
        // 16:10 laptop display (1920x1200 -> safe box offset_y = +60)
        let wuxga = ScreenRect { x: 0, y: 0, width: 1920, height: 1200 };
        let aug = compute_overlay_rect_for_label("overlay-augments", wuxga, &cfg.augments);
        let death = compute_overlay_rect_for_label("overlay-death", wuxga, &cfg.death);
        let build = compute_overlay_rect_for_label("overlay-build", wuxga, &cfg.build);
        let players = compute_overlay_rect_for_label("overlay-players", wuxga, &cfg.players);

        // Centered modal follows 16:9 safe box (+60 vertical offset)
        assert_eq!(aug.y, 60 + (1080.0 * cfg.augments.y).round() as i32);
        // Top HUD & side panels stay anchored to real top edge (y=0), NOT pushed +60px down
        assert_eq!(death.y, (1080.0 * cfg.death.y).round() as i32);
        assert_eq!(build.y, (1080.0 * cfg.build.y).round() as i32);
        assert_eq!(players.y, (1080.0 * cfg.players.y).round() as i32);

        // 21:9 ultrawide: build docks to real right edge, players to real left edge
        let uw = ScreenRect { x: 0, y: 0, width: 3440, height: 1440 };
        let build_uw = compute_overlay_rect_for_label("overlay-build", uw, &cfg.build);
        let players_uw = compute_overlay_rect_for_label("overlay-players", uw, &cfg.players);
        assert!(build_uw.x + build_uw.width > 3350, "right-docked build should hug real right edge");
        assert!(players_uw.x < 60, "left-docked players should hug real left edge");

        // Draft overlay anchors 1:1 to raw RCLIENT rect even if non-16:9
        let lobby = ScreenRect { x: 100, y: 50, width: 1600, height: 1000 };
        let draft = compute_overlay_rect_for_label("overlay-draft", lobby, &cfg.draft);
        assert_eq!(draft, lobby);
    }
}
