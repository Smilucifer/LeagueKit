//! Dual-engine screen-crop augment & champion card recognizer:
//! 1. Primary: Pure-Rust PaddleOCR v4 ONNX (`tract-onnx`) + adaptive white-text title bbox.
//! 2. Secondary: Official `large_Icon` tight-bbox 32x32 NCC recovery for weak/missed slots.
//! 3. Fallback: Upgraded WinRT `Windows.Media.Ocr` (contrast-inverted black-on-white + border padding).
//!
//! Zero Python/PowerShell child processes, zero temporary image files, zero memory reading.
//! Anchors strictly to `RiotWindowClass` physical client area -> centered 16:9 safe box.

pub mod dxgi_capture;
pub mod icon_match;
pub mod paddle;
pub use crate::tactics;
pub mod bonus;
pub mod input;
pub mod matcher;
pub mod watcher;
pub use bonus::compute_augment_gold_value;
pub use input::{detect_card_body_click_detail, detect_cursor_card_slot_n, is_riot_game_foreground, is_scoreboard_tab_held, reset_mouse_click_latch};
pub use matcher::{match_augment_from_text, match_augment_from_text_in_subset, match_champion_from_text, normalize_augment_text};
pub use watcher::{heal_augment_event_with_prev, AugmentWatchAction, AugmentWatchTracker, AutoDetectWindowController};
use matcher::empty_ocr_slots;

use crate::lcu::now_ms;
use crate::ocr::tactics::LiveTeamTactics;
use crate::overlay::{ScreenRect, SpecialBuildRule};
use crate::sources::aramkit::{
    AramkitHeroAugmentProfile, AugmentBigDataStages, BigDataStageSnapshot, StageAugmentMetric,
};
use crate::sources::ddragon::DDragonCatalog;
use crate::sources::hex101::{
    AugmentCatalogItem, HexAugmentRankRow, HexDataSnapshot, HexHeroAugmentPick, HexHeroBuildDetail,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Instant;

/// Raw 32-bit BGRA image buffer captured via GDI `BitBlt` or decoded from test screenshots.
#[derive(Debug, Clone)]
pub struct BgraImage {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl BgraImage {
    pub fn crop_subrect(&self, x: usize, y: usize, w: usize, h: usize) -> Self {
        let x0 = x.min(self.width);
        let y0 = y.min(self.height);
        let cw = w.min(self.width.saturating_sub(x0));
        let ch = h.min(self.height.saturating_sub(y0));
        if cw == 0 || ch == 0 || self.data.len() < self.width * self.height * 4 {
            return Self {
                width: 0,
                height: 0,
                data: Vec::new(),
            };
        }
        let mut out = vec![0u8; cw * ch * 4];
        for row in 0..ch {
            let src_off = ((y0 + row) * self.width + x0) * 4;
            let dst_off = row * cw * 4;
            out[dst_off..dst_off + cw * 4]
                .copy_from_slice(&self.data[src_off..src_off + cw * 4]);
        }
        Self {
            width: cw,
            height: ch,
            data: out,
        }
    }
}

/// Verified 16:9 normalized crop boxes for the 3 KIWI augment card titles.
/// Live 1440p/1080p pixel measurement: title text sits at 434..453/1080 (0.402..0.419),
/// dark gap at 454..463/1080, and category tag pills (e.g. "速度 复原力") start at 464/1080 (0.430).
/// Cropping 418..462/1080 gives generous headroom above titles for adaptive white-text bbox extraction
/// while staying strictly above the category tag pills below.
const AUGMENT_CROP_NORM: [(f64, f64, f64, f64); 3] = [
    (458.0 / 1920.0, 418.0 / 1080.0, 268.0 / 1920.0, 44.0 / 1080.0),
    (826.0 / 1920.0, 418.0 / 1080.0, 268.0 / 1920.0, 44.0 / 1080.0),
    (1195.0 / 1920.0, 418.0 / 1080.0, 268.0 / 1920.0, 44.0 / 1080.0),
];

/// Normalized 16:9 crop boxes for 4-choice KIWI augment encounters (4 cards centered symmetrically).
const AUGMENT_CROP_NORM_4: [(f64, f64, f64, f64); 4] = [
    (284.0 / 1920.0, 418.0 / 1080.0, 256.0 / 1920.0, 44.0 / 1080.0),
    (646.0 / 1920.0, 418.0 / 1080.0, 256.0 / 1920.0, 44.0 / 1080.0),
    (1018.0 / 1920.0, 418.0 / 1080.0, 256.0 / 1920.0, 44.0 / 1080.0),
    (1380.0 / 1920.0, 418.0 / 1080.0, 256.0 / 1920.0, 44.0 / 1080.0),
];

/// Verified from live 1920x1080 Riot Client screenshots of ARAM/KIWI «选择你的英雄» Champion Cards:
/// Gold role icons end at y=609..610px (0.5648), white champion titles sit at y=630..656px (0.5833..0.6074).
/// Cropping y=0.573..0.621 (619..671px) cleanly excludes the role icon above while framing titles on both 2-card & 3-card layouts.
const CHAMP_CARD_CROP_NORM_2: [(f64, f64, f64, f64); 2] = [
    (0.352, 0.573, 0.128, 0.048),
    (0.520, 0.573, 0.128, 0.048),
];

/// 3-card blessed layout for ARAM/KIWI «选择你的英雄» Champion Cards (measured 1920x1080:
/// Card 1 center 0.330, Card 2 center 0.499, Card 3 center 0.667).
const CHAMP_CARD_CROP_NORM_3: [(f64, f64, f64, f64); 3] = [
    (0.268, 0.573, 0.128, 0.048),
    (0.436, 0.573, 0.128, 0.048),
    (0.605, 0.573, 0.128, 0.048),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrAugmentSlot {
    pub slot_index: usize,
    pub raw_text: String,
    pub matched: bool,
    pub match_confidence: f64,
    pub augment_id: Option<u32>,
    pub name: Option<String>,
    pub level: Option<String>,
    pub level_zh: Option<String>,
    pub icon_url: Option<String>,
    pub tooltip: Option<String>,
    /// Global 101 five-tier value badge ("夯" / "顶级" / "人上人" / "NPC" / "拉完了")
    pub global_value_tier: Option<String>,
    /// Explicit global 101 win rate (0.0..1.0)
    pub global_win_rate: Option<f64>,
    pub global_pick_rate: Option<f64>,
    /// Hero-specific 101 `augment_json_irank` rank & grade ("S" / "A" / "B"...)
    pub hero_rank: Option<u32>,
    pub hero_grade: Option<String>,
    pub hero_pick_rate: Option<f64>,
    /// Context-aware tactical verdict: "strong" | "good" | "conflict" | "late_trap" | "neutral"
    pub verdict: String,
    pub verdict_label: String,
    /// Highlighted as "★ 本局首选" when composite 101 + match-context score clearly wins
    pub is_best_pick: bool,
    /// High-Elo big-data per-round stats (prefers hero-specific stage -> hero all -> global stage)
    pub stage_win_rate: Option<f64>,
    pub stage_pick_rate: Option<f64>,
    pub stage_tier: Option<String>,
    pub stage_sample_count: u64,
    /// Provenance of `stage_*`: "hero_stage" | "hero_all" | "global_stage"
    #[serde(default)]
    pub stage_scope: Option<String>,
    /// Deterministic local synergy explanation (never fabricated)
    pub synergy_reason: String,
    /// Special build-flow reminder if this augment matches a SpecialBuildRule (e.g. 装甲冲击 -> 多锁子甲)
    pub special_build_hint: Option<String>,
    /// Total estimated equivalent gold value (augment base strength + bonus gold/anvils/encounter stats)
    #[serde(default)]
    pub equivalent_gold: u32,
    #[serde(default)]
    pub base_gold_value: u32,
    #[serde(default)]
    pub bonus_gold_value: u32,
    #[serde(default)]
    pub bonus_gold_note: Option<String>,
    /// Dual-augment synergy match with an already-picked augment (from global high-Elo augmentCombinations)
    #[serde(default)]
    pub combo_partner_name: Option<String>,
    #[serde(default)]
    pub combo_win_rate: Option<f64>,
    #[serde(default)]
    pub combo_sample_count: u64,
    /// Personal SQLite hands-on augment history (shown when personal_games >= 5 and WR deviates significantly)
    #[serde(default)]
    pub personal_games: u32,
    #[serde(default)]
    pub personal_win_rate: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrAugmentResultEvent {
    pub timestamp_ms: u64,
    pub elapsed_ms: u64,
    pub source: String,
    pub window_found: bool,
    pub hero_champion_id: i64,
    pub current_round: u8,
    pub big_data_matches: u64,
    pub enemy_summary: Option<String>,
    pub self_archetype_label: Option<String>,
    pub error: Option<String>,
    /// Number of augment cards on screen (3 for standard, 4 for random 4-choice encounters)
    #[serde(default = "default_card_count")]
    pub card_count: u8,
    pub slots: Vec<OcrAugmentSlot>,
}

fn default_card_count() -> u8 {
    3
}

fn rects_from_norm(anchor: ScreenRect, norms: &[(f64, f64, f64, f64)]) -> Vec<ScreenRect> {
    let safe = anchor.centered_16_9_safe_box();
    norms
        .iter()
        .map(|&(nx, ny, nw, nh)| ScreenRect {
            x: safe.x + ((safe.width as f64) * nx).round() as i32,
            y: safe.y + ((safe.height as f64) * ny).round() as i32,
            width: ((safe.width as f64) * nw).round().max(16.0) as i32,
            height: ((safe.height as f64) * nh).round().max(16.0) as i32,
        })
        .collect()
}

/// Compute the 3 physical screen crop rectangles inside the centered 16:9 safe box of the game window.
pub fn augment_crop_rects(game_rect: ScreenRect) -> [ScreenRect; 3] {
    let v = rects_from_norm(game_rect, &AUGMENT_CROP_NORM);
    [v[0], v[1], v[2]]
}

/// Compute the 4 physical screen crop rectangles for 4-choice augment encounters.
pub fn augment_crop_rects_4(game_rect: ScreenRect) -> [ScreenRect; 4] {
    let v = rects_from_norm(game_rect, &AUGMENT_CROP_NORM_4);
    [v[0], v[1], v[2], v[3]]
}

/// Compute card-body bonus text crop rectangles directly below each title box (to catch encounter bonus gold/anvils/stats).
fn augment_bonus_crop_rects(game_rect: ScreenRect, card_count: usize) -> Vec<ScreenRect> {
    let norms: &[(f64, f64, f64, f64)] = if card_count == 4 {
        &AUGMENT_CROP_NORM_4
    } else {
        &AUGMENT_CROP_NORM
    };
    let safe = game_rect.centered_16_9_safe_box();
    norms
        .iter()
        .map(|&(nx, _ny, nw, _nh)| ScreenRect {
            x: safe.x + ((safe.width as f64) * nx).round() as i32,
            y: safe.y + ((safe.height as f64) * 0.465).round() as i32,
            width: ((safe.width as f64) * nw).round().max(16.0) as i32,
            height: ((safe.height as f64) * 0.305).round().max(24.0) as i32,
        })
        .collect()
}

/// Compute centered card silhouette icon crop rectangles above each title box (1080p verified:
/// icon sits at y=240..382/1080 inside the dark card interior; box covers 226..398/1080 x 188/1920
/// with comfortable margin while staying strictly inside the silver/gold card frame).
pub fn augment_icon_crop_rects(game_rect: ScreenRect, card_count: usize) -> Vec<ScreenRect> {
    let norms: &[(f64, f64, f64, f64)] = if card_count == 4 {
        &AUGMENT_CROP_NORM_4
    } else {
        &AUGMENT_CROP_NORM
    };
    let safe = game_rect.centered_16_9_safe_box();
    let icon_w_norm = 188.0 / 1920.0;
    let icon_y_norm = 226.0 / 1080.0;
    let icon_h_norm = 172.0 / 1080.0;
    norms
        .iter()
        .map(|&(nx, _ny, nw, _nh)| {
            let cx = nx + nw * 0.5;
            let ix = (cx - icon_w_norm * 0.5).clamp(0.0, 1.0 - icon_w_norm);
            ScreenRect {
                x: safe.x + ((safe.width as f64) * ix).round() as i32,
                y: safe.y + ((safe.height as f64) * icon_y_norm).round() as i32,
                width: ((safe.width as f64) * icon_w_norm).round().max(24.0) as i32,
                height: ((safe.height as f64) * icon_h_norm).round().max(24.0) as i32,
            }
        })
        .collect()
}

/// Adaptive white-text title line bounding-box extractor:
/// - Scans inside the inner horizontal band (trimming outer 5% left/right edges so gold/silver
///   card frames never leak in as bogus leading/trailing glyphs).
/// - Locates the primary bright-white title row band and tight horizontal text span, stopping at
///   any dark horizontal gap so category tag pills below never merge into the title.
/// - Returns a cleanly padded `BgraImage` framed specifically for `h = 48` PaddleOCR / WinRT OCR.
#[cfg(test)]
pub fn extract_adaptive_title_crop(img: &BgraImage) -> BgraImage {
    extract_adaptive_title_crop_ex(img).0
}

/// Adaptive white-text title extractor returning `(cropped_image, found_title_band)`.
/// `found_title_band == false` indicates no bright-white title line was detected inside the crop.
fn extract_adaptive_title_crop_ex(img: &BgraImage) -> (BgraImage, bool) {
    if img.width < 24 || img.height < 12 || img.data.len() < img.width * img.height * 4 {
        return (img.clone(), false);
    }

    let margin_x = (img.width / 20).max(2); // exclude outer 5% card-border edges
    let x_scan_start = margin_x;
    let x_scan_end = img.width.saturating_sub(margin_x);
    if x_scan_end <= x_scan_start + 12 {
        return (img.clone(), false);
    }

    let is_title_pixel = |b: u8, g: u8, r: u8| -> bool {
        let min_c = r.min(g).min(b);
        let max_c = r.max(g).max(b);
        let diff = max_c - min_c;
        // Crisp white/cream title glyphs on dark card background
        (min_c >= 150 && diff <= 68) || (max_c >= 205 && min_c >= 130 && diff <= 85)
    };

    let mut row_counts = vec![0usize; img.height];
    for (y, row_cnt) in row_counts.iter_mut().enumerate() {
        let mut cnt = 0usize;
        for x in x_scan_start..x_scan_end {
            let i = (y * img.width + x) * 4;
            if is_title_pixel(img.data[i], img.data[i + 1], img.data[i + 2]) {
                cnt += 1;
            }
        }
        *row_cnt = cnt;
    }

    // Collect contiguous vertical bands (allowing a 1px horizontal stroke gap inside a glyph line)
    let min_row_px = 3usize;
    let mut bands: Vec<(usize, usize, usize)> = Vec::new(); // (y0, y1_inclusive, total_px)
    let mut y = 0usize;
    while y < img.height {
        if row_counts[y] >= min_row_px {
            let start = y;
            let mut end = y;
            let mut total = row_counts[y];
            y += 1;
            while y < img.height {
                if row_counts[y] >= min_row_px {
                    end = y;
                    total += row_counts[y];
                    y += 1;
                } else if y + 1 < img.height && row_counts[y + 1] >= min_row_px {
                    end = y + 1;
                    total += row_counts[y] + row_counts[y + 1];
                    y += 2;
                } else {
                    break;
                }
            }
            let bh = end - start + 1;
            if bh >= 5 && total >= 25 {
                bands.push((start, end, total));
            }
        } else {
            y += 1;
        }
    }

    if bands.is_empty() {
        // Fallback: still trim outer 4% border edges so card borders don't pollute OCR
        return (
            img.crop_subrect(
                x_scan_start,
                0,
                x_scan_end - x_scan_start,
                img.height,
            ),
            false,
        );
    }

    // Pick the primary title band: highest-density band among the top bands
    // (if the topmost band is already strong >= 45% of peak total, prefer topmost so tag pills below never win)
    let max_total = bands.iter().map(|b| b.2).max().unwrap_or(1);
    let chosen = bands
        .iter()
        .copied()
        .find(|b| b.2 * 100 >= max_total * 45)
        .unwrap_or(bands[0]);
    let (y0, y1, _) = chosen;
    let band_h = y1 - y0 + 1;

    // Horizontal column projection strictly within the chosen title row band
    let mut col_counts = vec![0usize; img.width];
    for (x, col_cnt) in col_counts
        .iter_mut()
        .enumerate()
        .take(x_scan_end)
        .skip(x_scan_start)
    {
        let mut cnt = 0usize;
        for row in y0..=y1 {
            let i = (row * img.width + x) * 4;
            if is_title_pixel(img.data[i], img.data[i + 1], img.data[i + 2]) {
                cnt += 1;
            }
        }
        *col_cnt = cnt;
    }

    // Ignore isolated 1px speckles when finding tight horizontal extent
    let mut x_min = x_scan_end;
    let mut x_max = x_scan_start;
    for (x, &cnt) in col_counts
        .iter()
        .enumerate()
        .take(x_scan_end)
        .skip(x_scan_start)
    {
        if cnt >= 2 {
            x_min = x_min.min(x);
            x_max = x_max.max(x);
        }
    }
    if x_min >= x_max || (x_max - x_min + 1) < 8 {
        return (
            img.crop_subrect(
                x_scan_start,
                0,
                x_scan_end - x_scan_start,
                img.height,
            ),
            false,
        );
    }

    let pad_y = (band_h / 3).max(4);
    let pad_x = (band_h / 2).max(10);
    let cx0 = x_min.saturating_sub(pad_x).max(x_scan_start);
    let cx1 = (x_max + 1 + pad_x).min(x_scan_end);
    let cy0 = y0.saturating_sub(pad_y);
    let cy1 = (y1 + 1 + pad_y).min(img.height);

    (img.crop_subrect(cx0, cy0, cx1 - cx0, cy1 - cy0), true)
}

/// Fast (~15us) pre-filter returning the adaptive title crop on pass (avoiding duplicate
/// `extract_adaptive_title_crop_ex` passes on matched silent probes).
/// A real augment card title crop always combines:
/// 1) A detected bright-white title text band (`found_title_band == true`),
/// 2) Dark card interior pixels behind the text (`dark_ratio >= 0.15`, rejecting bright snow/flashes),
/// 3) Non-saturated bright pixel ratio (`bright_ratio <= 0.72`).
fn extract_if_augment_title_crop(img: &BgraImage) -> Option<BgraImage> {
    if img.width < 24 || img.height < 12 || img.data.len() < img.width * img.height * 4 {
        return None;
    }
    let (cropped, found_band) = extract_adaptive_title_crop_ex(img);
    if !found_band {
        return None;
    }
    let margin_x = (img.width / 20).max(2);
    let x_end = img.width.saturating_sub(margin_x);
    if x_end <= margin_x + 12 {
        return None;
    }
    let mut total = 0usize;
    let mut dark = 0usize;
    let mut bright = 0usize;
    let mut y = 0usize;
    while y < img.height {
        let row_off = y * img.width * 4;
        let mut x = margin_x;
        while x < x_end {
            let i = row_off + x * 4;
            let b = img.data[i];
            let g = img.data[i + 1];
            let r = img.data[i + 2];
            total += 1;
            if r < 125 && g < 125 && b < 125 {
                dark += 1;
            }
            let min_c = r.min(g).min(b);
            let max_c = r.max(g).max(b);
            let diff = max_c - min_c;
            if (min_c >= 150 && diff <= 68) || (max_c >= 205 && min_c >= 130 && diff <= 85) {
                bright += 1;
            }
            x += 2;
        }
        y += 2;
    }
    if total == 0 {
        return None;
    }
    if dark * 100 >= total * 15 && bright * 100 <= total * 72 {
        Some(cropped)
    } else {
        None
    }
}

#[cfg(test)]
fn looks_like_augment_title_crop(img: &BgraImage) -> bool {
    extract_if_augment_title_crop(img).is_some()
}

/// Capture BOTH 3-choice and 4-choice augment title crops in a SINGLE GPU/GDI capture
/// (both layouts share the exact same 44px horizontal strip at y=418..462/1080),
/// returning `(raw_3, raw_4)` so signatures are computed strictly over inner card pixels
/// (excluding the 40.5% live 3D game background gaps outside the 3 cards).
fn capture_augment_title_strip(
    game_rect: ScreenRect,
) -> Result<(Vec<BgraImage>, Vec<BgraImage>), String> {
    let crops_3 = augment_crop_rects(game_rect);
    let crops_4 = augment_crop_rects_4(game_rect);
    let mut all = Vec::with_capacity(7);
    all.extend_from_slice(&crops_3);
    all.extend_from_slice(&crops_4);
    let (mut imgs, _) = capture_bgra_rects_batched_with_sig(&all)?;
    let raw_4 = imgs.split_off(3);
    Ok((imgs, raw_4))
}

/// Upgrade raw BGRA capture for WinRT OCR fallback / multi-line bonus body OCR:
/// - 2x bilinear upscale for sharp CJK strokes.
/// - Dark-to-light contrast inversion (bright white/colored game text -> crisp dark ink on pure white).
/// - White border padding (`20px` titles, `16px` bonus paragraphs) which WinRT OCR needs to avoid dropping edge chars.
#[cfg(any(windows, test))]
fn preprocess_bgra_for_winrt(img: &BgraImage, is_title: bool) -> (Vec<u8>, i32, i32) {
    let wu = img.width.max(1);
    let hu = img.height.max(1);
    let scale = if !is_title && hu >= 360 { 1usize } else { 2usize };
    let scaled_w = wu * scale;
    let scaled_h = hu * scale;
    let pad = if is_title { 20usize } else { 16usize };
    let out_w = scaled_w + pad * 2;
    let out_h = scaled_h + pad * 2;

    // Pure white opaque background (BGRA = 255, 255, 255, 255)
    let mut dst = vec![255u8; out_w * out_h * 4];
    if img.data.len() < wu * hu * 4 {
        return (dst, out_w as i32, out_h as i32);
    }

    if scale == 1 {
        for oy in 0..hu {
            let dy = oy + pad;
            let src_row = oy * wu * 4;
            let dst_row = dy * out_w * 4;
            for ox in 0..wu {
                let si = src_row + ox * 4;
                let max_c = img.data[si].max(img.data[si + 1]).max(img.data[si + 2]) as f32;
                let signal = (max_c - 48.0) * 1.35;
                let ink = (255.0 - signal).clamp(0.0, 255.0) as u8;
                let di = dst_row + (ox + pad) * 4;
                dst[di] = ink;
                dst[di + 1] = ink;
                dst[di + 2] = ink;
                dst[di + 3] = 255;
            }
        }
        return (dst, out_w as i32, out_h as i32);
    }

    for oy in 0..scaled_h {
        let fy = oy as f32 * 0.5;
        let y0 = (fy.floor() as usize).min(hu - 1);
        let y1 = (y0 + 1).min(hu - 1);
        let wy = fy - y0 as f32;
        let dy = oy + pad;

        for ox in 0..scaled_w {
            let fx = ox as f32 * 0.5;
            let x0 = (fx.floor() as usize).min(wu - 1);
            let x1 = (x0 + 1).min(wu - 1);
            let wx = fx - x0 as f32;

            let i00 = (y0 * wu + x0) * 4;
            let i10 = (y0 * wu + x1) * 4;
            let i01 = (y1 * wu + x0) * 4;
            let i11 = (y1 * wu + x1) * 4;

            let mut bgr = [0.0f32; 3];
            for (c, slot) in bgr.iter_mut().enumerate() {
                let top = img.data[i00 + c] as f32 * (1.0 - wx) + img.data[i10 + c] as f32 * wx;
                let bot = img.data[i01 + c] as f32 * (1.0 - wx) + img.data[i11 + c] as f32 * wx;
                *slot = top * (1.0 - wy) + bot * wy;
            }

            let ink = if is_title {
                // Isolate bright low-saturation white/cream title text against glowing card backgrounds
                let min_c = bgr[0].min(bgr[1]).min(bgr[2]);
                let max_c = bgr[0].max(bgr[1]).max(bgr[2]);
                let sat = max_c - min_c;
                let signal = if sat <= 80.0 {
                    (min_c - 75.0) * 1.65
                } else {
                    // Suppress highly saturated background glow
                    (min_c - 125.0) * 1.2
                };
                (255.0 - signal).clamp(0.0, 255.0) as u8
            } else {
                // Multi-line card body contains green/gold/orange colored keywords -> use max-channel brightness
                let max_c = bgr[0].max(bgr[1]).max(bgr[2]);
                let signal = (max_c - 48.0) * 1.35;
                (255.0 - signal).clamp(0.0, 255.0) as u8
            };

            let di = (dy * out_w + (ox + pad)) * 4;
            dst[di] = ink;
            dst[di + 1] = ink;
            dst[di + 2] = ink;
            dst[di + 3] = 255;
        }
    }

    (dst, out_w as i32, out_h as i32)
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn resolve_ocr_slots_n(
    raw_texts: Vec<String>,
    bonus_texts: &[String],
    hex_data: &HexDataSnapshot,
    hero_build: Option<&HexHeroBuildDetail>,
    owned_item_ids: &[u32],
    tactics: Option<&LiveTeamTactics>,
    special_rules: &[SpecialBuildRule],
    current_round: u8,
    big_data: &BigDataStageSnapshot,
    ddragon: &DDragonCatalog,
) -> Vec<OcrAugmentSlot> {
    resolve_ocr_slots_with_overrides(
        raw_texts,
        &[],
        bonus_texts,
        hex_data,
        hero_build,
        owned_item_ids,
        tactics,
        special_rules,
        current_round,
        big_data,
        ddragon,
    )
}

/// Resolve the display & scoring stage metric for an augment with strict hero-first fallback:
/// 1) Current hero × current round (`sample_count >= MIN_HERO_STAGE_SAMPLES`) -> `"hero_stage"`
/// 2) Current hero × all rounds (`sample_count >= MIN_HERO_ALL_SAMPLES`) -> `"hero_all"`
/// 3) Global all-champions × current round -> `"global_stage"`
fn resolve_effective_stage_metric(
    hero_stage_profile: Option<&AramkitHeroAugmentProfile>,
    global_stage: Option<&AugmentBigDataStages>,
    current_round: u8,
) -> (Option<StageAugmentMetric>, Option<&'static str>) {
    if let Some(hp) = hero_stage_profile {
        if let Some(m) = hp.qualified_metric_for_round(current_round) {
            return (Some(m.clone()), Some("hero_stage"));
        }
        if let Some(m) = hp.qualified_all_as_metric(current_round) {
            return (Some(m), Some("hero_all"));
        }
    }
    if let Some(m) = global_stage.and_then(|s| s.metric_for_round(current_round)) {
        return (Some(m.clone()), Some("global_stage"));
    }
    (None, None)
}

/// Dual-channel slot assembler supporting Channel 2 official icon template overrides for any slot
/// where primary text OCR missed or returned low confidence.
#[allow(clippy::too_many_arguments)]
pub fn resolve_ocr_slots_with_overrides(
    raw_texts: Vec<String>,
    icon_overrides: &[Option<(u32, f64)>],
    bonus_texts: &[String],
    hex_data: &HexDataSnapshot,
    hero_build: Option<&HexHeroBuildDetail>,
    owned_item_ids: &[u32],
    tactics: Option<&LiveTeamTactics>,
    special_rules: &[SpecialBuildRule],
    current_round: u8,
    big_data: &BigDataStageSnapshot,
    ddragon: &DDragonCatalog,
) -> Vec<OcrAugmentSlot> {
    let prematched = match_augment_texts(&raw_texts, &hex_data.catalog);
    resolve_ocr_slots_with_prematched(
        raw_texts,
        &prematched,
        icon_overrides,
        bonus_texts,
        hex_data,
        hero_build,
        owned_item_ids,
        tactics,
        special_rules,
        current_round,
        big_data,
        ddragon,
    )
}

fn merge_text_and_icon_matches<'a>(
    prematched: &[Option<(&'a AugmentCatalogItem, f64)>],
    icon_overrides: &[Option<(u32, f64)>],
    catalog: &'a HashMap<u32, AugmentCatalogItem>,
    n: usize,
) -> Vec<Option<(&'a AugmentCatalogItem, f64)>> {
    let mut matches: Vec<Option<(&AugmentCatalogItem, f64)>> = (0..n)
        .map(|i| {
            let text_m = prematched.get(i).copied().flatten();
            let icon_m = icon_overrides
                .get(i)
                .and_then(|o| *o)
                .and_then(|(id, sc)| catalog.get(&id).map(|item| (item, sc)));
            match (text_m, icon_m) {
                (Some((tm, tc)), Some((im, ic))) => {
                    if tc >= 0.85 || tm.id == im.id {
                        Some((tm, tc.max(ic)))
                    } else if ic > tc {
                        Some((im, ic))
                    } else {
                        Some((tm, tc))
                    }
                }
                (Some(tm), None) => Some(tm),
                (None, Some(im)) => Some(im),
                (None, None) => None,
            }
        })
        .collect();
    for i in 0..n {
        for j in (i + 1)..n {
            if let (Some((mi, ci)), Some((mj, cj))) = (matches[i], matches[j]) {
                if mi.id == mj.id {
                    if cj > ci {
                        matches[i] = None;
                    } else {
                        matches[j] = None;
                    }
                }
            }
        }
    }
    matches
}

#[allow(clippy::too_many_arguments)]
fn resolve_ocr_slots_with_prematched(
    raw_texts: Vec<String>,
    prematched: &[Option<(&AugmentCatalogItem, f64)>],
    icon_overrides: &[Option<(u32, f64)>],
    bonus_texts: &[String],
    hex_data: &HexDataSnapshot,
    hero_build: Option<&HexHeroBuildDetail>,
    owned_item_ids: &[u32],
    tactics: Option<&LiveTeamTactics>,
    special_rules: &[SpecialBuildRule],
    current_round: u8,
    big_data: &BigDataStageSnapshot,
    ddragon: &DDragonCatalog,
) -> Vec<OcrAugmentSlot> {
    let global_map: HashMap<u32, &HexAugmentRankRow> = hex_data
        .augments
        .iter()
        .map(|r| (r.augment_id, r))
        .collect();
    let hero_map: HashMap<u32, &HexHeroAugmentPick> = hero_build
        .map(|b| b.augments.iter().map(|a| (a.augment_id, a)).collect())
        .unwrap_or_default();

    let n = raw_texts.len();
    // Merge pre-matched text results with Channel 2 icon recovery whenever text missed or had low confidence
    // and deduplicate identical augment_ids (keep highest confidence only).
    let matches = merge_text_and_icon_matches(prematched, icon_overrides, &hex_data.catalog, n);

    let mut composite_scores: Vec<Option<f64>> = vec![None; n];
    let mut slots: Vec<OcrAugmentSlot> = raw_texts
        .into_iter()
        .enumerate()
        .map(|(idx, raw)| {
            if let Some((meta, conf)) = matches[idx] {
                let g = global_map.get(&meta.id).copied();
                let h = hero_map.get(&meta.id).copied();
                let bd = big_data.by_augment.get(&meta.id);
                let hero_bd = hero_build.and_then(|b| b.hero_augment_stages.get(&meta.id));
                let (cur_stage, stage_scope) =
                    resolve_effective_stage_metric(hero_bd, bd, current_round);
                let eval = tactics::evaluate_augment_with_tactics_with_hero(
                    meta,
                    h,
                    owned_item_ids,
                    tactics,
                    special_rules,
                    current_round,
                    bd,
                    hero_bd,
                    ddragon,
                );

                // Prefer hero-specific stage/all win rate (already sample-gated), then global stage WR (n>=1000),
                // and finally 101 global WR.
                let is_hero_scoped = matches!(stage_scope, Some("hero_stage" | "hero_all"));
                let effective_wr_opt = cur_stage
                    .as_ref()
                    .filter(|m| is_hero_scoped || m.sample_count >= 1000)
                    .map(|m| m.win_rate)
                    .or_else(|| g.map(|r| r.win_rate));
                let effective_wr = effective_wr_opt.unwrap_or(0.50);
                let wr_pts = (effective_wr - 0.50) * 100.0;
                let resolved_hero_grade = if is_hero_scoped {
                    cur_stage
                        .as_ref()
                        .map(|m| m.tier.as_str())
                        .filter(|s| !s.is_empty())
                        .or_else(|| h.map(|r| r.grade.as_str()))
                        .unwrap_or("")
                } else {
                    h.map(|r| r.grade.as_str()).unwrap_or("")
                };
                let hero_pts = match resolved_hero_grade {
                    "S" | "S+" => 7.0,
                    "A" => 3.5,
                    "B" => 1.0,
                    _ => 0.0,
                };
                let body_txt = bonus_texts.get(idx).map(|s| s.as_str()).unwrap_or("");
                let (eq_gold, base_gold, bonus_gold, bonus_note) = compute_augment_gold_value(
                    &meta.level,
                    effective_wr_opt,
                    eval.verdict,
                    &meta.tooltip,
                    body_txt,
                );
                // Mild composite tie-break boost when an encounter attaches an anvil / large bonus gold
                let bonus_pts = ((bonus_gold as f64) / 750.0).min(3.5);
                composite_scores[idx] = Some(wr_pts + hero_pts + eval.context_bonus + bonus_pts);

                OcrAugmentSlot {
                    slot_index: idx,
                    raw_text: raw,
                    matched: true,
                    match_confidence: conf,
                    augment_id: Some(meta.id),
                    name: Some(meta.name.clone()),
                    level: Some(meta.level.clone()),
                    level_zh: Some(meta.level_zh.clone()),
                    icon_url: Some(meta.icon_url.clone()),
                    tooltip: Some(meta.tooltip.clone()),
                    global_value_tier: g.map(|r| r.value_tier.clone()),
                    global_win_rate: g.map(|r| r.win_rate),
                    global_pick_rate: g.map(|r| r.pick_rate),
                    hero_rank: if is_hero_scoped {
                        cur_stage
                            .as_ref()
                            .map(|m| m.rank)
                            .filter(|&r| r > 0)
                            .or_else(|| h.map(|r| r.rank))
                    } else {
                        h.map(|r| r.rank)
                    },
                    hero_grade: if is_hero_scoped {
                        cur_stage
                            .as_ref()
                            .map(|m| m.tier.clone())
                            .filter(|s| !s.is_empty())
                            .or_else(|| h.map(|r| r.grade.clone()).filter(|s| !s.is_empty()))
                    } else {
                        h.map(|r| r.grade.clone()).filter(|s| !s.is_empty())
                    },
                    hero_pick_rate: if is_hero_scoped {
                        cur_stage
                            .as_ref()
                            .map(|m| m.pick_rate)
                            .filter(|&p| p > 0.0)
                            .or_else(|| h.map(|r| r.pick_rate))
                    } else {
                        h.map(|r| r.pick_rate)
                    },
                    verdict: eval.verdict.to_string(),
                    verdict_label: eval.verdict_label.to_string(),
                    is_best_pick: false,
                    stage_win_rate: cur_stage.as_ref().map(|m| m.win_rate),
                    stage_pick_rate: cur_stage.as_ref().map(|m| m.pick_rate),
                    stage_tier: cur_stage
                        .as_ref()
                        .map(|m| m.tier.clone())
                        .filter(|s| !s.is_empty()),
                    stage_sample_count: cur_stage.as_ref().map(|m| m.sample_count).unwrap_or(0),
                    stage_scope: stage_scope.map(ToOwned::to_owned),
                    synergy_reason: eval.reason,
                    special_build_hint: eval.special_build_hint,
                    equivalent_gold: eq_gold,
                    base_gold_value: base_gold,
                    bonus_gold_value: bonus_gold,
                    bonus_gold_note: bonus_note,
                    combo_partner_name: None,
                    combo_win_rate: None,
                    combo_sample_count: 0,
                    personal_games: 0,
                    personal_win_rate: None,
                }
            } else {
                OcrAugmentSlot {
                    slot_index: idx,
                    raw_text: raw.clone(),
                    matched: false,
                    match_confidence: 0.0,
                    augment_id: None,
                    name: None,
                    level: None,
                    level_zh: None,
                    icon_url: None,
                    tooltip: None,
                    global_value_tier: None,
                    global_win_rate: None,
                    global_pick_rate: None,
                    hero_rank: None,
                    hero_grade: None,
                    hero_pick_rate: None,
                    verdict: "neutral".to_string(),
                    verdict_label: String::new(),
                    is_best_pick: false,
                    stage_win_rate: None,
                    stage_pick_rate: None,
                    stage_tier: None,
                    stage_sample_count: 0,
                    stage_scope: None,
                    synergy_reason: if raw.trim().is_empty() {
                        "未检测到强化名称（请确认处于无边框模式且强化卡片已弹出）".to_string()
                    } else {
                        format!("未匹配名录（识别原文：{}）", raw.trim())
                    },
                    special_build_hint: None,
                    equivalent_gold: 0,
                    base_gold_value: 0,
                    bonus_gold_value: 0,
                    bonus_gold_note: None,
                    combo_partner_name: None,
                    combo_win_rate: None,
                    combo_sample_count: 0,
                    personal_games: 0,
                    personal_win_rate: None,
                }
            }
        })
        .collect();

    // Mark ★ 本局首选: filter out conflict & late_trap BEFORE ranking so traps never block valid best picks
    let total_matched = slots.iter().filter(|s| s.matched).count();
    let mut eligible: Vec<(usize, f64)> = composite_scores
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let v = (*s)?;
            if slots[i].verdict == "conflict" || slots[i].verdict == "late_trap" {
                None
            } else {
                Some((i, v))
            }
        })
        .collect();
    if total_matched >= 2 && !eligible.is_empty() {
        eligible.sort_by(|a, b| b.1.total_cmp(&a.1));
        if eligible.len() == 1 || (eligible[0].1 - eligible[1].1) >= 1.5 {
            slots[eligible[0].0].is_best_pick = true;
        }
    }

    slots
}

/// Convenience wrapper for 3-slot tests & callers.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn resolve_ocr_slots(
    raw_texts: [String; 3],
    hex_data: &HexDataSnapshot,
    hero_build: Option<&HexHeroBuildDetail>,
    owned_item_ids: &[u32],
    tactics: Option<&LiveTeamTactics>,
    special_rules: &[SpecialBuildRule],
    current_round: u8,
    big_data: &BigDataStageSnapshot,
    ddragon: &DDragonCatalog,
) -> Vec<OcrAugmentSlot> {
    resolve_ocr_slots_n(
        raw_texts.to_vec(),
        &[],
        hex_data,
        hero_build,
        owned_item_ids,
        tactics,
        special_rules,
        current_round,
        big_data,
        ddragon,
    )
}

/// Attach personal SQLite augment `(games, wins)` onto matched OCR slots (zero network).
pub fn apply_personal_augment_memory(
    slots: &mut [OcrAugmentSlot],
    personal_map: &HashMap<u32, (u32, u32)>,
) {
    if personal_map.is_empty() {
        return;
    }
    for slot in slots.iter_mut() {
        let Some(aid) = slot.augment_id.filter(|_| slot.matched) else {
            continue;
        };
        if let Some(&(games, wins)) = personal_map.get(&aid) {
            if games >= 5 {
                slot.personal_games = games;
                slot.personal_win_rate = Some((wins as f64) / (games as f64));
            }
        }
    }
}

/// Annotate candidate OCR slots with high-Elo dual-augment synergy combinations against already-picked
/// augments (`picked_augments` x `hero_build.augment_combos`), upgrading `is_best_pick` when a strong combo hits.
pub fn apply_dual_augment_combo_boost(
    slots: &mut [OcrAugmentSlot],
    picked_augments: &[u32],
    hero_build: Option<&HexHeroBuildDetail>,
    hex_data: &HexDataSnapshot,
) {
    if picked_augments.is_empty() {
        return;
    }
    let Some(build) = hero_build else {
        return;
    };
    if build.augment_combos.is_empty() {
        return;
    }

    let total_matched = slots.iter().filter(|s| s.matched).count();
    let mut best_combo_slot: Option<(usize, f64, u64)> = None;
    for (idx, slot) in slots.iter_mut().enumerate() {
        let Some(cand_id) = slot.augment_id.filter(|_| slot.matched) else {
            continue;
        };
        let mut best_for_slot: Option<(u32, f64, f64, u64)> = None;
        for &picked_id in picked_augments {
            if picked_id == cand_id {
                continue;
            }
            for combo in &build.augment_combos {
                let matched_pair = (combo.augment_ids[0] == cand_id && combo.augment_ids[1] == picked_id)
                    || (combo.augment_ids[1] == cand_id && combo.augment_ids[0] == picked_id);
                if !matched_pair || combo.sample_count < crate::sources::kiwi_guides::MIN_COMBO_SAMPLES {
                    continue;
                }
                let shrunk_wr =
                    crate::sources::kiwi_guides::shrunk_combo_win_rate(combo.win_rate, combo.sample_count);
                if shrunk_wr >= crate::sources::kiwi_guides::MIN_COMBO_SHRUNK_WR
                    && best_for_slot
                        .map(|(_, _, prev_shrunk, prev_n)| {
                            shrunk_wr > prev_shrunk
                                || ((shrunk_wr - prev_shrunk).abs() < 1e-6
                                    && combo.sample_count > prev_n)
                        })
                        .unwrap_or(true)
                {
                    best_for_slot = Some((picked_id, combo.win_rate, shrunk_wr, combo.sample_count));
                }
            }
        }
        if let Some((partner_id, wr, shrunk_wr, samples)) = best_for_slot {
            let partner_name = hex_data
                .catalog
                .get(&partner_id)
                .map(|m| m.name.clone())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| format!("#{partner_id}"));
            slot.combo_partner_name = Some(partner_name);
            slot.combo_win_rate = Some(wr);
            slot.combo_sample_count = samples;
            // Require both strong Empirical-Bayes shrunk win rate (>= 58%) AND genuine synergy lift
            // over this card's standalone win rate (+2.5%) so high-baseline champs don't false-trigger.
            let single_wr = slot.stage_win_rate.or(slot.global_win_rate);
            let has_synergy_lift = single_wr.map(|sw| wr >= sw + 0.025).unwrap_or(true);
            if shrunk_wr >= crate::sources::kiwi_guides::STRONG_COMBO_SHRUNK_WR
                && has_synergy_lift
                && slot.verdict != "late_trap"
            {
                slot.verdict = "strong".to_string();
                slot.verdict_label = "质变联动".to_string();
                if best_combo_slot
                    .map(|(_, prev_shrunk, prev_n)| {
                        shrunk_wr > prev_shrunk
                            || ((shrunk_wr - prev_shrunk).abs() < 1e-6 && samples > prev_n)
                    })
                    .unwrap_or(true)
                {
                    best_combo_slot = Some((idx, shrunk_wr, samples));
                }
            }
        }
    }

    if total_matched >= 2 {
        if let Some((winner_idx, winner_shrunk_wr, _)) = best_combo_slot {
            // Do not let a borderline combo override an overwhelmingly stronger S+ single card
            let best_other_single_wr = slots
                .iter()
                .enumerate()
                .filter(|(i, s)| *i != winner_idx && s.matched && s.verdict != "late_trap")
                .filter_map(|(_, s)| {
                    s.stage_win_rate
                        .filter(|_| s.stage_sample_count >= 100 || s.global_win_rate.is_none())
                        .or(s.global_win_rate)
                })
                .fold(0.0_f64, f64::max);
            if winner_shrunk_wr + 0.01 >= best_other_single_wr {
                slots[winner_idx].verdict_label = "质变联动 · 首选".to_string();
                for (i, s) in slots.iter_mut().enumerate() {
                    s.is_best_pick = i == winner_idx;
                }
            }
        }
    }
}

/// Deterministic state machine driving OCR-based auto-dismiss & reroll updates for the augment overlay.
/// - Requires >= 2 matched cards to initially confirm the augment modal is open.
/// - Once open (`has_seen_modal == true`), ANY >= 1 matched card keeps the overlay alive indefinitely
///   so hovering, tooltips, or rerolling a single card NEVER prematurely closes the helper.
/// - While Tab (scoreboard) is held, zero-match frames are ignored completely so checking enemy items
///   while hesitating NEVER dismisses the overlay.
/// - If a left-click inside the card selection area was detected recently, 2 consecutive zero-match
///   scans (~0.7s) close the overlay crisply right after picking.
/// - Different layout length: upgrades only when `next` has strictly more valid (>0) champion IDs.
pub fn merge_champ_select_cards(prev: &[i64], next: &[i64]) -> Vec<i64> {
    let prev_valid = prev.iter().filter(|&&id| id > 0).count();
    let next_valid = next.iter().filter(|&&id| id > 0).count();
    if next_valid == 0 {
        return prev.to_vec();
    }
    if prev.is_empty() {
        return next.to_vec();
    }
    if prev.len() == next.len() {
        let mut merged = prev.to_vec();
        let mut used: std::collections::HashSet<i64> =
            merged.iter().copied().filter(|&id| id > 0).collect();
        for (i, &cand) in next.iter().enumerate() {
            if cand > 0 && merged[i] <= 0 && used.insert(cand) {
                merged[i] = cand;
            }
        }
        return merged;
    }
    if next_valid > prev_valid {
        next.to_vec()
    } else {
        prev.to_vec()
    }
}

/// Perceptual-fingerprint pre-pick Champion Card OCR:
/// - Captures the union of 2-card & 3-card strips in a SINGLE DXGI/GDI capture on initial reveal.
/// - When `existing` is already a complete 2-card layout (`[A, B]`), probes ONLY the 3-card strip
///   for a delayed 3rd card, skipping ONNX/WinRT inference completely whenever the perceptual
///   `StripFingerprint` is similar (`is_similar_to`), and requires all 3 cards (`min_valid = 3`)
///   to upgrade so true 2-card layouts never flicker or misclassify.
pub fn run_champ_select_cards_ocr_with_fp(
    lobby_rect: ScreenRect,
    ddragon: &DDragonCatalog,
    existing: &[i64],
    prev_fp: Option<StripFingerprint>,
) -> (Vec<i64>, Option<StripFingerprint>) {
    let _prio_guard = BgThreadPriorityGuard::enter();
    if ddragon.champions.is_empty() {
        return (Vec::new(), prev_fp);
    }
    let match_texts = |texts: &[String], min_valid: usize| -> Vec<i64> {
        let mut ids = Vec::with_capacity(texts.len());
        let mut seen = std::collections::HashSet::new();
        for t in texts {
            if let Some((cid, _)) = match_champion_from_text(t, ddragon) {
                if seen.insert(cid) {
                    ids.push(cid);
                } else {
                    ids.push(0);
                }
            } else {
                ids.push(0);
            }
        }
        let valid_cnt = ids.iter().filter(|&&id| id > 0).count();
        if valid_cnt >= min_valid {
            ids
        } else {
            Vec::new()
        }
    };
    let resolve_layout = |norms: &[(f64, f64, f64, f64)], min_valid: usize| -> Vec<i64> {
        let rects = rects_from_norm(lobby_rect, norms);
        let Ok((texts, _engine)) = recognize_title_rects(&rects, true) else {
            return Vec::new();
        };
        match_texts(&texts, min_valid)
    };

    // Repair path: already locked onto a 3-card layout with a missing slot -> single capture 3-card
    if existing.len() == 3 && existing.iter().any(|&id| id <= 0) {
        return (resolve_layout(&CHAMP_CARD_CROP_NORM_3, 1), None);
    }

    // Delayed 3rd-card expansion watch: 2 complete cards already shown -> single-BitBlt probe 3-card strip,
    // short-circuit with 0ms OCR inference when perceptual StripFingerprint is unchanged.
    if existing.len() == 2 && existing.iter().all(|&id| id > 0) {
        let rects = rects_from_norm(lobby_rect, &CHAMP_CARD_CROP_NORM_3);
        let Ok((raw_imgs, _)) = capture_bgra_rects_batched_with_sig(&rects) else {
            return (Vec::new(), prev_fp);
        };
        let cur_fp = StripFingerprint::from_crops(&raw_imgs);
        if prev_fp.is_some_and(|pf| pf.is_similar_to(&cur_fp)) {
            return (Vec::new(), prev_fp);
        }
        let Ok((texts, _engine)) = recognize_captured_title_imgs(&raw_imgs, true) else {
            return (Vec::new(), Some(cur_fp));
        };
        return (match_texts(&texts, 3), Some(cur_fp));
    }

    // Initial reveal: capture the union strip of 2-card & 3-card title boxes in a SINGLE DXGI/GDI capture!
    let rects_2 = rects_from_norm(lobby_rect, &CHAMP_CARD_CROP_NORM_2);
    let rects_3 = rects_from_norm(lobby_rect, &CHAMP_CARD_CROP_NORM_3);
    let all_rects = rects_2.iter().chain(rects_3.iter());
    let min_x = all_rects.clone().map(|r| r.x).min().unwrap_or(0);
    let min_y = all_rects.clone().map(|r| r.y).min().unwrap_or(0);
    let max_x = all_rects
        .clone()
        .map(|r| r.x + r.width.max(1))
        .max()
        .unwrap_or(min_x + 1);
    let max_y = all_rects
        .map(|r| r.y + r.height.max(1))
        .max()
        .unwrap_or(min_y + 1);
    let union_rect = ScreenRect {
        x: min_x,
        y: min_y,
        width: (max_x - min_x).max(1),
        height: (max_y - min_y).max(1),
    };
    let Ok(strip) = capture_bgra_rect_raw(union_rect) else {
        return (Vec::new(), None);
    };
    let slice_rects = |rects: &[ScreenRect]| -> Vec<BgraImage> {
        rects
            .iter()
            .map(|r| {
                crop_bgra_subimage(
                    &strip,
                    (r.x - min_x).max(0) as usize,
                    (r.y - min_y).max(0) as usize,
                    r.width.max(1) as usize,
                    r.height.max(1) as usize,
                )
            })
            .collect()
    };

    // Fast path: 2-card layout (standard ARAM/KIWI reveal)
    let imgs_2 = slice_rects(&rects_2);
    let two = recognize_captured_title_imgs(&imgs_2, true)
        .map(|(texts, _)| match_texts(&texts, 2))
        .unwrap_or_default();
    if two.iter().filter(|&&id| id > 0).count() == 2 {
        return (two, None);
    }
    // Fallback: 3-card blessed layout sliced from the SAME already-captured frame (zero extra capture!)
    let imgs_3 = slice_rects(&rects_3);
    let three = recognize_captured_title_imgs(&imgs_3, true)
        .map(|(texts, _)| match_texts(&texts, 2))
        .unwrap_or_default();
    if three.iter().filter(|&&id| id > 0).count() >= 2 {
        return (three, None);
    }
    (two, None)
}

fn match_augment_texts<'a>(
    texts: &[String],
    catalog: &'a HashMap<u32, AugmentCatalogItem>,
) -> Vec<Option<(&'a AugmentCatalogItem, f64)>> {
    texts
        .iter()
        .map(|t| match_augment_from_text(t, catalog))
        .collect()
}

fn count_unique_matches(matches: &[Option<(&AugmentCatalogItem, f64)>]) -> usize {
    let mut ids = std::collections::HashSet::new();
    for (meta, _) in matches.iter().flatten() {
        ids.insert(meta.id);
    }
    ids.len()
}

/// Channel 2 official icon template recovery:
/// Only captures icon boxes for slots where primary text OCR missed or returned `< 0.85` confidence,
/// keeping zero-card idle probes and clean 3/3 PaddleOCR hits at 0ms extra overhead.
fn recover_weak_slots_with_icons(
    game_rect: ScreenRect,
    card_count: usize,
    chosen_texts: &[String],
    text_matches: &[Option<(&AugmentCatalogItem, f64)>],
    catalog: &HashMap<u32, AugmentCatalogItem>,
) -> Vec<Option<(u32, f64)>> {
    let mut overrides = vec![None; chosen_texts.len()];
    let icon_index = icon_match::global_index();
    if icon_index.groups.is_empty() {
        return overrides;
    }

    let matched_any = text_matches.iter().any(|m| m.is_some());
    if !matched_any {
        return overrides;
    }

    let icon_rects = augment_icon_crop_rects(game_rect, card_count);
    let mut weak_indices: Vec<usize> = Vec::new();
    let mut weak_rects: Vec<ScreenRect> = Vec::new();
    for (i, _) in chosen_texts.iter().enumerate() {
        let needs_check = match text_matches[i] {
            Some((_, conf)) => conf < 0.85,
            None => true,
        };
        if !needs_check {
            continue;
        }
        if let Some(&icon_rect) = icon_rects.get(i) {
            weak_indices.push(i);
            weak_rects.push(icon_rect);
        }
    }
    if weak_rects.is_empty() {
        return overrides;
    }

    // Batch all weak icon boxes into a SINGLE GPU/GDI capture instead of 1-4 separate captures
    let Ok((weak_imgs, _)) = capture_bgra_rects_batched_with_sig(&weak_rects) else {
        return overrides;
    };
    for (idx_pos, &slot_i) in weak_indices.iter().enumerate() {
        let Some(icon_img) = weak_imgs.get(idx_pos) else {
            continue;
        };
        let text = &chosen_texts[slot_i];
        match icon_index.match_bgra(icon_img) {
            icon_match::IconMatchOutcome::UniqueDirect {
                augment_id, score, ..
            } => {
                overrides[slot_i] = Some((augment_id, (score as f64 * 1000.0).round() / 1000.0));
            }
            icon_match::IconMatchOutcome::CandidatePool {
                augment_ids,
                top_score,
            } => {
                if let Some((meta, text_sim)) =
                    match_augment_from_text_in_subset(text, catalog, Some(&augment_ids), 0.34)
                {
                    let combined =
                        ((text_sim * 0.55 + top_score as f64 * 0.45) * 1000.0).round() / 1000.0;
                    overrides[slot_i] = Some((meta.id, combined.clamp(0.65, 0.99)));
                }
            }
            icon_match::IconMatchOutcome::NoMatch => {}
        }
    }
    overrides
}

/// Run synchronous GDI screen crop + dual-engine OCR (PaddleOCR v4 ONNX primary + WinRT fallback)
/// Compact perceptual inner-crop fingerprint (up to 4 cards × 8×4 coarse luma grid = 128 bytes)
/// sampled strictly inside each card's inner title box (excluding the 40.5% live 3D game background
/// outside the 3 cards). Tolerates prismatic card shimmer/glow while instantly catching card rerolls
/// or modal dismissal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StripFingerprint {
    pub card_count: u8,
    cells: [u8; 128],
    glyph_band: [u8; 128],
}

impl StripFingerprint {
    pub fn from_crops(crops: &[BgraImage]) -> Self {
        let count = crops.len().min(4);
        let mut cells = [0u8; 128];
        let mut glyph_band = [0u8; 128];
        for (slot_idx, img) in crops.iter().take(count).enumerate() {
            if img.width < 8 || img.height < 4 || img.data.len() < img.width * img.height * 4 {
                continue;
            }
            // Trim outer 6% horizontal & 10% vertical border margin to avoid card frame shimmer
            let mx = (img.width * 6 / 100).min(img.width / 4);
            let my = (img.height * 10 / 100).min(img.height / 4);
            let inner_w = img.width.saturating_sub(mx * 2).max(1);
            let inner_h = img.height.saturating_sub(my * 2).max(1);
            let base = slot_idx * 32;
            for gy in 0..4usize {
                let y0 = my + (gy * inner_h) / 4;
                let y1 = (my + ((gy + 1) * inner_h) / 4).max(y0 + 1).min(img.height);
                for gx in 0..8usize {
                    let x0 = mx + (gx * inner_w) / 8;
                    let x1 = (mx + ((gx + 1) * inner_w) / 8).max(x0 + 1).min(img.width);
                    let mut sum = 0u32;
                    let mut cnt = 0u32;
                    let mut y = y0;
                    while y < y1 {
                        let row_off = y * img.width * 4;
                        let mut x = x0;
                        while x < x1 {
                            let idx = row_off + x * 4;
                            let b = img.data[idx] as u32;
                            let g = img.data[idx + 1] as u32;
                            let r = img.data[idx + 2] as u32;
                            // Fast Rec.601 luma approximation
                            sum += (r * 77 + g * 150 + b * 29) >> 8;
                            cnt += 1;
                            x += 2;
                        }
                        y += 2;
                    }
                    cells[base + gy * 8 + gx] = sum.checked_div(cnt).unwrap_or(0) as u8;
                }
            }

            // High-resolution 16x2 glyph-band grid strictly over the centered title text rows
            // (`x = 10%..90%`, `y = 22%..82%`) so single-card 2-char / 4-char rerolls reliably
            // flip multiple cell deltas even when surrounding card backgrounds stay identical.
            let gx0 = (img.width * 10 / 100).min(img.width / 4);
            let gw = img.width.saturating_sub(gx0 * 2).max(1);
            let gy0 = (img.height * 22 / 100).min(img.height / 3);
            let gy1_end = (img.height * 82 / 100).max(gy0 + 2).min(img.height);
            let gh = gy1_end.saturating_sub(gy0).max(1);
            for gy in 0..2usize {
                let y0 = gy0 + (gy * gh) / 2;
                let y1 = (gy0 + ((gy + 1) * gh) / 2).max(y0 + 1).min(img.height);
                for gx in 0..16usize {
                    let x0 = gx0 + (gx * gw) / 16;
                    let x1 = (gx0 + ((gx + 1) * gw) / 16).max(x0 + 1).min(img.width);
                    let mut sum = 0u32;
                    let mut cnt = 0u32;
                    for y in y0..y1 {
                        let row_off = y * img.width * 4;
                        for x in x0..x1 {
                            let idx = row_off + x * 4;
                            let b = img.data[idx] as u32;
                            let g = img.data[idx + 1] as u32;
                            let r = img.data[idx + 2] as u32;
                            sum += (r * 77 + g * 150 + b * 29) >> 8;
                            cnt += 1;
                        }
                    }
                    glyph_band[base + gy * 16 + gx] = sum.checked_div(cnt).unwrap_or(0) as u8;
                }
            }
        }
        Self {
            card_count: count as u8,
            cells,
            glyph_band,
        }
    }

    pub fn is_similar_to(&self, other: &Self) -> bool {
        if self.card_count == 0 || self.card_count != other.card_count {
            return false;
        }
        let count = (self.card_count as usize).min(4);
        // Evaluate EACH card slot independently so a single-card reroll is never diluted by
        // 2-3 unchanged neighbor cards.
        for slot in 0..count {
            let base = slot * 32;
            let mut coarse_diff = 0u32;
            let mut coarse_outliers = 0u32;
            let mut band_diff = 0u32;
            let mut band_outliers = 0u32;
            for i in base..(base + 32) {
                let dc = self.cells[i].abs_diff(other.cells[i]) as u32;
                coarse_diff += dc;
                if dc > 14 {
                    coarse_outliers += 1;
                }
                let db = self.glyph_band[i].abs_diff(other.glyph_band[i]) as u32;
                band_diff += db;
                if db > 14 {
                    band_outliers += 1;
                }
            }
            if coarse_diff > 32 * 4
                || coarse_outliers > 1
                || band_diff > 32 * 5
                || band_outliers > 2
            {
                return false;
            }
        }
        true
    }

    pub fn to_u64_sig(&self) -> u64 {
        let mut hash: u64 = 0xcbf29ce484222325 ^ (self.card_count as u64);
        let n = (self.card_count as usize).min(4) * 32;
        for &c in &self.cells[..n] {
            // Coarse 4-bit quantization so slight glow jitter keeps the u64 sig stable
            hash ^= (c & 0xF0) as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        for &g in &self.glyph_band[..n] {
            hash ^= (g & 0xF0) as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        if hash == 0 { 1 } else { hash }
    }
}

/// Per-watcher cache of card-body bonus WinRT OCR text keyed by `(slot_index, matched_augment_id)`.
/// Eliminates redundant 2x-upscaled WinRT OCR & bonus captures while cards stay unchanged.
pub type BonusOcrCache = HashMap<(usize, u32), String>;

/// Controls how `run_native_augment_ocr_ex` handles frames with no visible augment title bands:
/// - `FullScan`: manual hotkey or initial scan before modal is seen; always runs full OCR and returns `Some(event)`.
/// - `SilentNone`: background silent auto-probe; skips OCR on non-card frames and returns `None` (invisible).
/// - `FastEmptyMiss`: active watcher after modal has been seen (`has_seen_modal == true`); skips PaddleOCR/4-card
///   ONNX completely on post-pick empty 3D frames (~15us prefilter) and returns `Some(empty_event)` so
///   `AugmentWatchTracker` records a miss and dismisses cleanly (NEVER returning `None` which means static-skip!).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyFrameMode {
    FullScan,
    SilentNone,
    FastEmptyMiss,
}

/// Performance-optimized augment OCR supporting:
/// 1) Single GPU/GDI unified capture for BOTH 3-card and 4-card title layouts,
/// 2) Perceptual inner-crop `StripFingerprint` static-frame skip (immune to 3D fountain/shimmer background),
/// 3) Zero-duplicate adaptive title pre-filter when `silent_probe == true`,
/// 4) Per-`(slot, augment_id)` bonus WinRT OCR cache so card bodies are OCR'd ONCE per unique card!
#[allow(clippy::too_many_arguments)]
pub fn run_native_augment_ocr_ex(
    game_rect: Option<ScreenRect>,
    hex_data: &HexDataSnapshot,
    hero_champion_id: i64,
    hero_build: Option<&HexHeroBuildDetail>,
    owned_item_ids: &[u32],
    tactics: Option<&LiveTeamTactics>,
    special_rules: &[SpecialBuildRule],
    current_round: u8,
    big_data: &BigDataStageSnapshot,
    ddragon: &DDragonCatalog,
    prev_fp: Option<StripFingerprint>,
    prev_strip_sig: Option<u64>,
    allow_skip_if_unchanged: bool,
    empty_mode: EmptyFrameMode,
    mut bonus_cache: Option<&mut BonusOcrCache>,
) -> (Option<OcrAugmentResultEvent>, Option<StripFingerprint>, Option<u64>) {
    let _prio_guard = BgThreadPriorityGuard::enter();
    let started = Instant::now();
    let enemy_summary = tactics.map(|t| format!("{}（{}）", t.enemy_summary, t.enemy_damage_hint));
    let self_archetype_label = tactics.map(|t| t.self_archetype_label.clone());
    let big_data_matches = big_data.high_matches;
    let default_source = if paddle::is_ready() {
        "paddle-onnx"
    } else {
        "winrt-ocr"
    };
    let silent_probe = empty_mode == EmptyFrameMode::SilentNone;
    let use_prefilter = matches!(
        empty_mode,
        EmptyFrameMode::SilentNone | EmptyFrameMode::FastEmptyMiss
    );

    let Some(rect) = game_rect else {
        if silent_probe {
            return (None, prev_fp, prev_strip_sig);
        }
        let empty = [String::new(), String::new(), String::new()];
        return (
            Some(OcrAugmentResultEvent {
                timestamp_ms: now_ms(),
                elapsed_ms: started.elapsed().as_millis() as u64,
                source: default_source.to_string(),
                window_found: false,
                hero_champion_id,
                current_round,
                big_data_matches,
                enemy_summary,
                self_archetype_label,
                error: Some("未找到英雄联盟游戏窗口（RiotWindowClass）".to_string()),
                card_count: 3,
                slots: empty_ocr_slots(&empty),
            }),
            prev_fp,
            prev_strip_sig,
        );
    };

    let (raw_3, raw_4) = match capture_augment_title_strip(rect) {
        Ok(v) => v,
        Err(err) => {
            if silent_probe {
                return (None, prev_fp, prev_strip_sig);
            }
            let empty = [String::new(), String::new(), String::new()];
            return (
                Some(OcrAugmentResultEvent {
                    timestamp_ms: now_ms(),
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    source: default_source.to_string(),
                    window_found: true,
                    hero_champion_id,
                    current_round,
                    big_data_matches,
                    enemy_summary,
                    self_archetype_label,
                    error: Some(err),
                    card_count: 3,
                    slots: empty_ocr_slots(&empty),
                }),
                prev_fp,
                prev_strip_sig,
            );
        }
    };

    let fp_3 = StripFingerprint::from_crops(&raw_3);
    let fp_4 = StripFingerprint::from_crops(&raw_4);

    // Check perceptual fingerprint strictly matching the active layout's inner card boxes
    if allow_skip_if_unchanged {
        if let Some(pf) = prev_fp {
            let cur_active = if pf.card_count == 4 { fp_4 } else { fp_3 };
            if pf.is_similar_to(&cur_active) {
                return (None, Some(pf), Some(pf.to_u64_sig()));
            }
        } else if prev_strip_sig == Some(fp_3.to_u64_sig()) {
            return (None, Some(fp_3), Some(fp_3.to_u64_sig()));
        }
    }

    let (texts_3, matches_3, engine_source, hits_3, try_4_card, prepared_4_opt) = if use_prefilter {
        let prep_3: Vec<Option<BgraImage>> =
            raw_3.iter().map(extract_if_augment_title_crop).collect();
        let card_like_3 = prep_3.iter().filter(|o| o.is_some()).count();
        let prep_4: Vec<Option<BgraImage>> =
            raw_4.iter().map(extract_if_augment_title_crop).collect();
        let card_like_4 = prep_4.iter().filter(|o| o.is_some()).count();
        if card_like_3 < 2 && card_like_4 < 2 {
            if silent_probe {
                return (None, Some(fp_3), Some(fp_3.to_u64_sig()));
            }
            // FastEmptyMiss: 0 ONNX inferences on post-pick 3D frames, while explicitly returning
            // an empty event so the active watcher increments consecutive_misses and dismisses!
            let empty = [String::new(), String::new(), String::new()];
            return (
                Some(OcrAugmentResultEvent {
                    timestamp_ms: now_ms(),
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    source: default_source.to_string(),
                    window_found: true,
                    hero_champion_id,
                    current_round,
                    big_data_matches,
                    enemy_summary,
                    self_archetype_label,
                    error: None,
                    card_count: 3,
                    slots: empty_ocr_slots(&empty),
                }),
                Some(fp_3),
                Some(fp_3.to_u64_sig()),
            );
        }
        let (t3, m3, eng, h3) = if card_like_3 >= 2 {
            let prepared_imgs: Vec<BgraImage> = prep_3
                .iter()
                .enumerate()
                .map(|(i, o)| o.clone().unwrap_or_else(|| raw_3[i].clone()))
                .collect();
            let found_bands: Vec<bool> = prep_3.iter().map(|o| o.is_some()).collect();
            match recognize_prepared_title_imgs(&raw_3, &prepared_imgs, &found_bands) {
                Ok((t, e)) => {
                    let m = match_augment_texts(&t, &hex_data.catalog);
                    let h = count_unique_matches(&m);
                    (t, m, e, h)
                }
                Err(err) => {
                    if silent_probe {
                        return (None, Some(fp_3), Some(fp_3.to_u64_sig()));
                    }
                    let empty = [String::new(), String::new(), String::new()];
                    return (
                        Some(OcrAugmentResultEvent {
                            timestamp_ms: now_ms(),
                            elapsed_ms: started.elapsed().as_millis() as u64,
                            source: default_source.to_string(),
                            window_found: true,
                            hero_champion_id,
                            current_round,
                            big_data_matches,
                            enemy_summary,
                            self_archetype_label,
                            error: Some(err),
                            card_count: 3,
                            slots: empty_ocr_slots(&empty),
                        }),
                        Some(fp_3),
                        Some(fp_3.to_u64_sig()),
                    );
                }
            }
        } else {
            (vec![String::new(); 3], vec![None; 3], default_source, 0)
        };
        // Gate 4-card probe strictly: never waste 4-8 ONNX inferences when 2+ cards already matched 3-card layout!
        let should_try_4 = h3 < 2 && card_like_4 >= 2;
        (t3, m3, eng, h3, should_try_4, Some(prep_4))
    } else {
        let (t3, eng) = match recognize_captured_title_imgs(&raw_3, true) {
            Ok(v) => v,
            Err(err) => {
                let empty = [String::new(), String::new(), String::new()];
                return (
                    Some(OcrAugmentResultEvent {
                        timestamp_ms: now_ms(),
                        elapsed_ms: started.elapsed().as_millis() as u64,
                        source: default_source.to_string(),
                        window_found: true,
                        hero_champion_id,
                        current_round,
                        big_data_matches,
                        enemy_summary,
                        self_archetype_label,
                        error: Some(err),
                        card_count: 3,
                        slots: empty_ocr_slots(&empty),
                    }),
                    Some(fp_3),
                    Some(fp_3.to_u64_sig()),
                );
            }
        };
        let m3 = match_augment_texts(&t3, &hex_data.catalog);
        let h3 = count_unique_matches(&m3);
        // Gate 4-card probe strictly: only probe 4-card when 3-card matched < 2 cards!
        (t3, m3, eng, h3, h3 < 2, None)
    };

    // Probe 4-choice layout from the SAME already-captured strip only when 3-card matched < 2 cards
    let (chosen_texts, chosen_matches, card_count) = if try_4_card {
        let res_4 = if let Some(ref prep_4) = prepared_4_opt {
            let prepared_imgs: Vec<BgraImage> = prep_4
                .iter()
                .enumerate()
                .map(|(i, o)| o.clone().unwrap_or_else(|| raw_4[i].clone()))
                .collect();
            let found_bands: Vec<bool> = prep_4.iter().map(|o| o.is_some()).collect();
            recognize_prepared_title_imgs(&raw_4, &prepared_imgs, &found_bands)
        } else {
            recognize_captured_title_imgs(&raw_4, true)
        };
        if let Ok((texts_4, _)) = res_4 {
            let matches_4 = match_augment_texts(&texts_4, &hex_data.catalog);
            let hits_4 = count_unique_matches(&matches_4);
            if hits_4 >= 3 && hits_4 > hits_3 {
                (texts_4, matches_4, 4usize)
            } else {
                (texts_3, matches_3, 3usize)
            }
        } else {
            (texts_3, matches_3, 3usize)
        }
    } else {
        (texts_3, matches_3, 3usize)
    };

    let active_fp = if card_count == 4 { fp_4 } else { fp_3 };
    let active_sig = active_fp.to_u64_sig();

    // Channel 2: Official large_Icon template recovery for any missed or low-confidence slot (batched single capture)
    let icon_overrides = recover_weak_slots_with_icons(
        rect,
        card_count,
        &chosen_texts,
        &chosen_matches,
        &hex_data.catalog,
    );
    let icon_recovered_any = icon_overrides.iter().any(|o| o.is_some());

    let merged_matches = merge_text_and_icon_matches(
        &chosen_matches,
        &icon_overrides,
        &hex_data.catalog,
        chosen_texts.len(),
    );
    let slot_matched_ids: Vec<Option<u32>> = merged_matches
        .iter()
        .map(|m| m.map(|(meta, _)| meta.id))
        .collect();
    let effective_hits = slot_matched_ids.iter().filter(|id| id.is_some()).count();

    if silent_probe && effective_hits < 2 {
        return (None, Some(active_fp), Some(active_sig));
    }

    // Secondary bonus-zone WinRT OCR: ONLY capture & OCR slots whose `(slot_idx, augment_id)` is NOT
    // already cached in `bonus_cache` (eliminating 100% of repeat bonus WinRT OCR during watcher ticks!).
    let bonus_texts = if effective_hits >= 2 {
        let bonus_rects = augment_bonus_crop_rects(rect, card_count);
        let mut texts = vec![String::new(); bonus_rects.len()];
        let mut uncached_slots: Vec<usize> = Vec::new();
        let mut uncached_rects: Vec<ScreenRect> = Vec::new();

        for (i, &brect) in bonus_rects.iter().enumerate() {
            if let (Some(cache), Some(aug_id)) = (
                bonus_cache.as_deref(),
                slot_matched_ids.get(i).copied().flatten(),
            ) {
                if let Some(cached_txt) = cache.get(&(i, aug_id)) {
                    texts[i] = cached_txt.clone();
                    continue;
                }
            }
            uncached_slots.push(i);
            uncached_rects.push(brect);
        }

        if !uncached_rects.is_empty() {
            if let Ok(ocr_out) = recognize_bonus_rects_winrt(&uncached_rects) {
                for (pos, &slot_idx) in uncached_slots.iter().enumerate() {
                    if let Some(txt) = ocr_out.get(pos) {
                        texts[slot_idx] = txt.clone();
                        if let (Some(cache), Some(aug_id)) = (
                            bonus_cache.as_deref_mut(),
                            slot_matched_ids.get(slot_idx).copied().flatten(),
                        ) {
                            if !txt.trim().is_empty() {
                                cache.insert((slot_idx, aug_id), txt.clone());
                            }
                        }
                    }
                }
            }
        }
        texts
    } else {
        Vec::new()
    };

    let source_label = if icon_recovered_any {
        format!("{engine_source}+icon")
    } else {
        engine_source.to_string()
    };

    (
        Some(OcrAugmentResultEvent {
            timestamp_ms: now_ms(),
            elapsed_ms: started.elapsed().as_millis() as u64,
            source: source_label,
            window_found: true,
            hero_champion_id,
            current_round,
            big_data_matches,
            enemy_summary,
            self_archetype_label,
            error: None,
            card_count: card_count as u8,
            slots: resolve_ocr_slots_with_prematched(
                chosen_texts,
                &chosen_matches,
                &icon_overrides,
                &bonus_texts,
                hex_data,
                hero_build,
                owned_item_ids,
                tactics,
                special_rules,
                current_round,
                big_data,
                ddragon,
            ),
        }),
        Some(active_fp),
        Some(active_sig),
    )
}

/// Capture raw 1x BGRA pixels via hardware DXGI Desktop Duplication (zero DWM readback stalls),
/// automatically falling back to Win32 GDI `BitBlt` on unsupported states (multi-monitor span, UAC, RDP).
#[cfg(windows)]
fn capture_bgra_rect_raw(rect: ScreenRect) -> Result<BgraImage, String> {
    if let Ok(img) = dxgi_capture::capture_rect(rect) {
        return Ok(img);
    }
    capture_bgra_rect_raw_gdi(rect)
}

/// Fallback Win32 GDI `BitBlt` capture (zero temp files, zero memory reading).
#[cfg(windows)]
fn capture_bgra_rect_raw_gdi(rect: ScreenRect) -> Result<BgraImage, String> {
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
        SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
    };

    let w = rect.width.max(1);
    let h = rect.height.max(1);

    unsafe {
        let screen_dc = GetDC(std::ptr::null_mut());
        if screen_dc.is_null() {
            return Err("GetDC(0) 失败".to_string());
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_null() {
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            return Err("CreateCompatibleDC 失败".to_string());
        }

        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h; // top-down DIB
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbm = CreateDIBSection(
            mem_dc,
            &bmi,
            DIB_RGB_COLORS,
            &mut bits_ptr,
            std::ptr::null_mut(),
            0,
        );
        if hbm.is_null() || bits_ptr.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            return Err("CreateDIBSection 失败".to_string());
        }

        let old_obj = SelectObject(mem_dc, hbm as _);
        let blt_ok = BitBlt(mem_dc, 0, 0, w, h, screen_dc, rect.x, rect.y, SRCCOPY);
        let byte_len = (w as usize) * (h as usize) * 4;
        let mut src = vec![0u8; byte_len];
        if blt_ok != 0 {
            std::ptr::copy_nonoverlapping(bits_ptr as *const u8, src.as_mut_ptr(), byte_len);
        }

        SelectObject(mem_dc, old_obj);
        DeleteObject(hbm as _);
        DeleteDC(mem_dc);
        ReleaseDC(std::ptr::null_mut(), screen_dc);

        if blt_ok == 0 {
            return Err("BitBlt 截屏失败".to_string());
        }

        Ok(BgraImage {
            width: w as usize,
            height: h as usize,
            data: src,
        })
    }
}

#[cfg(not(windows))]
fn capture_bgra_rect_raw(_rect: ScreenRect) -> Result<BgraImage, String> {
    Err("GDI 截屏仅支持 Windows 平台".to_string())
}

/// Temporarily lower the current worker thread priority to `BELOW_NORMAL` AND enable Windows 11
/// EcoQoS (`THREAD_POWER_THROTTLING_EXECUTION_SPEED`) so background OCR / ONNX / SQLite work is
/// scheduled onto E-Cores (on hybrid CPUs like i7-12700K) and never preempts the LoL game thread.
#[cfg(windows)]
pub struct BgThreadPriorityGuard {
    prev_priority: i32,
    changed: bool,
    eco_qos_set: bool,
}

#[cfg(windows)]
impl BgThreadPriorityGuard {
    pub fn enter() -> Self {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, GetThreadPriority, SetThreadInformation, SetThreadPriority,
            ThreadPowerThrottling, THREAD_POWER_THROTTLING_CURRENT_VERSION,
            THREAD_POWER_THROTTLING_EXECUTION_SPEED, THREAD_POWER_THROTTLING_STATE,
            THREAD_PRIORITY_BELOW_NORMAL,
        };
        const THREAD_PRIORITY_ERROR_RETURN: i32 = i32::MAX;
        unsafe {
            let thread = GetCurrentThread();
            let prev = GetThreadPriority(thread);
            let changed = if prev != THREAD_PRIORITY_ERROR_RETURN && prev > THREAD_PRIORITY_BELOW_NORMAL {
                SetThreadPriority(thread, THREAD_PRIORITY_BELOW_NORMAL) != 0
            } else {
                false
            };
            let state = THREAD_POWER_THROTTLING_STATE {
                Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
                StateMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
            };
            let eco_qos_set = SetThreadInformation(
                thread,
                ThreadPowerThrottling,
                (&state as *const THREAD_POWER_THROTTLING_STATE).cast(),
                std::mem::size_of::<THREAD_POWER_THROTTLING_STATE>() as u32,
            ) != 0;
            Self {
                prev_priority: prev,
                changed,
                eco_qos_set,
            }
        }
    }
}

#[cfg(windows)]
impl Drop for BgThreadPriorityGuard {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadInformation, SetThreadPriority, ThreadPowerThrottling,
            THREAD_POWER_THROTTLING_CURRENT_VERSION, THREAD_POWER_THROTTLING_EXECUTION_SPEED,
            THREAD_POWER_THROTTLING_STATE,
        };
        unsafe {
            let thread = GetCurrentThread();
            if self.eco_qos_set {
                let state = THREAD_POWER_THROTTLING_STATE {
                    Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
                    ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
                    StateMask: 0,
                };
                let _ = SetThreadInformation(
                    thread,
                    ThreadPowerThrottling,
                    (&state as *const THREAD_POWER_THROTTLING_STATE).cast(),
                    std::mem::size_of::<THREAD_POWER_THROTTLING_STATE>() as u32,
                );
            }
            if self.changed {
                let _ = SetThreadPriority(thread, self.prev_priority);
            }
        }
    }
}

#[cfg(not(windows))]
pub struct BgThreadPriorityGuard;
#[cfg(not(windows))]
impl BgThreadPriorityGuard {
    pub fn enter() -> Self {
        Self
    }
}

/// Fast 64-bit FNV-1a sampled pixel hash (stride 8px, non-zero) for static-frame skip during delayed card probes.
fn compute_strip_sample_hash(img: &BgraImage) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    let step_y = (img.height / 12).max(1);
    let step_x = 8usize;
    let mut y = 0usize;
    while y < img.height {
        let row_off = y * img.width * 4;
        let mut x = 0usize;
        while x < img.width {
            let idx = row_off + x * 4;
            if idx + 2 < img.data.len() {
                // Quantize low 3 bits to ignore sub-pixel DWM dithering noise while catching any card pop-in
                let b = img.data[idx] & 0xF8;
                let g = img.data[idx + 1] & 0xF8;
                let r = img.data[idx + 2] & 0xF8;
                hash ^= ((r as u64) << 16) | ((g as u64) << 8) | (b as u64);
                hash = hash.wrapping_mul(0x100000001b3);
            }
            x += step_x;
        }
        y += step_y;
    }
    if hash == 0 {
        1
    } else {
        hash
    }
}

fn crop_bgra_subimage(src: &BgraImage, offset_x: usize, offset_y: usize, w: usize, h: usize) -> BgraImage {
    let cw = w.min(src.width.saturating_sub(offset_x)).max(1);
    let ch = h.min(src.height.saturating_sub(offset_y)).max(1);
    let mut out = vec![0u8; cw * ch * 4];
    for row in 0..ch {
        let src_start = ((offset_y + row) * src.width + offset_x) * 4;
        let src_end = src_start + cw * 4;
        let dst_start = row * cw * 4;
        if src_end <= src.data.len() {
            out[dst_start..dst_start + cw * 4].copy_from_slice(&src.data[src_start..src_end]);
        }
    }
    BgraImage {
        width: cw,
        height: ch,
        data: out,
    }
}

/// Capture multiple sibling card rects with a SINGLE GDI `BitBlt` over their union bounding box
/// (reducing DWM surface syncs from N to 1 and eliminating cross-frame tear during animations),
/// returning cropped sub-images plus a fast strip pixel signature.
fn capture_bgra_rects_batched_with_sig(rects: &[ScreenRect]) -> Result<(Vec<BgraImage>, u64), String> {
    if rects.is_empty() {
        return Ok((Vec::new(), 1));
    }
    if rects.len() == 1 {
        let img = capture_bgra_rect_raw(rects[0])?;
        let sig = compute_strip_sample_hash(&img);
        return Ok((vec![img], sig));
    }
    let min_x = rects.iter().map(|r| r.x).min().unwrap_or(0);
    let min_y = rects.iter().map(|r| r.y).min().unwrap_or(0);
    let max_x = rects.iter().map(|r| r.x + r.width.max(1)).max().unwrap_or(min_x + 1);
    let max_y = rects.iter().map(|r| r.y + r.height.max(1)).max().unwrap_or(min_y + 1);
    let union_w = (max_x - min_x).max(1);
    let union_h = (max_y - min_y).max(1);
    let sum_area: i64 = rects
        .iter()
        .map(|r| (r.width.max(1) as i64) * (r.height.max(1) as i64))
        .sum();
    let union_area = (union_w as i64) * (union_h as i64);

    // Horizontal card strips have union_area <= ~2.5x sum_area -> single BitBlt wins decisively
    if union_area <= sum_area.saturating_mul(4) {
        let union_rect = ScreenRect {
            x: min_x,
            y: min_y,
            width: union_w,
            height: union_h,
        };
        let strip = capture_bgra_rect_raw(union_rect)?;
        let sig = compute_strip_sample_hash(&strip);
        let subs = rects
            .iter()
            .map(|r| {
                crop_bgra_subimage(
                    &strip,
                    (r.x - min_x).max(0) as usize,
                    (r.y - min_y).max(0) as usize,
                    r.width.max(1) as usize,
                    r.height.max(1) as usize,
                )
            })
            .collect();
        return Ok((subs, sig));
    }

    let mut imgs = Vec::with_capacity(rects.len());
    let mut combined_sig: u64 = 0xcbf29ce484222325;
    for &r in rects {
        let img = capture_bgra_rect_raw(r)?;
        combined_sig ^= compute_strip_sample_hash(&img);
        combined_sig = combined_sig.wrapping_mul(0x100000001b3);
        imgs.push(img);
    }
    Ok((imgs, if combined_sig == 0 { 1 } else { combined_sig }))
}

/// Dual-engine single-line title recognizer:
/// - When PaddleOCR v4 ONNX is ready: captures 1x BGRA -> adaptive white-text bbox -> parallel ONNX
///   batch inference (~30ms for 3 cards), with a raw-crop retry if any single card returned low confidence.
/// - While model is downloading or offline: automatically falls back to contrast-inverted WinRT OCR.
fn recognize_title_rects(
    rects: &[ScreenRect],
    adaptive_crop: bool,
) -> Result<(Vec<String>, &'static str), String> {
    let (raw_imgs, _) = capture_bgra_rects_batched_with_sig(rects)?;
    recognize_captured_title_imgs(&raw_imgs, adaptive_crop)
}

fn recognize_captured_title_imgs(
    raw_imgs: &[BgraImage],
    adaptive_crop: bool,
) -> Result<(Vec<String>, &'static str), String> {
    let _prio_guard = BgThreadPriorityGuard::enter();

    let (prepared, found_bands): (Vec<BgraImage>, Vec<bool>) = if adaptive_crop {
        raw_imgs
            .iter()
            .map(extract_adaptive_title_crop_ex)
            .unzip()
    } else {
        (raw_imgs.to_vec(), vec![false; raw_imgs.len()])
    };

    recognize_prepared_title_imgs(raw_imgs, &prepared, &found_bands)
}

fn recognize_prepared_title_imgs(
    raw_imgs: &[BgraImage],
    prepared: &[BgraImage],
    found_bands: &[bool],
) -> Result<(Vec<String>, &'static str), String> {
    let _prio_guard = BgThreadPriorityGuard::enter();

    if let Some(engine) = paddle::global_engine() {
        let batch = engine.recognize_bgra_batch_arc(prepared);
        let mut texts = Vec::with_capacity(batch.len());
        for (i, (txt, conf)) in batch.into_iter().enumerate() {
            // Only retry on raw_imgs[i] when adaptive_crop actually cropped a sub-band;
            // if no bright title band existed, prepared[i] is already the full-height crop (avoid 2x wasted ONNX!).
            if found_bands.get(i).copied().unwrap_or(false) && (txt.is_empty() || conf < 0.65) {
                if let Ok((retry_txt, retry_conf)) = engine.recognize_bgra(&raw_imgs[i]) {
                    if !retry_txt.is_empty() && retry_conf > conf {
                        texts.push(retry_txt);
                        continue;
                    }
                }
            }
            texts.push(txt);
        }
        return Ok((texts, "paddle-onnx"));
    }

    let texts = recognize_bgra_slice_winrt(prepared, true)?;
    Ok((texts, "winrt-ocr"))
}

/// Multi-line bonus body text recognizer (uses luminance-inverted WinRT OCR with white border padding
/// so colored green/gold/orange keywords like "获得 500金币" stay crisp across multiple lines).
fn recognize_bonus_rects_winrt(rects: &[ScreenRect]) -> Result<Vec<String>, String> {
    let _prio_guard = BgThreadPriorityGuard::enter();
    let (imgs, _) = capture_bgra_rects_batched_with_sig(rects)?;
    recognize_bgra_slice_winrt(&imgs, false)
}

#[cfg(windows)]
fn recognize_bgra_slice_winrt_on_thread(
    engine: &windows::Media::Ocr::OcrEngine,
    imgs: &[BgraImage],
    is_title: bool,
) -> Result<Vec<String>, String> {
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Security::Cryptography::CryptographicBuffer;

    let mut out = Vec::with_capacity(imgs.len());
    for img in imgs {
        let (bgra, w, h) = preprocess_bgra_for_winrt(img, is_title);
        let ibuf = CryptographicBuffer::CreateFromByteArray(&bgra)
            .map_err(|e| format!("CreateFromByteArray 失败: {e}"))?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
            &ibuf,
            BitmapPixelFormat::Bgra8,
            w,
            h,
        )
        .map_err(|e| format!("SoftwareBitmap 创建失败: {e}"))?;

        let result = engine
            .RecognizeAsync(&bitmap)
            .map_err(|e| format!("RecognizeAsync 启动失败: {e}"))?
            .join()
            .map_err(|e| format!("RecognizeAsync 等待失败: {e}"))?;

        // Preserve WinRT OCR line boundaries ("\n") so title lines stay separated from any
        // lower tag pills or multi-line card descriptions; fall back to flat Text() if needed.
        let text = result
            .Lines()
            .ok()
            .map(|lines| {
                let mut parts: Vec<String> = Vec::new();
                for line in lines {
                    if let Ok(t) = line.Text() {
                        let s = t.to_string_lossy().trim().to_string();
                        if !s.is_empty() {
                            parts.push(s);
                        }
                    }
                }
                parts.join("\n")
            })
            .filter(|s| !s.is_empty())
            .or_else(|| {
                result
                    .Text()
                    .ok()
                    .map(|h| h.to_string_lossy().trim().to_string())
            })
            .unwrap_or_default();
        out.push(text);
    }

    Ok(out)
}

#[cfg(windows)]
struct WinRtOcrJob {
    imgs: Vec<BgraImage>,
    is_title: bool,
    reply: std::sync::mpsc::Sender<Result<Vec<String>, String>>,
}

#[cfg(windows)]
struct WinRtOcrWorker {
    tx: std::sync::mpsc::Sender<WinRtOcrJob>,
}

#[cfg(windows)]
fn winrt_ocr_worker() -> &'static WinRtOcrWorker {
    use std::sync::OnceLock;
    use windows::core::HSTRING;
    use windows::Globalization::Language;
    use windows::Media::Ocr::OcrEngine;

    static WORKER: OnceLock<WinRtOcrWorker> = OnceLock::new();
    WORKER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<WinRtOcrJob>();
        let _ = std::thread::Builder::new()
            .name("leaguekit-winrt-ocr".to_string())
            .spawn(move || {
                // Permanently pin WinRT OCR worker to BELOW_NORMAL + EcoQoS so language-model
                // loading & recognition stay off game P-Cores and initialize ONCE across all calls.
                let _prio_guard = BgThreadPriorityGuard::enter();
                let mut cached_engine: Option<OcrEngine> = None;
                while let Ok(job) = rx.recv() {
                    let engine_res: Result<&OcrEngine, String> = if let Some(ref eng) = cached_engine {
                        Ok(eng)
                    } else {
                        match Language::CreateLanguage(&HSTRING::from("zh-Hans-CN"))
                            .ok()
                            .and_then(|lang| OcrEngine::TryCreateFromLanguage(&lang).ok())
                            .or_else(|| OcrEngine::TryCreateFromUserProfileLanguages().ok())
                        {
                            Some(created) => {
                                cached_engine = Some(created);
                                Ok(cached_engine.as_ref().expect("just set"))
                            }
                            None => Err(
                                "Windows.Media.Ocr 引擎初始化失败（请确认系统已安装中文语言包）"
                                    .to_string(),
                            ),
                        }
                    };
                    let res = match engine_res {
                        Ok(engine) => {
                            recognize_bgra_slice_winrt_on_thread(engine, &job.imgs, job.is_title)
                        }
                        Err(e) => Err(e),
                    };
                    let _ = job.reply.send(res);
                }
            });
        WinRtOcrWorker { tx }
    })
}

#[cfg(windows)]
fn recognize_bgra_slice_winrt(imgs: &[BgraImage], is_title: bool) -> Result<Vec<String>, String> {
    if imgs.is_empty() {
        return Ok(Vec::new());
    }
    let (reply_tx, reply_rx) = std::sync::mpsc::channel();
    let job = WinRtOcrJob {
        imgs: imgs.to_vec(),
        is_title,
        reply: reply_tx,
    };
    winrt_ocr_worker()
        .tx
        .send(job)
        .map_err(|_| "WinRT OCR 后台线程已停止".to_string())?;
    reply_rx
        .recv()
        .map_err(|_| "WinRT OCR 后台线程未返回结果".to_string())?
}

#[cfg(not(windows))]
fn recognize_bgra_slice_winrt(_imgs: &[BgraImage], _is_title: bool) -> Result<Vec<String>, String> {
    Err("WinRT OCR 仅支持 Windows 平台".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn sample_catalog() -> HashMap<u32, AugmentCatalogItem> {
        let mut m = HashMap::new();
        m.insert(
            1004,
            AugmentCatalogItem {
                id: 1004,
                name: "珠光护手".into(),
                name_en: "Jeweled Gauntlet".into(),
                level: "kPrismatic".into(),
                level_zh: "棱彩".into(),
                tooltip: "你的技能可以暴击，额外获得暴击几率".into(),
                icon_url: "https://img/1004.png".into(),
                small_icon_url: "https://img/1004.png".into(),
            },
        );
        m.insert(
            1022,
            AugmentCatalogItem {
                id: 1022,
                name: "歌利亚巨人".into(),
                name_en: "Goliath".into(),
                level: "kPrismatic".into(),
                level_zh: "棱彩".into(),
                tooltip: "变大并获得大量额外生命值".into(),
                icon_url: "https://img/1022.png".into(),
                small_icon_url: "https://img/1022.png".into(),
            },
        );
        m.insert(
            2001,
            AugmentCatalogItem {
                id: 2001,
                name: "逃跑计划".into(),
                name_en: "EscapePlan".into(),
                level: "kSilver".into(),
                level_zh: "白银".into(),
                tooltip: "在降至35%生命值时获得护盾和移速".into(),
                icon_url: "https://img/2001.png".into(),
                small_icon_url: "https://img/2001.png".into(),
            },
        );
        m.insert(
            2002,
            AugmentCatalogItem {
                id: 2002,
                name: "注魔".into(),
                name_en: "Infuse".into(),
                level: "kGold".into(),
                level_zh: "黄金".into(),
                tooltip: "攻击附带魔法伤害".into(),
                icon_url: "https://img/2002.png".into(),
                small_icon_url: "https://img/2002.png".into(),
            },
        );
        m.insert(
            2003,
            AugmentCatalogItem {
                id: 2003,
                name: "会心防御".into(),
                name_en: "CriticalDefense".into(),
                level: "kGold".into(),
                level_zh: "黄金".into(),
                tooltip: "受到伤害可以暴击减伤".into(),
                icon_url: "https://img/2003.png".into(),
                small_icon_url: "https://img/2003.png".into(),
            },
        );
        m.insert(
            2004,
            AugmentCatalogItem {
                id: 2004,
                name: "邦！".into(),
                name_en: "Bang".into(),
                level: "kSilver".into(),
                level_zh: "白银".into(),
                tooltip: "爆炸效果".into(),
                icon_url: "https://img/2004.png".into(),
                small_icon_url: "https://img/2004.png".into(),
            },
        );
        m
    }

    #[test]
    fn crop_rects_scale_consistently_across_1080p_1440p_and_ultrawide() {
        let r1080 = augment_crop_rects(ScreenRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        });
        assert!((r1080[0].x - 458).abs() <= 1);
        assert!((r1080[1].x - 826).abs() <= 1);
        assert!((r1080[2].x - 1195).abs() <= 1);
        // Bottom of title crop must stay strictly above the tag-pill row (464px on 1080p)
        assert!(r1080[0].y + r1080[0].height <= 462);

        let r_uw = augment_crop_rects(ScreenRect {
            x: 0,
            y: 0,
            width: 3440,
            height: 1440,
        });
        // Centered 16:9 safe box on 3440x1440 has x_offset = (3440 - 2560)/2 = 440
        assert!((r_uw[0].x - (440 + 611)).abs() <= 4);
    }

    #[test]
    fn fuzzy_matcher_handles_noisy_ocr_and_rejects_garbage() {
        let cat = sample_catalog();
        let (hit1, conf1) = match_augment_from_text("珠 光 护 手 ", &cat).expect("exact after norm");
        assert_eq!(hit1.id, 1004);
        assert!((conf1 - 1.0).abs() < 1e-6);

        let (hit2, conf2) = match_augment_from_text("歌利亚巨入", &cat).expect("1-char OCR typo");
        assert_eq!(hit2.id, 1022);
        assert!(conf2 >= 0.70);

        // Live regression: leaked category tag pills ("速度复原力") on single line or second line
        let (hit_esc_flat, conf_esc_flat) =
            match_augment_from_text("逃跑 计划 速度复原力", &cat).expect("flat line + leaked pills");
        assert_eq!(hit_esc_flat.id, 2001);
        assert!(conf_esc_flat >= 0.95);

        let (hit_esc_ml, conf_esc_ml) =
            match_augment_from_text("逃跑 计划\n速度 复原力", &cat).expect("multi-line + leaked pills");
        assert_eq!(hit_esc_ml.id, 2001);
        assert!(conf_esc_ml >= 0.99);

        // 2-char augment name + 5-char leaked pills
        let (hit_short, conf_short) =
            match_augment_from_text("注魔 速度复原力", &cat).expect("2-char augment + pills");
        assert_eq!(hit_short.id, 2002);
        assert!(conf_short >= 0.95);

        // Real augment name ending in a tag word ("会心防御") must still match exact unstripped
        let (hit_def, conf_def) = match_augment_from_text("会心防御", &cat).expect("exact name ending with tag");
        assert_eq!(hit_def.id, 2003);
        assert!((conf_def - 1.0).abs() < 1e-6);

        // 1-char normalized augment ("邦！") matches exact only; random 1-char noise rejected
        let (hit_bang, _) = match_augment_from_text("邦！", &cat).expect("1-char exact augment");
        assert_eq!(hit_bang.id, 2004);
        assert!(match_augment_from_text("的", &cat).is_none());

        // Pure tag pills without title must NOT falsely match any augment
        assert!(match_augment_from_text("速度复原力", &cat).is_none());
        assert!(match_augment_from_text("xyz123随机噪点", &cat).is_none());
        assert!(match_augment_from_text("", &cat).is_none());
    }

    #[test]
    fn watch_tracker_updates_on_reroll_tolerates_one_miss_and_dismisses_on_two() {
        let mk_slot = |idx: usize, id: Option<u32>| OcrAugmentSlot {
            slot_index: idx,
            raw_text: String::new(),
            matched: id.is_some(),
            match_confidence: if id.is_some() { 1.0 } else { 0.0 },
            augment_id: id,
            name: None,
            level: None,
            level_zh: None,
            icon_url: None,
            tooltip: None,
            global_value_tier: None,
            global_win_rate: None,
            global_pick_rate: None,
            hero_rank: None,
            hero_grade: None,
            hero_pick_rate: None,
            verdict: "neutral".into(),
            verdict_label: String::new(),
            is_best_pick: false,
            stage_win_rate: None,
            stage_pick_rate: None,
            stage_tier: None,
            stage_sample_count: 0,
            stage_scope: None,
            synergy_reason: String::new(),
            special_build_hint: None,
            equivalent_gold: 0,
            base_gold_value: 0,
            bonus_gold_value: 0,
            bonus_gold_note: None,
            combo_partner_name: None,
            combo_win_rate: None,
            combo_sample_count: 0,
            personal_games: 0,
            personal_win_rate: None,
        };

        let mut tracker = AugmentWatchTracker::default();
        let initial = vec![mk_slot(0, Some(1004)), mk_slot(1, Some(1022)), mk_slot(2, None)];
        assert_eq!(tracker.step(&initial), AugmentWatchAction::EmitAndKeepWatching);
        // Same cards still visible -> silent watch (no timeout!)
        assert_eq!(tracker.step(&initial), AugmentWatchAction::KeepWatchingSilent);

        // User clicks reroll on slot 1 -> new augment ID -> emit update immediately
        let rerolled = vec![mk_slot(0, Some(1004)), mk_slot(1, Some(1088)), mk_slot(2, None)];
        assert_eq!(tracker.step(&rerolled), AugmentWatchAction::EmitAndKeepWatching);

        // Single-slot transient miss (e.g. cursor hover dims 1 of 3 cards) -> keep silent & preserve last_ids!
        let three = vec![mk_slot(0, Some(1004)), mk_slot(1, Some(1088)), mk_slot(2, Some(1022))];
        assert_eq!(tracker.step(&three), AugmentWatchAction::EmitAndKeepWatching);
        let hover_drop = vec![mk_slot(0, Some(1004)), mk_slot(1, Some(1088)), mk_slot(2, None)];
        assert_eq!(tracker.step(&hover_drop), AugmentWatchAction::KeepWatchingSilent);
        assert_eq!(tracker.last_ids[2], Some(1022));

        // Tab held while all 3 cards occluded -> pause miss counting completely!
        let gone = vec![mk_slot(0, None), mk_slot(1, None), mk_slot(2, None)];
        for _ in 0..20 {
            assert_eq!(tracker.step_with_context(&gone, true, false), AugmentWatchAction::KeepWatchingSilent);
        }
        assert_eq!(tracker.consecutive_misses, 0);

        // Single-slot background noise after modal closed MUST NOT lock overlay forever (dismisses at 5th frame)!
        let one_left = vec![mk_slot(0, Some(1004)), mk_slot(1, None), mk_slot(2, None)];
        for _ in 0..4 {
            assert_eq!(tracker.step_with_context(&one_left, false, false), AugmentWatchAction::KeepWatchingSilent);
        }
        assert_eq!(tracker.step_with_context(&one_left, false, false), AugmentWatchAction::DismissOverlay);

        // Without card click and 0 matches: dismisses cleanly at 4th frame (~1.8s), never hanging for 8s!
        let mut no_click_tracker = AugmentWatchTracker::default();
        assert_eq!(no_click_tracker.step_with_context(&three, false, false), AugmentWatchAction::EmitAndKeepWatching);
        for _ in 0..3 {
            assert_eq!(no_click_tracker.step_with_context(&gone, false, false), AugmentWatchAction::KeepWatchingSilent);
        }
        assert_eq!(no_click_tracker.step_with_context(&gone, false, false), AugmentWatchAction::DismissOverlay);

        // With confirmed card click: fast 2-frame (~0.7s) crisp auto-dismiss even if 1 slot has noise!
        let mut click_tracker = AugmentWatchTracker::default();
        assert_eq!(click_tracker.step_with_context(&three, false, false), AugmentWatchAction::EmitAndKeepWatching);
        assert_eq!(click_tracker.step_with_context(&one_left, false, true), AugmentWatchAction::KeepWatchingSilent);
        assert_eq!(click_tracker.step_with_context(&one_left, false, true), AugmentWatchAction::DismissOverlay);
    }

    #[test]
    fn auto_detect_window_controller_is_silent_in_combat_and_unlimited_on_death() {
        let mut ctrl = AutoDetectWindowController::default();
        let t0 = Instant::now();

        // Non-KIWI modes (SR / normal ARAM) NEVER probe
        assert!(!ctrl.should_probe_now(t0, false, true, 15.0, false));

        // Opening t=0..2s spawn/shader burst -> silent
        assert!(!ctrl.should_probe_now(t0, true, true, 1.0, false));

        // KIWI opening window (15s) -> probes!
        assert!(ctrl.should_probe_now(t0, true, true, 15.0, false));

        // Round 1 picked -> enters 4s cooldown AND closes opening window
        ctrl.on_round_dismissed(t0 + Duration::from_secs(20), false);
        assert!(!ctrl.should_probe_now(t0 + Duration::from_secs(21), true, true, 21.0, false));

        // Alive combat -> 0% background OCR (KIWI only picks after death!)
        assert!(!ctrl.should_probe_now(t0 + Duration::from_secs(180), true, true, 180.0, false));
        assert!(!ctrl.should_probe_now(t0 + Duration::from_secs(300), true, true, 300.0, false));

        // Player dies -> probes; revives during selection & dismisses -> MUST stay 0% in combat after cooldown!
        assert!(ctrl.should_probe_now(t0 + Duration::from_secs(340), true, true, 340.0, true));
        ctrl.on_round_dismissed(t0 + Duration::from_secs(348), false); // revived while picking
        assert!(!ctrl.should_probe_now(t0 + Duration::from_secs(349), true, true, 349.0, false));
        assert!(!ctrl.should_probe_now(t0 + Duration::from_secs(355), true, true, 355.0, false));

        ctrl.on_round_dismissed(t0 + Duration::from_secs(600), true); // round 3
        ctrl.on_round_dismissed(t0 + Duration::from_secs(850), true); // round 4

        // Round 5+ (extra 21 / KDA cards / quests): NO 4-round cap -> still probes on death!
        assert!(ctrl.should_probe_now(t0 + Duration::from_secs(900), true, true, 900.0, true));
    }

    #[test]
    fn strip_fingerprint_tolerates_shimmer_and_catches_reroll() {
        let mk_crop = |base_luma: u8, text_luma: u8| -> BgraImage {
            let w = 160usize;
            let h = 40usize;
            let mut data = vec![base_luma; w * h * 4];
            for y in 12..28 {
                for x in 32..128 {
                    let i = (y * w + x) * 4;
                    data[i] = text_luma;
                    data[i + 1] = text_luma;
                    data[i + 2] = text_luma;
                    data[i + 3] = 255;
                }
            }
            BgraImage { width: w, height: h, data }
        };

        let frame_a = vec![mk_crop(20, 220), mk_crop(24, 210), mk_crop(18, 230)];
        // Prismatic shimmer (+3 luma shift) must still match as static
        let frame_shimmer = vec![mk_crop(23, 223), mk_crop(26, 212), mk_crop(21, 227)];
        // Single card rerolled (card 1 title changes drastically) must miss static cache immediately
        let frame_reroll = vec![mk_crop(20, 220), mk_crop(110, 40), mk_crop(18, 230)];

        let fp_a = StripFingerprint::from_crops(&frame_a);
        let fp_shimmer = StripFingerprint::from_crops(&frame_shimmer);
        let fp_reroll = StripFingerprint::from_crops(&frame_reroll);

        assert!(fp_a.is_similar_to(&fp_shimmer));
        assert!(!fp_a.is_similar_to(&fp_reroll));

        // Realistic same-length 2-char Chinese reroll on a dark card (identical background,
        // only ~44px centered white glyph strokes change on card 1 while cards 0 & 2 are unchanged)
        let mk_2char = |pattern_b: bool| -> BgraImage {
            let w = 268usize;
            let h = 44usize;
            let mut data = vec![14u8; w * h * 4];
            for y in 14..32 {
                for x in 112..156 {
                    let draw = if !pattern_b {
                        (x % 7 == 0) || (y == 18) || (y == 27)
                    } else {
                        ((x + y) % 5 == 0) || (x == 124) || (x == 142)
                    };
                    if draw {
                        let i = (y * w + x) * 4;
                        data[i] = 235;
                        data[i + 1] = 235;
                        data[i + 2] = 235;
                        data[i + 3] = 255;
                    }
                }
            }
            BgraImage { width: w, height: h, data }
        };
        let same_len_a = vec![mk_2char(false), mk_2char(false), mk_2char(false)];
        let same_len_reroll = vec![mk_2char(false), mk_2char(true), mk_2char(false)];
        assert!(
            !StripFingerprint::from_crops(&same_len_a)
                .is_similar_to(&StripFingerprint::from_crops(&same_len_reroll)),
            "2-char single-card reroll on identical dark background must NOT falsely skip OCR"
        );
    }

    #[test]
    fn gold_value_includes_rarity_winrate_anvil_gold_and_stats_without_double_counting() {
        // Gold augment at 53% WR + encounter bonus "+500金币 额外属性锻造器 +20攻击力"
        let (total, base, bonus, note) = compute_augment_gold_value(
            "kGold",
            Some(0.53),
            "strong",
            "获得 500 金币 并获得 1 个属性锻造器",
            "+500金币 属性锻造器 +20攻击力",
        );
        // Base: 2800 + 3*170 + 350 = 3660 -> rounded 3650
        assert_eq!(base, 3650);
        // Bonus: 500 (deduped!) + 750 (deduped!) + 700 (20 AD * 35) = 1950
        assert_eq!(bonus, 1950);
        assert_eq!(total, 5600);
        let note_str = note.unwrap();
        assert!(note_str.contains("赠金+500G"));
        assert!(note_str.contains("属性锻造器+750G"));
        assert!(note_str.contains("属性+700G"));

        // Coin-icon separated OCR text ("获得 ◎ 200金币" or standalone "500金币" when coin icon splits "获得")
        let (_t2, b2, bonus2, note2) = compute_augment_gold_value(
            "kSilver",
            Some(0.505),
            "neutral",
            "",
            "在你用技能对敌人造成伤害时永久获得1法术强度\n获得 ◎ 200金币",
        );
        assert_eq!(bonus2, 200);
        assert_eq!(note2.as_deref(), Some("赠金+200G"));
        assert!(b2 >= 1200);

        let (_t3, _b3, bonus3, note3) = compute_augment_gold_value(
            "kGold",
            Some(0.522),
            "strong",
            "",
            "获得1500生命值，但你造成的伤害降低10%。\n500金币",
        );
        assert_eq!(bonus3, 500);
        assert_eq!(note3.as_deref(), Some("赠金+500G"));

        // Cost wording ("花费 500金币") must NOT be counted as bonus gold
        let (_t4, _b4, bonus4, note4) = compute_augment_gold_value(
            "kGold",
            Some(0.50),
            "neutral",
            "",
            "花费 500金币 刷新商店",
        );
        assert_eq!(bonus4, 0);
        assert!(note4.is_none());
    }

    #[test]
    fn champion_card_matcher_resolves_cn_title_and_name() {
        use crate::sources::ddragon::ChampionMeta;
        let mut dd = DDragonCatalog::default();
        dd.champions.insert(
            101,
            ChampionMeta {
                id: 101,
                key: "Xerath".into(),
                name: "远古巫灵".into(),
                title: "泽拉斯".into(),
                tags: vec!["Mage".into()],
                icon_url: String::new(),
                ..Default::default()
            },
        );
        dd.champions.insert(
            91,
            ChampionMeta {
                id: 91,
                key: "Talon".into(),
                name: "刀锋之影".into(),
                title: "泰隆".into(),
                tags: vec!["Assassin".into()],
                icon_url: String::new(),
                ..Default::default()
            },
        );
        dd.champions.insert(
            99,
            ChampionMeta {
                id: 99,
                key: "Lux".into(),
                name: "光辉女郎".into(),
                title: "拉克丝".into(),
                tags: vec!["Mage".into()],
                icon_url: String::new(),
                ..Default::default()
            },
        );
        assert_eq!(match_champion_from_text("远古巫灵", &dd).map(|x| x.0), Some(101));
        assert_eq!(match_champion_from_text("刀锋之影", &dd).map(|x| x.0), Some(91));
        assert_eq!(match_champion_from_text("泽拉斯", &dd).map(|x| x.0), Some(101));
        assert_eq!(match_champion_from_text("光辉女郎", &dd).map(|x| x.0), Some(99));
        // Multi-line icon artifact on line 1 must not break champion name on line 2
        assert_eq!(match_champion_from_text("心炎\n光辉女郎", &dd).map(|x| x.0), Some(99));
        assert!(match_champion_from_text("随机噪声", &dd).is_none());

        // 3-card flip-in repair & non-regression merge
        assert_eq!(merge_champ_select_cards(&[79, 0, 27], &[79, 99, 27]), vec![79, 99, 27]);
        assert_eq!(merge_champ_select_cards(&[79, 0, 27], &[0, 99, 0]), vec![79, 99, 27]);
        assert_eq!(merge_champ_select_cards(&[79, 99, 27], &[79, 0, 27]), vec![79, 99, 27]);
        // Duplicate champion across slots rejected during merge
        assert_eq!(merge_champ_select_cards(&[79, 0, 27], &[0, 79, 0]), vec![79, 0, 27]);
        // Delayed 3rd card upgrade (2-card -> 3-card) succeeds cleanly while partial 3-card never regresses 2-card
        assert_eq!(merge_champ_select_cards(&[79, 27], &[79, 99, 27]), vec![79, 99, 27]);
        assert_eq!(merge_champ_select_cards(&[79, 27], &[79, 0, 27]), vec![79, 27]);

        // Fast strip signature & sub-image crop sanity
        let mut strip = BgraImage {
            width: 64,
            height: 24,
            data: vec![16u8; 64 * 24 * 4],
        };
        let h0 = compute_strip_sample_hash(&strip);
        assert_ne!(h0, 0);
        // Painting a bright card title block changes the hash
        for y in 0..24 {
            for x in 16..32 {
                let idx = (y * 64 + x) * 4;
                strip.data[idx] = 240;
                strip.data[idx + 1] = 240;
                strip.data[idx + 2] = 240;
            }
        }
        let h1 = compute_strip_sample_hash(&strip);
        assert_ne!(h0, h1);
        let sub = crop_bgra_subimage(&strip, 16, 4, 16, 8);
        assert_eq!((sub.width, sub.height), (16, 8));
        assert_eq!(sub.data[0], 240);
    }

    #[test]
    fn augment_title_prefilter_accepts_cards_and_rejects_empty_dark_or_snow_frames() {
        // 1. Empty dark combat / death screen -> rejected (0 ONNX)
        let dark_frame = BgraImage {
            width: 240,
            height: 44,
            data: vec![20u8; 240 * 44 * 4],
        };
        assert!(!looks_like_augment_title_crop(&dark_frame));

        // 2. Bright icy Howling Abyss bridge snow -> rejected (0 ONNX)
        let mut snow_frame = BgraImage {
            width: 240,
            height: 44,
            data: vec![0u8; 240 * 44 * 4],
        };
        for px in snow_frame.data.as_chunks_mut::<4>().0 {
            px[0] = 235; // B
            px[1] = 215; // G
            px[2] = 195; // R
            px[3] = 255;
        }
        assert!(!looks_like_augment_title_crop(&snow_frame));

        // 3. Realistic augment card title (dark interior + centered crisp white glyph band) -> accepted
        let mut card_frame = dark_frame;
        for y in 14..30 {
            for x in 72..168 {
                let idx = (y * 240 + x) * 4;
                card_frame.data[idx] = 245;
                card_frame.data[idx + 1] = 245;
                card_frame.data[idx + 2] = 245;
                card_frame.data[idx + 3] = 255;
            }
        }
        assert!(looks_like_augment_title_crop(&card_frame));
    }

    #[test]
    fn adaptive_title_crop_strips_card_border_and_isolates_white_title() {
        // 200x48 dark card band with a bright silver border on x=0..4 and white title at y=14..28, x=60..140
        let w = 200usize;
        let h = 48usize;
        let mut data = vec![0u8; w * h * 4];
        for i in 0..(w * h) {
            data[i * 4] = 22;
            data[i * 4 + 1] = 19;
            data[i * 4 + 2] = 6;
            data[i * 4 + 3] = 255;
        }
        // Left silver card border (should be excluded by outer 5% edge mask!)
        for y in 0..h {
            for x in 0..5 {
                let i = (y * w + x) * 4;
                data[i] = 210;
                data[i + 1] = 210;
                data[i + 2] = 210;
            }
        }
        // White title glyphs in center
        for y in 14..28 {
            for x in 60..140 {
                let i = (y * w + x) * 4;
                data[i] = 245;
                data[i + 1] = 245;
                data[i + 2] = 245;
            }
        }
        // Lower tag pill below dark gap (y=36..44) — must NOT merge into title crop!
        for y in 36..44 {
            for x in 80..120 {
                let i = (y * w + x) * 4;
                data[i] = 180;
                data[i + 1] = 180;
                data[i + 2] = 180;
            }
        }

        let img = BgraImage { width: w, height: h, data };
        let cropped = extract_adaptive_title_crop(&img);
        assert!(cropped.width < 130, "expected tight width, got {}", cropped.width);
        assert!(cropped.height <= 28, "expected title band without lower pill, got {}", cropped.height);
    }

    #[test]
    fn winrt_preprocessing_inverts_white_on_dark_with_white_border() {
        let w = 20usize;
        let h = 10usize;
        let mut data = vec![0u8; w * h * 4];
        for i in 0..(w * h) {
            data[i * 4] = 15;
            data[i * 4 + 1] = 15;
            data[i * 4 + 2] = 10;
            data[i * 4 + 3] = 255;
        }
        // Pure white text pixel at (10, 5)
        let p = (5 * w + 10) * 4;
        data[p] = 250;
        data[p + 1] = 250;
        data[p + 2] = 250;

        let img = BgraImage { width: w, height: h, data };
        let (out, ow, oh) = preprocess_bgra_for_winrt(&img, true);
        assert_eq!(ow, (w * 2 + 40) as i32);
        assert_eq!(oh, (h * 2 + 40) as i32);
        // Border pixel at (0, 0) must be pure white (255)
        assert_eq!(out[0], 255);
        // Dark background inside crop at (20, 20) must invert to pure white (255)
        let bg_idx = (20 * ow as usize + 20) * 4;
        assert_eq!(out[bg_idx], 255);
        // White text pixel at (20 + 20, 20 + 10) must invert to crisp black ink (< 30)
        let ink_idx = (30 * ow as usize + 40) * 4;
        assert!(out[ink_idx] < 30, "expected dark ink, got {}", out[ink_idx]);
    }

    #[test]
    fn heal_augment_event_preserves_transient_drop_without_blocking_reroll() {
        let hex = HexDataSnapshot {
            catalog: sample_catalog(),
            ..Default::default()
        };
        let dd = DDragonCatalog::default();
        let bd = BigDataStageSnapshot::default();
        let make_ev = |raws: [&str; 3]| OcrAugmentResultEvent {
            timestamp_ms: 0,
            elapsed_ms: 30,
            source: "paddle-onnx".to_string(),
            window_found: true,
            hero_champion_id: 1,
            current_round: 1,
            big_data_matches: 0,
            enemy_summary: None,
            self_archetype_label: None,
            error: None,
            card_count: 3,
            slots: resolve_ocr_slots(
                [raws[0].into(), raws[1].into(), raws[2].into()],
                &hex,
                None,
                &[],
                None,
                &[],
                1,
                &bd,
                &dd,
            ),
        };

        let prev = make_ev(["珠光护手", "逃跑计划", "歌利亚巨人"]);
        // Frame 2: slot 1 momentarily occluded -> should heal back to 逃跑计划
        let mut dropped = make_ev(["珠光护手", "", "歌利亚巨人"]);
        assert!(heal_augment_event_with_prev(Some(&prev), &mut dropped));
        assert!(dropped.slots[1].matched);
        assert_eq!(dropped.slots[1].augment_id, Some(2001));

        // Frame 3: user rerolled slot 1 to 会心防御 -> must NOT overwrite the new rerolled card!
        let mut rerolled = make_ev(["珠光护手", "会心防御", "歌利亚巨人"]);
        assert!(!heal_augment_event_with_prev(Some(&prev), &mut rerolled));
        assert_eq!(rerolled.slots[1].augment_id, Some(2003));
    }

    #[test]
    fn icon_override_rescues_unmatched_slot_in_dual_channel_resolution() {
        let hex = HexDataSnapshot {
            catalog: sample_catalog(),
            ..Default::default()
        };
        let dd = DDragonCatalog::default();
        let bd = BigDataStageSnapshot::default();
        let slots = resolve_ocr_slots_with_overrides(
            vec!["珠光护手".into(), "".into(), "歌利亚巨人".into()],
            &[None, Some((2001, 0.992)), None],
            &[],
            &hex,
            None,
            &[],
            None,
            &[],
            1,
            &bd,
            &dd,
        );
        assert!(slots[0].matched && slots[0].augment_id == Some(1004));
        assert!(slots[1].matched && slots[1].augment_id == Some(2001));
        assert_eq!(slots[1].name.as_deref(), Some("逃跑计划"));
        assert!(slots[2].matched && slots[2].augment_id == Some(1022));
    }

    #[test]
    fn dual_augment_combo_boost_annotates_and_promotes_strong_synergy() {
        let hex = HexDataSnapshot {
            catalog: sample_catalog(),
            ..Default::default()
        };
        let dd = DDragonCatalog::default();
        let bd = BigDataStageSnapshot::default();
        let mut slots = resolve_ocr_slots(
            ["珠光护手".into(), "逃跑计划".into(), "歌利亚巨人".into()],
            &hex,
            None,
            &[],
            None,
            &[],
            2,
            &bd,
            &dd,
        );
        let build = HexHeroBuildDetail {
            champion_id: 236,
            augment_combos: vec![crate::sources::hex101::HexAugmentCombo {
                augment_ids: [2003, 1004],
                win_rate: 0.679,
                pick_rate: 0.08,
                sample_count: 120,
            }],
            ..Default::default()
        };
        apply_dual_augment_combo_boost(&mut slots, &[2003], Some(&build), &hex);
        assert_eq!(slots[0].combo_partner_name.as_deref(), Some("会心防御"));
        assert_eq!(slots[0].combo_win_rate, Some(0.679));
        assert_eq!(slots[0].combo_sample_count, 120);
        assert!(slots[0].is_best_pick);
        assert_eq!(slots[0].verdict_label, "质变联动 · 首选");
        assert!(!slots[1].is_best_pick);
        assert!(slots[1].combo_partner_name.is_none());
    }

    #[test]
    fn hero_specific_stage_stats_override_global_for_veigar_eureka_vs_spatula() {
        use crate::sources::aramkit::{AramkitHeroAugmentProfile, AramkitHeroAugmentStat};

        let mut catalog = HashMap::new();
        catalog.insert(
            1030,
            AugmentCatalogItem {
                id: 1030,
                name: "尤里卡".into(),
                name_en: "ARAM_Eureka".into(),
                level: "kPrismatic".into(),
                level_zh: "棱彩".into(),
                tooltip: "获得相当于法术强度的技能急速。".into(),
                icon_url: String::new(),
                small_icon_url: String::new(),
            },
        );
        catalog.insert(
            1154,
            AugmentCatalogItem {
                id: 1154,
                name: "海牛阿福的勇士".into(),
                name_en: "ARAM_Quest_UrfsChampion".into(),
                level: "kPrismatic".into(),
                level_zh: "棱彩".into(),
                tooltip: "任务：参与击杀次。奖励：金铲铲".into(),
                icon_url: String::new(),
                small_icon_url: String::new(),
            },
        );
        let hex = HexDataSnapshot {
            catalog,
            ..Default::default()
        };
        let dd = DDragonCatalog::default();

        // Global Stage 1 (inverted vs Veigar: Spatula 51.57% > Eureka 50.24%)
        let mut by_augment = HashMap::new();
        by_augment.insert(
            1030,
            AugmentBigDataStages {
                augment_id: 1030,
                stages: [
                    Some(StageAugmentMetric {
                        stage: 1,
                        rank: 81,
                        tier: "B".into(),
                        sample_count: 520_293,
                        win_rate: 0.5024,
                        pick_rate: 0.0129,
                    }),
                    None,
                    None,
                    None,
                ],
                early_pick_share: 0.47,
                best_stage: 3,
            },
        );
        by_augment.insert(
            1154,
            AugmentBigDataStages {
                augment_id: 1154,
                stages: [
                    Some(StageAugmentMetric {
                        stage: 1,
                        rank: 46,
                        tier: "A".into(),
                        sample_count: 314_974,
                        win_rate: 0.5157,
                        pick_rate: 0.0078,
                    }),
                    None,
                    None,
                    None,
                ],
                early_pick_share: 1.0,
                best_stage: 1,
            },
        );
        let bd = BigDataStageSnapshot {
            by_augment,
            ..Default::default()
        };

        // Veigar-specific Stage 1 (true reality: Eureka 54.18% S >> Spatula 47.74% B)
        let mut hero_augment_stages = HashMap::new();
        hero_augment_stages.insert(
            1030,
            AramkitHeroAugmentProfile {
                augment_id: 1030,
                all: Some(AramkitHeroAugmentStat {
                    augment_id: 1030,
                    rank: 3,
                    tier: "S".into(),
                    sample_count: 81_320,
                    pick_rate: 0.185,
                    win_rate: 0.5341,
                }),
                stages: [
                    Some(StageAugmentMetric {
                        stage: 1,
                        rank: 4,
                        tier: "S".into(),
                        sample_count: 21_059,
                        win_rate: 0.5418,
                        pick_rate: 0.0486,
                    }),
                    None,
                    None,
                    None,
                ],
            },
        );
        hero_augment_stages.insert(
            1154,
            AramkitHeroAugmentProfile {
                augment_id: 1154,
                all: Some(AramkitHeroAugmentStat {
                    augment_id: 1154,
                    rank: 77,
                    tier: "B".into(),
                    sample_count: 3_973,
                    pick_rate: 0.009,
                    win_rate: 0.4709,
                }),
                stages: [
                    Some(StageAugmentMetric {
                        stage: 1,
                        rank: 53,
                        tier: "B".into(),
                        sample_count: 2_147,
                        win_rate: 0.4774,
                        pick_rate: 0.005,
                    }),
                    None,
                    None,
                    None,
                ],
            },
        );
        let veigar_build = HexHeroBuildDetail {
            champion_id: 45,
            hero_augment_stages,
            ..Default::default()
        };

        let slots = resolve_ocr_slots(
            ["尤里卡".into(), "海牛阿福的勇士".into(), String::new()],
            &hex,
            Some(&veigar_build),
            &[],
            None,
            &[],
            1,
            &bd,
            &dd,
        );
        assert_eq!(slots[0].stage_scope.as_deref(), Some("hero_stage"));
        assert_eq!(slots[1].stage_scope.as_deref(), Some("hero_stage"));
        assert!((slots[0].stage_win_rate.unwrap() - 0.5418).abs() < 1e-4);
        assert!((slots[1].stage_win_rate.unwrap() - 0.4774).abs() < 1e-4);
        assert!(slots[0].stage_win_rate.unwrap() > slots[1].stage_win_rate.unwrap());
        assert_eq!(slots[0].stage_tier.as_deref(), Some("S"));
        assert_eq!(slots[1].stage_tier.as_deref(), Some("B"));
        assert!(slots[0].is_best_pick);
        assert!(!slots[1].is_best_pick);
        assert!(!slots[1].synergy_reason.contains("第1轮抓成长/节奏收益最高"));
    }

    #[test]
    fn stage_metric_falls_back_from_hero_stage_to_hero_all_to_global() {
        use crate::sources::aramkit::{AramkitHeroAugmentProfile, AramkitHeroAugmentStat};

        let global = AugmentBigDataStages {
            augment_id: 1030,
            stages: [
                Some(StageAugmentMetric {
                    stage: 1,
                    rank: 81,
                    tier: "B".into(),
                    sample_count: 500_000,
                    win_rate: 0.5024,
                    pick_rate: 0.012,
                }),
                None,
                None,
                None,
            ],
            early_pick_share: 0.5,
            best_stage: 1,
        };

        // Case 1: hero stage has low samples (80 < 150), hero all has enough (320 >= 250) -> hero_all
        let low_stage_profile = AramkitHeroAugmentProfile {
            augment_id: 1030,
            all: Some(AramkitHeroAugmentStat {
                augment_id: 1030,
                rank: 5,
                tier: "S".into(),
                sample_count: 320,
                pick_rate: 0.05,
                win_rate: 0.551,
            }),
            stages: [
                Some(StageAugmentMetric {
                    stage: 1,
                    rank: 10,
                    tier: "A".into(),
                    sample_count: 80,
                    win_rate: 0.60,
                    pick_rate: 0.02,
                }),
                None,
                None,
                None,
            ],
        };
        let (m1, sc1) = resolve_effective_stage_metric(Some(&low_stage_profile), Some(&global), 1);
        assert_eq!(sc1, Some("hero_all"));
        assert!((m1.unwrap().win_rate - 0.551).abs() < 1e-4);

        // Case 2: both hero stage and hero all below thresholds -> global_stage
        let tiny_profile = AramkitHeroAugmentProfile {
            augment_id: 1030,
            all: Some(AramkitHeroAugmentStat {
                augment_id: 1030,
                rank: 5,
                tier: "S".into(),
                sample_count: 120,
                pick_rate: 0.05,
                win_rate: 0.59,
            }),
            stages: [None, None, None, None],
        };
        let (m2, sc2) = resolve_effective_stage_metric(Some(&tiny_profile), Some(&global), 1);
        assert_eq!(sc2, Some("global_stage"));
        assert!((m2.unwrap().win_rate - 0.5024).abs() < 1e-4);
    }

    #[test]
    fn hero_grade_syncs_with_high_elo_and_combo_rejects_low_sample_noise() {
        use crate::sources::aramkit::{AramkitHeroAugmentProfile, AramkitHeroAugmentStat};
        use crate::sources::hex101::HexAugmentCombo;

        let mut catalog = HashMap::new();
        for (id, name) in [
            (1390u32, "超凡邪恶"),
            (1030, "尤里卡"),
            (3051, "蓝色屏障"),
            (2100, "急速之追求"),
        ] {
            catalog.insert(
                id,
                AugmentCatalogItem {
                    id,
                    name: name.into(),
                    name_en: String::new(),
                    level: "kGold".into(),
                    level_zh: "黄金".into(),
                    tooltip: String::new(),
                    icon_url: String::new(),
                    small_icon_url: String::new(),
                },
            );
        }
        let hex = HexDataSnapshot {
            catalog,
            ..Default::default()
        };
        let dd = DDragonCatalog::default();
        let bd = BigDataStageSnapshot::default();

        // 101 says Super Evil (1390) is S #5, but hero high-Elo says B #48 (47.70%)
        let mut hero_augment_stages = HashMap::new();
        hero_augment_stages.insert(
            1390,
            AramkitHeroAugmentProfile {
                augment_id: 1390,
                all: Some(AramkitHeroAugmentStat {
                    augment_id: 1390,
                    rank: 48,
                    tier: "B".into(),
                    sample_count: 47_749,
                    pick_rate: 0.113,
                    win_rate: 0.4770,
                }),
                stages: [
                    Some(StageAugmentMetric {
                        stage: 1,
                        rank: 48,
                        tier: "B".into(),
                        sample_count: 15_000,
                        win_rate: 0.4770,
                        pick_rate: 0.05,
                    }),
                    None,
                    None,
                    None,
                ],
            },
        );
        hero_augment_stages.insert(
            3051,
            AramkitHeroAugmentProfile {
                augment_id: 3051,
                all: Some(AramkitHeroAugmentStat {
                    augment_id: 3051,
                    rank: 9,
                    tier: "S".into(),
                    sample_count: 15_304,
                    pick_rate: 0.0348,
                    win_rate: 0.5275,
                }),
                stages: [None, None, None, None],
            },
        );

        let build = HexHeroBuildDetail {
            champion_id: 45,
            augments: vec![HexHeroAugmentPick {
                augment_id: 1390,
                rank: 5,
                level: "kGold".into(),
                tier: "S".into(),
                pick_rate: 0.113,
                grade: "S".into(),
            }],
            hero_augment_stages,
            augment_combos: vec![
                // 55-game noise combo on 2100 must be ignored
                HexAugmentCombo {
                    augment_ids: [1030, 2100],
                    sample_count: 55,
                    pick_rate: 0.0001,
                    win_rate: 0.7455,
                },
                // Real 2944-game combo on 3051 (+7.1% lift over 52.75% single WR) must win
                HexAugmentCombo {
                    augment_ids: [1030, 3051],
                    sample_count: 2944,
                    pick_rate: 0.0067,
                    win_rate: 0.5988,
                },
            ],
            ..Default::default()
        };

        let mut slots = resolve_ocr_slots(
            ["超凡邪恶".into(), "蓝色屏障".into(), "急速之追求".into()],
            &hex,
            Some(&build),
            &[],
            None,
            &[],
            1,
            &bd,
            &dd,
        );
        // #1: No left-S / right-B conflict on Super Evil
        assert_eq!(slots[0].hero_grade.as_deref(), Some("B"));
        assert_eq!(slots[0].stage_tier.as_deref(), Some("B"));
        assert_eq!(slots[0].hero_rank, Some(48));
        assert!(!slots[0].synergy_reason.contains("本命 S"));

        // #3: Apply combo boost with Eureka (1030) already picked
        apply_dual_augment_combo_boost(&mut slots, &[1030], Some(&build), &hex);
        assert!(
            slots[2].combo_partner_name.is_none(),
            "55-game noise combo must not annotate or promote"
        );
        assert_eq!(slots[1].combo_partner_name.as_deref(), Some("尤里卡"));
        assert!(slots[1].is_best_pick);
        assert_eq!(slots[1].verdict_label, "质变联动 · 首选");
    }
}
