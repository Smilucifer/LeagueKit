//! BGRA image container, adaptive title cropping, multi-line body projection splitting,
//! and perceptual inner-crop strip fingerprinting.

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

/// Adaptive white-text title line bounding-box extractor:
/// - Scans inside the inner horizontal band (trimming outer 5% left/right edges so gold/silver
///   card frames never leak in as bogus leading/trailing glyphs).
/// - Locates the primary bright-white title row band and tight horizontal text span, stopping at
///   any dark horizontal gap so category tag pills below never merge into the title.
/// - Returns a cleanly padded `BgraImage` framed specifically for `h = 48` PaddleOCR recognition.
#[cfg(test)]
pub fn extract_adaptive_title_crop(img: &BgraImage) -> BgraImage {
    extract_adaptive_title_crop_ex(img).0
}

/// Adaptive white-text title extractor returning `(cropped_image, found_title_band)`.
/// `found_title_band == false` indicates no bright-white title line was detected inside the crop.
pub(super) fn extract_adaptive_title_crop_ex(img: &BgraImage) -> (BgraImage, bool) {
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
            let min_bh = (img.height / 8).clamp(4, 6);
            let min_total = (img.height / 2).clamp(16, 28);
            if bh >= min_bh && total >= min_total {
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
    // Skip top-edge shimmer/icon bleed touching y=0 in the upper third when a stronger interior title band exists.
    let max_total = bands.iter().map(|b| b.2).max().unwrap_or(1);
    let top_third = img.height / 3;
    let has_strong_interior = bands
        .iter()
        .any(|b| !(b.0 == 0 && b.1 < top_third) && b.2 * 100 >= max_total * 45);
    let chosen = bands
        .iter()
        .copied()
        .find(|b| {
            if has_strong_interior && b.0 == 0 && b.1 < top_third {
                return false;
            }
            b.2 * 100 >= max_total * 45
        })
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
pub(super) fn extract_if_augment_title_crop(img: &BgraImage) -> Option<BgraImage> {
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
pub(super) fn looks_like_augment_title_crop(img: &BgraImage) -> bool {
    extract_if_augment_title_crop(img).is_some()
}

/// Pure-Rust horizontal brightness projection line splitter for dark-background augment card
/// body paragraphs (white descriptions + green/gold/orange bonus lines like "获得 500 金币" / "棱彩锻造器").
/// Returns up to 12 tightly padded single-line crops (preserving trailing bottom bonus lines) ready for batched PaddleOCR `rec` inference (<0.1ms).
pub fn extract_multiline_text_crops(img: &BgraImage) -> Vec<BgraImage> {
    if img.width < 24 || img.height < 16 || img.data.len() < img.width * img.height * 4 {
        return Vec::new();
    }
    let margin_x = (img.width * 4 / 100).max(2);
    let x_start = margin_x;
    let x_end = img.width.saturating_sub(margin_x);
    if x_end <= x_start + 12 {
        return Vec::new();
    }

    // Detect bright white OR colored (gold/green/orange/cyan) text glyphs against the dark `#061316` card body
    let is_body_text_px = |b: u8, g: u8, r: u8| -> bool { r.max(g).max(b) >= 115 };

    let mut row_counts = vec![0usize; img.height];
    for (y, row_cnt) in row_counts.iter_mut().enumerate() {
        let mut cnt = 0usize;
        let row_off = y * img.width * 4;
        for x in x_start..x_end {
            let i = row_off + x * 4;
            if is_body_text_px(img.data[i], img.data[i + 1], img.data[i + 2]) {
                cnt += 1;
            }
        }
        *row_cnt = cnt;
    }

    let min_row_px = (img.width / 80).clamp(3, 8);
    let min_bh = (img.height / 42).clamp(4, 14);
    let max_bh = (img.height / 4).max(28);
    let min_total = (min_bh * min_row_px * 3 / 2).max(16);
    let min_line_w = (img.width / 24).clamp(8, 24);
    let mut bands: Vec<(usize, usize)> = Vec::new();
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
            if bh >= min_bh && bh <= max_bh && total >= min_total {
                bands.push((start, end));
            }
        } else {
            y += 1;
        }
    }

    // Scan ALL candidate bands first and filter horizontal width noise before applying any cap.
    // Row-major inner traversal keeps L1 cache locality hot across wide high-DPI cards.
    let mut valid_bands: Vec<(usize, usize, usize, usize)> = Vec::with_capacity(bands.len());
    let mut col_hits = vec![0usize; x_end - x_start];
    for (y0, y1) in bands {
        col_hits.fill(0);
        for row in y0..=y1 {
            let row_off = row * img.width * 4;
            for (dx, slot) in col_hits.iter_mut().enumerate() {
                let i = row_off + (x_start + dx) * 4;
                if is_body_text_px(img.data[i], img.data[i + 1], img.data[i + 2]) {
                    *slot += 1;
                }
            }
        }
        let mut x_min = x_end;
        let mut x_max = x_start;
        for (dx, &hits) in col_hits.iter().enumerate() {
            if hits >= 2 {
                let x = x_start + dx;
                x_min = x_min.min(x);
                x_max = x_max.max(x);
            }
        }
        if x_min >= x_max || (x_max - x_min + 1) < min_line_w {
            continue;
        }
        valid_bands.push((y0, y1, x_min, x_max));
    }

    // Bonus gold / anvil lines always sit at the BOTTOM of the card body:
    // if more than 12 valid lines exist, keep the trailing (bottom-most) 12 lines.
    const MAX_BODY_LINES: usize = 12;
    let mut dropped_prev_y1: Option<usize> = None;
    if valid_bands.len() > MAX_BODY_LINES {
        let drop_n = valid_bands.len() - MAX_BODY_LINES;
        dropped_prev_y1 = Some(valid_bands[drop_n - 1].1);
        valid_bands.drain(0..drop_n);
    }

    let mut crops = Vec::with_capacity(valid_bands.len());
    for (idx, &(y0, y1, x_min, x_max)) in valid_bands.iter().enumerate() {
        let bh = y1 - y0 + 1;
        let pad_y = (bh / 5).clamp(2, 6);
        let pad_x = (bh / 2).clamp(6, 16);
        let top_limit = if idx > 0 {
            let prev_y1 = valid_bands[idx - 1].1;
            prev_y1 + (y0.saturating_sub(prev_y1)) / 2
        } else if let Some(prev_y1) = dropped_prev_y1 {
            prev_y1 + (y0.saturating_sub(prev_y1)) / 2
        } else {
            0
        };
        let bot_limit = if idx + 1 < valid_bands.len() {
            let next_y0 = valid_bands[idx + 1].0;
            y1 + 1 + (next_y0.saturating_sub(y1 + 1)) / 2
        } else {
            img.height
        };
        let cx0 = x_min.saturating_sub(pad_x).max(x_start);
        let cx1 = (x_max + 1 + pad_x).min(x_end);
        let cy0 = y0.saturating_sub(pad_y).max(top_limit);
        let cy1 = (y1 + 1 + pad_y).min(bot_limit).min(img.height);
        crops.push(img.crop_subrect(cx0, cy0, cx1 - cx0, cy1 - cy0));
    }
    crops
}

const GLYPH_COLS: usize = 32;
const GLYPH_ROWS: usize = 4;
const GLYPH_CELLS: usize = GLYPH_COLS * GLYPH_ROWS;

/// Per-card luminance grids for the inner title box (8×4) and glyphs (32×4).
/// The tighter cells preserve local stroke changes even on otherwise identical cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StripFingerprint {
    pub card_count: u8,
    cells: [u8; 128],
    glyph_band: [u8; 4 * GLYPH_CELLS],
}

impl StripFingerprint {
    pub fn from_crops(crops: &[BgraImage]) -> Self {
        let count = crops.len().min(4);
        let mut cells = [0u8; 128];
        let mut glyph_band = [0u8; 4 * GLYPH_CELLS];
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

            // Sample each pixel in the text band once. A 1080p cell is about 7×7 pixels.
            let glyph_base = slot_idx * GLYPH_CELLS;
            let gx0 = (img.width * 10 / 100).min(img.width / 4);
            let gw = img.width.saturating_sub(gx0 * 2).max(1);
            let gy0 = (img.height * 22 / 100).min(img.height / 3);
            let gy1_end = (img.height * 82 / 100).max(gy0 + 2).min(img.height);
            let gh = gy1_end.saturating_sub(gy0).max(1);
            for gy in 0..GLYPH_ROWS {
                let y0 = gy0 + (gy * gh) / GLYPH_ROWS;
                let y1 = (gy0 + ((gy + 1) * gh) / GLYPH_ROWS).max(y0 + 1).min(img.height);
                for gx in 0..GLYPH_COLS {
                    let x0 = gx0 + (gx * gw) / GLYPH_COLS;
                    let x1 = (gx0 + ((gx + 1) * gw) / GLYPH_COLS).max(x0 + 1).min(img.width);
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
                    glyph_band[glyph_base + gy * GLYPH_COLS + gx] = sum.checked_div(cnt).unwrap_or(0) as u8;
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
        self.card_count != 0 && (0..self.card_count as usize).all(|i| self.slot_similar(other, i))
    }

    pub(crate) fn slot_similar(&self, other: &Self, slot: usize) -> bool {
        if self.card_count != other.card_count || slot >= (self.card_count as usize).min(4) {
            return false;
        }
        // Allow minor global shimmer, but limit the number of locally changed cells.
        let similar = |a: &[u8], b: &[u8], mean_limit: usize, outlier_limit: usize| {
            let mut total = 0;
            let mut outliers = 0;
            for (&left, &right) in a.iter().zip(b) {
                let delta = left.abs_diff(right) as usize;
                total += delta;
                outliers += usize::from(delta > 14);
                if outliers > outlier_limit {
                    return false;
                }
            }
            total <= a.len() * mean_limit
        };
        let coarse = slot * 32..(slot + 1) * 32;
        let glyph = slot * GLYPH_CELLS..(slot + 1) * GLYPH_CELLS;
        similar(&self.cells[coarse.clone()], &other.cells[coarse], 4, 1)
            && similar(&self.glyph_band[glyph.clone()], &other.glyph_band[glyph], 5, 2)
    }

    pub(crate) fn with_updated_slots(&self, fresh: &Self, updated_slots: &[usize]) -> Self {
        if self.card_count != fresh.card_count {
            return *fresh;
        }
        let mut merged = *self;
        let limit = (self.card_count as usize).min(4);
        for &slot in updated_slots {
            if slot < limit {
                let coarse = slot * 32..(slot + 1) * 32;
                let glyph = slot * GLYPH_CELLS..(slot + 1) * GLYPH_CELLS;
                merged.cells[coarse.clone()].copy_from_slice(&fresh.cells[coarse]);
                merged.glyph_band[glyph.clone()].copy_from_slice(&fresh.glyph_band[glyph]);
            }
        }
        merged
    }

    pub fn to_u64_sig(&self) -> u64 {
        let mut hash: u64 = 0xcbf29ce484222325 ^ (self.card_count as u64);
        let n = (self.card_count as usize).min(4) * 32;
        for &c in &self.cells[..n] {
            // Coarse 4-bit quantization so slight glow jitter keeps the u64 sig stable
            hash ^= (c & 0xF0) as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        for &g in &self.glyph_band[..(self.card_count as usize).min(4) * GLYPH_CELLS] {
            hash ^= (g & 0xF0) as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        if hash == 0 { 1 } else { hash }
    }
}

/// Fast 64-bit FNV-1a sampled pixel hash (stride 8px, non-zero) for static-frame skip during delayed card probes.
pub(super) fn compute_strip_sample_hash(img: &BgraImage) -> u64 {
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

pub(super) fn crop_bgra_subimage(src: &BgraImage, offset_x: usize, offset_y: usize, w: usize, h: usize) -> BgraImage {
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

#[cfg(test)]
mod fingerprint_tests {
    use super::*;

    #[test]
    fn one_changed_stroke_in_an_otherwise_identical_title_invalidates_the_strip() {
        // A stroke moves within the same old 16x2 averaging cell. Its ink area,
        // both neighbouring cards, and the rest of the title stay identical.
        let crop = |stroke: usize| {
            let mut data = vec![18; 268 * 44 * 4];
            for y in 15..33 {
                for x in [stroke, 92, 111, 130, 149, 168, 187] {
                    let start = (268 * y + x) * 4;
                    data[start..start + 8].fill(230);
                }
            }
            BgraImage { width: 268, height: 44, data }
        };
        let before = StripFingerprint::from_crops(&[crop(70), crop(70), crop(70)]);
        let after = StripFingerprint::from_crops(&[crop(70), crop(76), crop(70)]);
        assert!(!before.is_similar_to(&after));
        assert!(before.slot_similar(&after, 0));
        assert!(!before.slot_similar(&after, 1));
        assert!(before.slot_similar(&after, 2));
        assert!(!before.slot_similar(&after, 3));
        assert_ne!(before.to_u64_sig(), after.to_u64_sig());
    }
}
