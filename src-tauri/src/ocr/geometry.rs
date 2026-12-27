//! Normalized screen-crop geometry for KIWI augment cards and ChampSelect pre-pick cards.

use crate::overlay::ScreenRect;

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
pub(super) const CHAMP_CARD_CROP_NORM_2: [(f64, f64, f64, f64); 2] = [
    (0.352, 0.573, 0.128, 0.048),
    (0.520, 0.573, 0.128, 0.048),
];

/// 3-card blessed layout for ARAM/KIWI «选择你的英雄» Champion Cards (measured 1920x1080:
/// Card 1 center 0.330, Card 2 center 0.499, Card 3 center 0.667).
pub(super) const CHAMP_CARD_CROP_NORM_3: [(f64, f64, f64, f64); 3] = [
    (0.268, 0.573, 0.128, 0.048),
    (0.436, 0.573, 0.128, 0.048),
    (0.605, 0.573, 0.128, 0.048),
];


pub(super) fn rects_from_norm(anchor: ScreenRect, norms: &[(f64, f64, f64, f64)]) -> Vec<ScreenRect> {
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

pub(super) fn rects_from_norm_raw(anchor: ScreenRect, norms: &[(f64, f64, f64, f64)]) -> Vec<ScreenRect> {
    norms
        .iter()
        .map(|&(nx, ny, nw, nh)| ScreenRect {
            x: anchor.x + ((anchor.width as f64) * nx).round() as i32,
            y: anchor.y + ((anchor.height as f64) * ny).round() as i32,
            width: ((anchor.width as f64) * nw).round().max(16.0) as i32,
            height: ((anchor.height as f64) * nh).round().max(16.0) as i32,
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
pub(super) fn augment_bonus_crop_rects(game_rect: ScreenRect, card_count: usize) -> Vec<ScreenRect> {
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

