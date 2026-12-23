//! Official `large_Icon` tight-bbox 32x32 normalized cross-correlation (NCC) template matcher.
//!
//! - Uses 100% official Riot/gtimg `large_Icon` PNGs already referenced in `kiwi-catalog.json`.
//! - Never bundles third-party assets; downloads & caches compact 32x32 grayscale templates
//!   (`~280 KiB` total) in `%APPDATA%\LeagueKit\cache\hex101\icon-templates-v1.json`.
//! - Acts purely as Channel 2 secondary recovery / candidate narrowing whenever primary OCR
//!   misses a card or returns low confidence.

use super::BgraImage;
use crate::sources::hex101::AugmentCatalogItem;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, RwLock};

const TEMPLATE_DIM: usize = 32;
const TEMPLATE_LEN: usize = TEMPLATE_DIM * TEMPLATE_DIM;

#[derive(Debug, Clone)]
pub struct IconGroupTemplate {
    pub icon_url: String,
    pub augment_ids: Vec<u32>,
    pub vec: [f32; TEMPLATE_LEN],
}

#[derive(Debug, Default)]
pub struct IconTemplateIndex {
    pub groups: Vec<IconGroupTemplate>,
    pub total_augments: usize,
}

#[derive(Debug, Clone)]
pub enum IconMatchOutcome {
    /// High-confidence 1:1 unique icon match with strong margin over 2nd-best group.
    UniqueDirect {
        augment_id: u32,
        score: f32,
        margin: f32,
    },
    /// High-confidence visual match belonging to a shared-icon or similar-silhouette family.
    /// Callers can narrow noisy text matching strictly to `augment_ids`.
    CandidatePool {
        augment_ids: Vec<u32>,
        top_score: f32,
    },
    /// No reliable icon silhouette detected or below NCC threshold.
    NoMatch,
}

#[derive(Debug, Serialize, Deserialize)]
struct DiskIconTemplateCache {
    version: u32,
    /// Map of `icon_url` -> base64-encoded 1024-byte (32x32 u8 luminance) template.
    icons: HashMap<String, String>,
}

static GLOBAL_ICON_INDEX: OnceLock<RwLock<Arc<IconTemplateIndex>>> = OnceLock::new();

fn global_store() -> &'static RwLock<Arc<IconTemplateIndex>> {
    GLOBAL_ICON_INDEX.get_or_init(|| RwLock::new(Arc::new(IconTemplateIndex::default())))
}

pub fn global_index() -> Arc<IconTemplateIndex> {
    global_store()
        .read()
        .map(|g| Arc::clone(&g))
        .unwrap_or_default()
}

pub fn loaded_template_count() -> usize {
    global_index().total_augments
}

fn cache_file_path() -> PathBuf {
    let base = dirs::config_dir()
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("LeagueKit")
        .join("cache")
        .join("hex101")
        .join("icon-templates-v1.json")
}

/// Convert a 32x32 u8 luminance grid into a zero-mean, unit-L2-norm float vector.
pub fn normalize_u8_grid(grid: &[u8; TEMPLATE_LEN]) -> Option<[f32; TEMPLATE_LEN]> {
    let mean = grid.iter().map(|&v| v as f32).sum::<f32>() / (TEMPLATE_LEN as f32);
    let mut out = [0.0f32; TEMPLATE_LEN];
    let mut norm_sq = 0.0f32;
    for (i, &v) in grid.iter().enumerate() {
        let d = v as f32 - mean;
        out[i] = d;
        norm_sq += d * d;
    }
    let norm = norm_sq.sqrt();
    if norm < 1e-3 {
        return None;
    }
    let inv = 1.0 / norm;
    for x in &mut out {
        *x *= inv;
    }
    Some(out)
}

fn dot_1024(a: &[f32; TEMPLATE_LEN], b: &[f32; TEMPLATE_LEN]) -> f32 {
    let mut s = 0.0f32;
    for i in 0..TEMPLATE_LEN {
        s += a[i] * b[i];
    }
    s
}

/// Decode an official `large_Icon` PNG into a tight-bbox 32x32 luminance grid composited on `#061316`.
pub fn png_bytes_to_template_grid(bytes: &[u8]) -> Option<[u8; TEMPLATE_LEN]> {
    let rgba = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w < 16 || h < 16 {
        return None;
    }

    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    for y in 0..h {
        for x in 0..w {
            if rgba.get_pixel(x, y)[3] > 30 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if min_x >= max_x || min_y >= max_y {
        return None;
    }
    let bw = (max_x - min_x + 1) as usize;
    let bh = (max_y - min_y + 1) as usize;
    if bw < 8 || bh < 8 {
        return None;
    }

    // Alpha-composite tight bbox onto dark KIWI card interior (#061316) -> BT.601 luma
    let mut luma = vec![0u8; bw * bh];
    for sy in 0..bh {
        for sx in 0..bw {
            let p = rgba.get_pixel(min_x + sx as u32, min_y + sy as u32);
            let a = p[3] as f32 / 255.0;
            let inv_a = 1.0 - a;
            let r = p[0] as f32 * a + 6.0 * inv_a;
            let g = p[1] as f32 * a + 19.0 * inv_a;
            let b = p[2] as f32 * a + 22.0 * inv_a;
            luma[sy * bw + sx] = (0.299 * r + 0.587 * g + 0.114 * b).round().clamp(0.0, 255.0) as u8;
        }
    }

    Some(bilinear_luma_to_32(&luma, bw, bh))
}

/// Extract a tight-bbox 32x32 luminance grid from a captured BGRA card icon zone.
pub fn bgra_icon_to_template_grid(img: &BgraImage) -> Option<[u8; TEMPLATE_LEN]> {
    if img.width < 24 || img.height < 24 || img.data.len() < img.width * img.height * 4 {
        return None;
    }
    // Trim 4% outer margin to guard against subtle frame-edge bleed
    let mx = (img.width / 25).max(1);
    let my = (img.height / 25).max(1);
    let x_start = mx;
    let x_end = img.width.saturating_sub(mx);
    let y_start = my;
    let y_end = img.height.saturating_sub(my);
    if x_end <= x_start + 12 || y_end <= y_start + 12 {
        return None;
    }

    let mut min_x = x_end;
    let mut min_y = y_end;
    let mut max_x = x_start;
    let mut max_y = y_start;
    let mut bright_count = 0usize;

    for y in y_start..y_end {
        for x in x_start..x_end {
            let i = (y * img.width + x) * 4;
            let b = img.data[i];
            let g = img.data[i + 1];
            let r = img.data[i + 2];
            if r.max(g).max(b) > 55 {
                bright_count += 1;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }

    if bright_count < 80 || min_x >= max_x || min_y >= max_y {
        return None;
    }
    let bw = max_x - min_x + 1;
    let bh = max_y - min_y + 1;
    if bw < 20 || bh < 20 {
        return None;
    }
    let aspect = bw as f32 / bh as f32;
    if !(0.52..=1.95).contains(&aspect) {
        return None;
    }

    let mut luma = vec![0u8; bw * bh];
    for sy in 0..bh {
        for sx in 0..bw {
            let i = ((min_y + sy) * img.width + (min_x + sx)) * 4;
            let b = img.data[i] as f32;
            let g = img.data[i + 1] as f32;
            let r = img.data[i + 2] as f32;
            luma[sy * bw + sx] = (0.299 * r + 0.587 * g + 0.114 * b).round().clamp(0.0, 255.0) as u8;
        }
    }

    Some(bilinear_luma_to_32(&luma, bw, bh))
}

fn bilinear_luma_to_32(src: &[u8], src_w: usize, src_h: usize) -> [u8; TEMPLATE_LEN] {
    let mut out = [0u8; TEMPLATE_LEN];
    let scale_x = src_w as f32 / TEMPLATE_DIM as f32;
    let scale_y = src_h as f32 / TEMPLATE_DIM as f32;
    for dy in 0..TEMPLATE_DIM {
        let fy = ((dy as f32 + 0.5) * scale_y - 0.5).clamp(0.0, (src_h - 1) as f32);
        let y0 = fy.floor() as usize;
        let y1 = (y0 + 1).min(src_h - 1);
        let wy = fy - y0 as f32;
        for dx in 0..TEMPLATE_DIM {
            let fx = ((dx as f32 + 0.5) * scale_x - 0.5).clamp(0.0, (src_w - 1) as f32);
            let x0 = fx.floor() as usize;
            let x1 = (x0 + 1).min(src_w - 1);
            let wx = fx - x0 as f32;
            let v00 = src[y0 * src_w + x0] as f32;
            let v10 = src[y0 * src_w + x1] as f32;
            let v01 = src[y1 * src_w + x0] as f32;
            let v11 = src[y1 * src_w + x1] as f32;
            let top = v00 * (1.0 - wx) + v10 * wx;
            let bot = v01 * (1.0 - wx) + v11 * wx;
            out[dy * TEMPLATE_DIM + dx] = (top * (1.0 - wy) + bot * wy).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

impl IconTemplateIndex {
    pub fn build_from_grids(
        catalog: &HashMap<u32, AugmentCatalogItem>,
        grids_by_url: &HashMap<String, [u8; TEMPLATE_LEN]>,
    ) -> Self {
        let mut ids_by_url: HashMap<String, Vec<u32>> = HashMap::new();
        for (&id, item) in catalog {
            let url = item.icon_url.trim();
            if !url.is_empty() && grids_by_url.contains_key(url) {
                ids_by_url.entry(url.to_string()).or_default().push(id);
            }
        }
        let mut groups = Vec::with_capacity(ids_by_url.len());
        let mut total_augments = 0usize;
        for (url, mut ids) in ids_by_url {
            ids.sort_unstable();
            if let Some(grid) = grids_by_url.get(&url) {
                if let Some(vec) = normalize_u8_grid(grid) {
                    total_augments += ids.len();
                    groups.push(IconGroupTemplate {
                        icon_url: url,
                        augment_ids: ids,
                        vec,
                    });
                }
            }
        }
        groups.sort_by(|a, b| a.icon_url.cmp(&b.icon_url));
        Self {
            groups,
            total_augments,
        }
    }

    pub fn match_bgra(&self, icon_crop: &BgraImage) -> IconMatchOutcome {
        if self.groups.is_empty() {
            return IconMatchOutcome::NoMatch;
        }
        let Some(grid) = bgra_icon_to_template_grid(icon_crop) else {
            return IconMatchOutcome::NoMatch;
        };
        let Some(qvec) = normalize_u8_grid(&grid) else {
            return IconMatchOutcome::NoMatch;
        };

        let mut scored: Vec<(f32, usize)> = self
            .groups
            .iter()
            .enumerate()
            .map(|(i, g)| (dot_1024(&qvec, &g.vec), i))
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));

        let (top1_score, top1_idx) = scored[0];
        let top2_score = scored.get(1).map(|x| x.0).unwrap_or(-1.0);
        let margin = top1_score - top2_score;

        if top1_score < 0.82 {
            return IconMatchOutcome::NoMatch;
        }

        let top_group = &self.groups[top1_idx];
        if top_group.augment_ids.len() == 1 && top1_score >= 0.88 && margin >= 0.045 {
            return IconMatchOutcome::UniqueDirect {
                augment_id: top_group.augment_ids[0],
                score: top1_score,
                margin,
            };
        }

        let mut pool = Vec::new();
        for &(sc, idx) in &scored {
            if sc < top1_score - 0.06 || sc < 0.78 || pool.len() >= 24 {
                break;
            }
            for &id in &self.groups[idx].augment_ids {
                if !pool.contains(&id) {
                    pool.push(id);
                }
            }
        }
        if pool.is_empty() {
            IconMatchOutcome::NoMatch
        } else {
            IconMatchOutcome::CandidatePool {
                augment_ids: pool,
                top_score: top1_score,
            }
        }
    }
}

fn load_disk_cache() -> HashMap<String, [u8; TEMPLATE_LEN]> {
    let path = cache_file_path();
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return HashMap::new();
    };
    let Ok(parsed) = serde_json::from_str::<DiskIconTemplateCache>(&raw) else {
        return HashMap::new();
    };
    if parsed.version != 1 {
        return HashMap::new();
    }
    let mut out = HashMap::with_capacity(parsed.icons.len());
    for (url, b64) in parsed.icons {
        if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) {
            if bytes.len() == TEMPLATE_LEN {
                let mut arr = [0u8; TEMPLATE_LEN];
                arr.copy_from_slice(&bytes);
                out.insert(url, arr);
            }
        }
    }
    out
}

fn save_disk_cache(grids: &HashMap<String, [u8; TEMPLATE_LEN]>) {
    let path = cache_file_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut icons = HashMap::with_capacity(grids.len());
    for (url, arr) in grids {
        icons.insert(url.clone(), base64::engine::general_purpose::STANDARD.encode(arr));
    }
    let payload = DiskIconTemplateCache { version: 1, icons };
    if let Ok(json) = serde_json::to_string(&payload) {
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, json).is_ok() {
            if path.exists() {
                let _ = std::fs::remove_file(&path);
            }
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

/// Non-blocking startup loader: immediately activates cached official icon templates from disk,
/// then concurrently fetches any missing `large_Icon` PNGs from `catalog` (concurrency 8).
pub async fn ensure_templates_ready(
    client: reqwest::Client,
    catalog: HashMap<u32, AugmentCatalogItem>,
) {
    if catalog.is_empty() {
        return;
    }

    let catalog_for_init = catalog.clone();
    let (mut grids, initial_idx) = tokio::task::spawn_blocking(move || {
        let _prio = super::BgThreadPriorityGuard::enter();
        let g = load_disk_cache();
        let idx = if !g.is_empty() {
            Some(IconTemplateIndex::build_from_grids(&catalog_for_init, &g))
        } else {
            None
        };
        (g, idx)
    })
    .await
    .unwrap_or_default();

    // Immediately publish cached templates so runtime has 0ms wait on subsequent launches
    if let Some(idx) = initial_idx {
        if let Ok(mut g) = global_store().write() {
            *g = Arc::new(idx);
        }
    }

    // Collect unique missing icon URLs
    let mut missing: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for item in catalog.values() {
        let url = item.icon_url.trim();
        if !url.is_empty()
            && !grids.contains_key(url)
            && seen.insert(url.to_string())
        {
            missing.push(url.to_string());
        }
    }

    if missing.is_empty() {
        tracing::info!(
            "Official icon template index ready from cache ({} augments)",
            loaded_template_count()
        );
        return;
    }

    tracing::info!(
        "Building official augment icon templates ({} missing URLs)...",
        missing.len()
    );
    let sem = Arc::new(tokio::sync::Semaphore::new(8));
    let mut join_set = tokio::task::JoinSet::new();
    for url in missing {
        let c = client.clone();
        let s = Arc::clone(&sem);
        join_set.spawn(async move {
            let Ok(_permit) = s.acquire_owned().await else {
                return (url, None);
            };
            let bytes = match c
                .get(&url)
                .timeout(std::time::Duration::from_secs(10))
                .send()
                .await
            {
                Ok(resp) if resp.status().is_success() => resp.bytes().await.ok(),
                _ => None,
            };
            let grid = match bytes {
                Some(b) => {
                    let url_for_cache = url.clone();
                    tokio::task::spawn_blocking(move || {
                        let _prio = super::BgThreadPriorityGuard::enter();
                        crate::sources::icon_cache::persist_icon_bytes_if_missing(
                            &url_for_cache,
                            &b,
                        );
                        png_bytes_to_template_grid(&b)
                    })
                    .await
                    .ok()
                    .flatten()
                }
                None => None,
            };
            (url, grid)
        });
    }

    let mut added = 0usize;
    while let Some(res) = join_set.join_next().await {
        if let Ok((url, Some(grid))) = res {
            grids.insert(url, grid);
            added += 1;
        }
    }

    if added > 0 {
        let idx = IconTemplateIndex::build_from_grids(&catalog, &grids);
        let count = idx.total_augments;
        if let Ok(mut g) = global_store().write() {
            *g = Arc::new(idx);
        }
        let grids_save = grids;
        let _ = tokio::task::spawn_blocking(move || {
            let _prio = super::BgThreadPriorityGuard::enter();
            save_disk_cache(&grids_save);
        })
        .await;
        tracing::info!(
            "Official augment icon templates updated (+{added} icons, {count} augments indexed)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_pattern_grid(mode: u8) -> [u8; TEMPLATE_LEN] {
        let mut g = [10u8; TEMPLATE_LEN];
        for y in 0..TEMPLATE_DIM {
            for x in 0..TEMPLATE_DIM {
                let v = match mode {
                    0 => {
                        // Diagonal slash
                        if (x as i32 - y as i32).abs() <= 3 { 220 } else { 10 }
                    }
                    1 => {
                        // Full-span ring touching 0..31 edges (matching tight-bbox PNG templates)
                        let dx = x as f32 - 15.5;
                        let dy = y as f32 - 15.5;
                        let r2 = dx * dx + dy * dy;
                        if (100.0..=245.0).contains(&r2) { 210 } else { 10 }
                    }
                    _ => {
                        // Horizontal bar
                        if (12..=19).contains(&y) { 215 } else { 10 }
                    }
                };
                g[y * TEMPLATE_DIM + x] = v;
            }
        }
        g
    }

    fn grid_to_bgra(grid: &[u8; TEMPLATE_LEN]) -> BgraImage {
        // Embed 32x32 pattern centered inside a 64x64 dark BGRA card crop
        let w = 64usize;
        let h = 64usize;
        let mut data = vec![0u8; w * h * 4];
        for i in 0..(w * h) {
            data[i * 4] = 20;
            data[i * 4 + 1] = 16;
            data[i * 4 + 2] = 6;
            data[i * 4 + 3] = 255;
        }
        for y in 0..TEMPLATE_DIM {
            for x in 0..TEMPLATE_DIM {
                let v = grid[y * TEMPLATE_DIM + x];
                let idx = ((y + 16) * w + (x + 16)) * 4;
                data[idx] = v;
                data[idx + 1] = v;
                data[idx + 2] = v;
                data[idx + 3] = 255;
            }
        }
        BgraImage {
            width: w,
            height: h,
            data,
        }
    }

    #[test]
    fn icon_ncc_recovers_unique_icon_directly() {
        let mut cat = HashMap::new();
        for (id, name, url) in [
            (1333, "逃跑计划", "https://img/escape.png"),
            (1390, "超凡邪恶", "https://img/evil.png"),
            (3132, "王冠之重", "https://img/crown.png"),
        ] {
            cat.insert(
                id,
                AugmentCatalogItem {
                    id,
                    name: name.into(),
                    name_en: name.into(),
                    level: "kSilver".into(),
                    level_zh: "白银".into(),
                    tooltip: String::new(),
                    icon_url: url.into(),
                    small_icon_url: url.into(),
                },
            );
        }
        let mut grids = HashMap::new();
        let g0 = make_pattern_grid(0);
        let g1 = make_pattern_grid(1);
        let g2 = make_pattern_grid(2);
        grids.insert("https://img/escape.png".to_string(), g0);
        grids.insert("https://img/evil.png".to_string(), g1);
        grids.insert("https://img/crown.png".to_string(), g2);

        let idx = IconTemplateIndex::build_from_grids(&cat, &grids);
        let query = grid_to_bgra(&g1);
        match idx.match_bgra(&query) {
            IconMatchOutcome::UniqueDirect {
                augment_id,
                score,
                margin,
            } => {
                assert_eq!(augment_id, 1390);
                assert!(score > 0.90, "score={score}");
                assert!(margin > 0.20, "margin={margin}");
            }
            other => panic!("expected UniqueDirect, got {other:?}"),
        }
    }

    #[test]
    fn icon_ncc_returns_candidate_pool_for_shared_icon_group() {
        let mut cat = HashMap::new();
        for (id, name) in [(101, "神圣干预"), (102, "星界躯体")] {
            cat.insert(
                id,
                AugmentCatalogItem {
                    id,
                    name: name.into(),
                    name_en: name.into(),
                    level: "kGold".into(),
                    level_zh: "黄金".into(),
                    tooltip: String::new(),
                    icon_url: "https://img/shared.png".into(),
                    small_icon_url: "https://img/shared.png".into(),
                },
            );
        }
        let mut grids = HashMap::new();
        let g1 = make_pattern_grid(1);
        grids.insert("https://img/shared.png".to_string(), g1);

        let idx = IconTemplateIndex::build_from_grids(&cat, &grids);
        let query = grid_to_bgra(&g1);
        match idx.match_bgra(&query) {
            IconMatchOutcome::CandidatePool {
                augment_ids,
                top_score,
            } => {
                assert_eq!(augment_ids, vec![101, 102]);
                assert!(top_score > 0.90);
            }
            other => panic!("expected CandidatePool, got {other:?}"),
        }
    }
}
