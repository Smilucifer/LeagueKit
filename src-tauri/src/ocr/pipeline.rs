//! End-to-end augment & champion-select OCR orchestration: capture -> prefilter ->
//! PP-OCRv5 primary + batched PP-OCRv4 catalog cross-check -> icon NCC recovery -> bonus body OCR.

use super::capture::{
    capture_augment_title_strip, capture_bgra_rect_raw, capture_bgra_rects_batched_with_sig,
    BgThreadPriorityGuard,
};
use super::geometry::{
    augment_bonus_crop_rects, augment_icon_crop_rects, rects_from_norm_raw,
    CHAMP_CARD_CROP_NORM_2, CHAMP_CARD_CROP_NORM_3,
};
use super::icon_match;
use super::matcher::{
    empty_ocr_slots, match_augment_from_text, match_augment_from_text_in_subset,
    match_champion_from_text,
};
use super::paddle;
use super::preprocess::{
    crop_bgra_subimage, extract_adaptive_title_crop_ex, extract_if_augment_title_crop,
    extract_multiline_text_crops, BgraImage, StripFingerprint,
};
use super::scoring::{
    merge_text_and_icon_matches, resolve_ocr_slots_with_prematched, OcrAugmentResultEvent,
};
use super::tactics::LiveTeamTactics;
use crate::lcu::now_ms;
use crate::overlay::{ScreenRect, SpecialBuildRule};
use crate::sources::aramkit::BigDataStageSnapshot;
use crate::sources::ddragon::DDragonCatalog;
use crate::sources::hex101::{AugmentCatalogItem, HexDataSnapshot, HexHeroBuildDetail};
use std::collections::HashMap;
use std::time::Instant;

/// Non-regressing multi-frame merger for pre-pick ARAM/KIWI champion cards:
/// - Same layout length: heals missing (`<= 0`) slots without overwriting valid IDs or introducing duplicates.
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
///   for a delayed 3rd card, skipping ONNX inference completely whenever the perceptual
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
        let rects = rects_from_norm_raw(lobby_rect, norms);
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
        let rects = rects_from_norm_raw(lobby_rect, &CHAMP_CARD_CROP_NORM_3);
        let Ok((raw_imgs, _)) = capture_bgra_rects_batched_with_sig(&rects) else {
            return (Vec::new(), prev_fp);
        };
        let cur_fp = StripFingerprint::from_crops(&raw_imgs);
        if prev_fp.is_some_and(|pf| pf.is_similar_to(&cur_fp)) {
            return (Vec::new(), prev_fp);
        }
        let Ok((texts, _engine)) = recognize_captured_title_imgs(&raw_imgs, true, true) else {
            return (Vec::new(), None);
        };
        let three = match_texts(&texts, 3);
        if !three.is_empty() {
            return (three, Some(cur_fp));
        }
        // If 2 of 3 positions already matched on the 3-card strip, a 3-card layout is actively
        // flipping in or partially occluded -> do NOT lock `cur_fp`, retry cleanly on the next tick.
        let partial_three = match_texts(&texts, 2);
        let next_fp = if partial_three.is_empty() {
            Some(cur_fp)
        } else {
            None
        };
        return (Vec::new(), next_fp);
    }

    // Initial reveal: capture the union strip of 2-card & 3-card title boxes in a SINGLE DXGI/GDI capture!
    let rects_2 = rects_from_norm_raw(lobby_rect, &CHAMP_CARD_CROP_NORM_2);
    let rects_3 = rects_from_norm_raw(lobby_rect, &CHAMP_CARD_CROP_NORM_3);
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
    let two = recognize_captured_title_imgs(&imgs_2, true, true)
        .map(|(texts, _)| match_texts(&texts, 2))
        .unwrap_or_default();
    if two.iter().filter(|&&id| id > 0).count() == 2 {
        return (two, None);
    }
    // Fallback: 3-card blessed layout sliced from the SAME already-captured frame (zero extra capture!)
    let imgs_3 = slice_rects(&rects_3);
    let three = recognize_captured_title_imgs(&imgs_3, true, true)
        .map(|(texts, _)| match_texts(&texts, 2))
        .unwrap_or_default();
    if three.iter().filter(|&&id| id > 0).count() >= 2 {
        return (three, None);
    }
    (two, None)
}

/// Batched catalog-aware PP-OCRv4 cross-verification for weak (`score < 0.85`) augment slots.
/// Runs at most 1 batched call on adaptive crops + 1 batched raw-crop retry (0ms when all slots >= 0.85).
fn refine_augment_slots_with_v4<'a>(
    raw_crops: &[BgraImage],
    prepared_crops: &[BgraImage],
    found_bands: &[bool],
    texts: &mut [String],
    matches: &mut [Option<(&'a AugmentCatalogItem, f64)>],
    catalog: &'a HashMap<u32, AugmentCatalogItem>,
) {
    let Some(engine) = paddle::global_engine() else {
        return;
    };
    if engine.secondary().is_none() {
        return;
    }
    let weak_indices: Vec<usize> = (0..texts.len())
        .filter(|&i| {
            matches
                .get(i)
                .and_then(|m| *m)
                .map(|(_, sc)| sc < 0.85)
                .unwrap_or(true)
        })
        .collect();
    if weak_indices.is_empty() {
        return;
    }

    let prep_pairs: Vec<(usize, BgraImage)> = weak_indices
        .iter()
        .filter_map(|&i| prepared_crops.get(i).cloned().map(|img| (i, img)))
        .collect();
    let prep_batch: Vec<BgraImage> = prep_pairs.iter().map(|(_, img)| img.clone()).collect();
    let mut retry_raw_indices: Vec<usize> = Vec::new();
    if let Some(v4_out) = engine.recognize_secondary_batch(&prep_batch, paddle::REC_TITLE_MAX_W) {
        for (&(slot_idx, _), (cand, _)) in prep_pairs.iter().zip(v4_out) {
            let mut strong = false;
            if !cand.trim().is_empty() {
                if let Some((meta, sc)) = match_augment_from_text(&cand, catalog) {
                    let cur_sc = matches[slot_idx].map(|(_, s)| s).unwrap_or(0.0);
                    if sc > cur_sc + 1e-6 {
                        texts[slot_idx] = cand;
                        matches[slot_idx] = Some((meta, sc));
                    }
                    strong = matches[slot_idx].is_some_and(|(_, s)| s >= 0.85);
                } else if texts[slot_idx].trim().is_empty() {
                    texts[slot_idx] = cand;
                }
            }
            if !strong && found_bands.get(slot_idx).copied().unwrap_or(false) {
                retry_raw_indices.push(slot_idx);
            }
        }
    }

    if !retry_raw_indices.is_empty() {
        let raw_pairs: Vec<(usize, BgraImage)> = retry_raw_indices
            .iter()
            .filter_map(|&i| raw_crops.get(i).cloned().map(|img| (i, img)))
            .collect();
        let raw_batch: Vec<BgraImage> = raw_pairs.iter().map(|(_, img)| img.clone()).collect();
        if let Some(v4_raw_out) = engine.recognize_secondary_batch(&raw_batch, paddle::REC_TITLE_MAX_W) {
            for (&(slot_idx, _), (cand, _)) in raw_pairs.iter().zip(v4_raw_out) {
                if cand.trim().is_empty() {
                    continue;
                }
                if let Some((meta, sc)) = match_augment_from_text(&cand, catalog) {
                    let cur_sc = matches[slot_idx].map(|(_, s)| s).unwrap_or(0.0);
                    if sc > cur_sc + 1e-6 {
                        texts[slot_idx] = cand;
                        matches[slot_idx] = Some((meta, sc));
                    }
                } else if texts[slot_idx].trim().is_empty() {
                    texts[slot_idx] = cand;
                }
            }
        }
    }
}

pub(super) fn match_augment_texts<'a>(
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
    allow_zero_text_recovery: bool,
) -> Vec<Option<(u32, f64)>> {
    let mut overrides = vec![None; chosen_texts.len()];
    let icon_index = icon_match::global_index();
    if icon_index.groups.is_empty() {
        return overrides;
    }

    let matched_any = text_matches.iter().any(|m| m.is_some());
    if !matched_any && !allow_zero_text_recovery {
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

/// Per-watcher cache of card-body bonus PaddleOCR text keyed by `(slot_index, matched_augment_id)`.
/// Eliminates redundant bonus-zone captures & ONNX passes while cards stay unchanged.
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
/// 4) Per-`(slot, augment_id)` bonus PaddleOCR cache so card bodies are OCR'd ONCE per unique card!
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
    let default_source = paddle::global_engine()
        .map(|e| e.source_label())
        .unwrap_or("paddle-loading");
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
            let mut prepared_imgs: Vec<BgraImage> = Vec::with_capacity(raw_3.len());
            let mut found_bands: Vec<bool> = Vec::with_capacity(raw_3.len());
            for (i, opt_img) in prep_3.iter().enumerate() {
                if let Some(cropped) = opt_img {
                    prepared_imgs.push(cropped.clone());
                    found_bands.push(true);
                } else {
                    // Even if a single slot (e.g. hovered/shimmering middle card) tripped the strict
                    // dark/bright prefilter ratio, still try adaptive title cropping + raw retry.
                    let (cropped, found) = extract_adaptive_title_crop_ex(&raw_3[i]);
                    prepared_imgs.push(cropped);
                    found_bands.push(found);
                }
            }
            match recognize_prepared_title_imgs(&raw_3, &prepared_imgs, &found_bands, false) {
                Ok((mut t, e)) => {
                    let mut m = match_augment_texts(&t, &hex_data.catalog);
                    refine_augment_slots_with_v4(
                        &raw_3,
                        &prepared_imgs,
                        &found_bands,
                        &mut t,
                        &mut m,
                        &hex_data.catalog,
                    );
                    let h = count_unique_matches(&m);
                    (t, m, e, h)
                }
                Err(err) => {
                    if silent_probe {
                        // Cards were visually detected (`card_like_3 >= 2`) but OCR errored:
                        // never lock `fp_3` onto a failed card frame so the next probe retries.
                        return (None, None, None);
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
                        None,
                        None,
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
        let (prepared_3, found_3): (Vec<BgraImage>, Vec<bool>) =
            raw_3.iter().map(extract_adaptive_title_crop_ex).unzip();
        let (mut t3, eng) = match recognize_prepared_title_imgs(&raw_3, &prepared_3, &found_3, false) {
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
                    None,
                    None,
                );
            }
        };
        let mut m3 = match_augment_texts(&t3, &hex_data.catalog);
        refine_augment_slots_with_v4(
            &raw_3,
            &prepared_3,
            &found_3,
            &mut t3,
            &mut m3,
            &hex_data.catalog,
        );
        let h3 = count_unique_matches(&m3);
        // Gate 4-card probe strictly: only probe 4-card when 3-card matched < 2 cards!
        (t3, m3, eng, h3, h3 < 2, None)
    };

    // Probe 4-choice layout from the SAME already-captured strip only when 3-card matched < 2 cards
    let (chosen_texts, chosen_matches, card_count) = if try_4_card {
        let (prepared_4, found_4): (Vec<BgraImage>, Vec<bool>) = if let Some(ref prep_4) = prepared_4_opt {
            let mut prepared_imgs: Vec<BgraImage> = Vec::with_capacity(raw_4.len());
            let mut found_bands: Vec<bool> = Vec::with_capacity(raw_4.len());
            for (i, opt_img) in prep_4.iter().enumerate() {
                if let Some(cropped) = opt_img {
                    prepared_imgs.push(cropped.clone());
                    found_bands.push(true);
                } else {
                    let (cropped, found) = extract_adaptive_title_crop_ex(&raw_4[i]);
                    prepared_imgs.push(cropped);
                    found_bands.push(found);
                }
            }
            (prepared_imgs, found_bands)
        } else {
            raw_4.iter().map(extract_adaptive_title_crop_ex).unzip()
        };
        match recognize_prepared_title_imgs(&raw_4, &prepared_4, &found_4, false) {
            Ok((mut texts_4, _)) => {
                let mut matches_4 = match_augment_texts(&texts_4, &hex_data.catalog);
                refine_augment_slots_with_v4(
                    &raw_4,
                    &prepared_4,
                    &found_4,
                    &mut texts_4,
                    &mut matches_4,
                    &hex_data.catalog,
                );
                let hits_4 = count_unique_matches(&matches_4);
                // Switch to 4-card when it strictly beats 3-card with >= 3 hits OR gets >= 2 hits
                // while 3-card hit nothing (so a partially occluded 4-card encounter never collapses
                // into 3-card mode where the middle box lands in the center gap).
                if (hits_4 >= 3 && hits_4 > hits_3) || (hits_4 >= 2 && hits_3 == 0) {
                    (texts_4, matches_4, 4usize)
                } else {
                    (texts_3, matches_3, 3usize)
                }
            }
            Err(err) if hits_3 == 0 && !silent_probe => {
                let empty = [String::new(), String::new(), String::new(), String::new()];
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
                        card_count: 4,
                        slots: empty_ocr_slots(&empty),
                    }),
                    None,
                    None,
                );
            }
            Err(_) => (texts_3, matches_3, 3usize),
        }
    } else {
        (texts_3, matches_3, 3usize)
    };

    let active_fp = if card_count == 4 { fp_4 } else { fp_3 };
    let active_sig = active_fp.to_u64_sig();

    // Channel 2: Official large_Icon template recovery for any missed or low-confidence slot (batched single capture)
    // Empty frames already exited early above when `use_prefilter == true`, so allowing zero-text
    // icon recovery here rescues active card frames where text OCR failed all slots at 0ms idle cost.
    let icon_overrides = recover_weak_slots_with_icons(
        rect,
        card_count,
        &chosen_texts,
        &chosen_matches,
        &hex_data.catalog,
        true,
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
        // Card-like bands were present on screen (prefilter passed), yet < 2 cards matched
        // (e.g. flip-in animation, cursor hover, or transient flash): do NOT lock `active_fp`,
        // otherwise subsequent silent probes would skip OCR for the entire round.
        return (None, None, None);
    }

    // Secondary bonus-zone PaddleOCR (pure-Rust horizontal projection line split + single batched ORT call):
    // ONLY capture & OCR slots whose `(slot_idx, augment_id)` is NOT already cached in `bonus_cache`.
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
            if let Ok(ocr_out) = recognize_bonus_rects_paddle(&uncached_rects) {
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

/// raw-crop retry and v4 fallback whenever any single card returns empty or low confidence.
fn recognize_title_rects(
    rects: &[ScreenRect],
    adaptive_crop: bool,
) -> Result<(Vec<String>, &'static str), String> {
    let (raw_imgs, _) = capture_bgra_rects_batched_with_sig(rects)?;
    recognize_captured_title_imgs(&raw_imgs, adaptive_crop, true)
}

fn recognize_captured_title_imgs(
    raw_imgs: &[BgraImage],
    adaptive_crop: bool,
    allow_secondary: bool,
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

    recognize_prepared_title_imgs(raw_imgs, &prepared, &found_bands, allow_secondary)
}

fn recognize_prepared_title_imgs(
    raw_imgs: &[BgraImage],
    prepared: &[BgraImage],
    found_bands: &[bool],
    allow_secondary: bool,
) -> Result<(Vec<String>, &'static str), String> {
    let _prio_guard = BgThreadPriorityGuard::enter();

    let Some(engine) = paddle::global_engine() else {
        let st = paddle::status_snapshot(0);
        if st.downloading {
            return Err("PaddleOCR 模型正在初始化，请稍候…".to_string());
        }
        return Err(
            st.last_error
                .map(|e| format!("PaddleOCR 未就绪（{e}）"))
                .unwrap_or_else(|| "PaddleOCR 引擎尚未就绪，请在设置页点击「重新体检」重试".to_string()),
        );
    };

    let batch = engine.recognize_primary_batch(prepared, paddle::REC_TITLE_MAX_W);
    let mut texts = Vec::with_capacity(batch.len());
    for (i, (mut txt, mut conf)) in batch.into_iter().enumerate() {
        // Only retry on raw_imgs[i] when adaptive_crop actually cropped a sub-band;
        // if no bright title band existed, prepared[i] is already the full-height crop.
        if found_bands.get(i).copied().unwrap_or(false) && (txt.is_empty() || conf < 0.72) {
            if let Ok((retry_txt, retry_conf)) =
                engine.recognize_primary_single(&raw_imgs[i], paddle::REC_TITLE_MAX_W)
            {
                if !retry_txt.is_empty() && (txt.is_empty() || retry_conf > conf) {
                    txt = retry_txt;
                    conf = retry_conf;
                }
            }
        }
        // Secondary v4 cross-check when primary returned empty or weak confidence (e.g. ChampSelect cards)
        if allow_secondary && (txt.is_empty() || conf < 0.72) && engine.secondary().is_some() {
            if let Some((v4_txt, v4_conf)) =
                engine.recognize_secondary_single(&prepared[i], paddle::REC_TITLE_MAX_W)
            {
                if !v4_txt.is_empty() && (txt.is_empty() || v4_conf > conf + 0.05) {
                    txt = v4_txt;
                    conf = v4_conf;
                }
            }
            if found_bands.get(i).copied().unwrap_or(false) && (txt.is_empty() || conf < 0.72) {
                if let Some((v4_txt, v4_conf)) =
                    engine.recognize_secondary_single(&raw_imgs[i], paddle::REC_TITLE_MAX_W)
                {
                    if !v4_txt.is_empty() && (txt.is_empty() || v4_conf > conf + 0.05) {
                        txt = v4_txt;
                    }
                }
            }
        }
        texts.push(txt);
    }
    Ok((texts, engine.source_label()))
}

/// Multi-line bonus body text recognizer powered purely by PaddleOCR:
/// Splits each card's dark body box into bright/colored text lines via horizontal brightness
/// projection and runs ONE batched ONNX Runtime inference across all lines.
fn recognize_bonus_rects_paddle(rects: &[ScreenRect]) -> Result<Vec<String>, String> {
    let _prio_guard = BgThreadPriorityGuard::enter();
    let Some(engine) = paddle::global_engine() else {
        return Ok(vec![String::new(); rects.len()]);
    };
    let (imgs, _) = capture_bgra_rects_batched_with_sig(rects)?;
    let mut all_lines: Vec<BgraImage> = Vec::new();
    let mut line_owners: Vec<usize> = Vec::new();
    for (slot_idx, img) in imgs.iter().enumerate() {
        for line_crop in extract_multiline_text_crops(img) {
            all_lines.push(line_crop);
            line_owners.push(slot_idx);
        }
    }
    let mut slot_lines: Vec<Vec<String>> = vec![Vec::new(); imgs.len()];
    if !all_lines.is_empty() {
        // Bucket lines by scaled width (<=256 vs >256) so one long line doesn't pad all short lines to 512.
        let mut short_imgs: Vec<BgraImage> = Vec::new();
        let mut short_pos: Vec<usize> = Vec::new();
        let mut long_imgs: Vec<BgraImage> = Vec::new();
        let mut long_pos: Vec<usize> = Vec::new();
        for (pos, crop) in all_lines.into_iter().enumerate() {
            let est_w = if crop.height > 0 {
                ((paddle::REC_IMG_H as f32) * (crop.width as f32) / (crop.height as f32)).ceil() as usize
            } else {
                0
            };
            if est_w <= 256 {
                short_pos.push(pos);
                short_imgs.push(crop);
            } else {
                long_pos.push(pos);
                long_imgs.push(crop);
            }
        }
        let mut recognized: Vec<(String, f32)> = vec![(String::new(), 0.0); line_owners.len()];
        if !short_imgs.is_empty() {
            for (pos, res) in short_pos
                .into_iter()
                .zip(engine.recognize_primary_batch(&short_imgs, 256))
            {
                recognized[pos] = res;
            }
        }
        if !long_imgs.is_empty() {
            for (pos, res) in long_pos
                .into_iter()
                .zip(engine.recognize_primary_batch(&long_imgs, paddle::REC_BONUS_MAX_W))
            {
                recognized[pos] = res;
            }
        }
        for ((txt, conf), owner) in recognized.into_iter().zip(line_owners) {
            let trimmed = txt.trim();
            if !trimmed.is_empty() && conf >= 0.45 {
                slot_lines[owner].push(trimmed.to_string());
            }
        }
    }
    Ok(slot_lines.into_iter().map(|lines| lines.join("\n")).collect())
}
