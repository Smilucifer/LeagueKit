//! End-to-end augment & champion-select OCR orchestration: capture -> prefilter ->
//! PP-OCRv5 primary + batched PP-OCRv4 catalog cross-check -> icon NCC recovery -> bonus body OCR.

use super::capture::{
    capture_augment_title_strip, capture_bgra_rect_raw, capture_bgra_rects_batched_with_sig,
    OcrThreadPriorityGuard,
};
use super::geometry::{
    augment_icon_crop_rects, rects_from_norm_raw,
    CHAMP_CARD_CROP_NORM_2, CHAMP_CARD_CROP_NORM_3,
};
use super::icon_match;
use super::matcher::{
    empty_ocr_slots, match_augment_from_text_in_subset, match_champion_from_text,
    rank_augment_text, AugmentMatch,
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
    let _prio_guard = OcrThreadPriorityGuard::enter();
    if ddragon.champions.is_empty() {
        return (Vec::new(), prev_fp);
    }
    let resolve = |two: &[BgraImage], three: &[BgraImage]| -> Result<Vec<i64>, String> {
        let engine = title_engine()?;
        recognize_champion_layouts(two, three, ddragon, engine.secondary().is_some(), |imgs, secondary| {
            let model = if secondary { engine.secondary() } else { engine.primary() };
            model.ok_or("PaddleOCR 引擎未就绪")?.recognize_bgra_batch(imgs, paddle::REC_TITLE_MAX_W)
        })
    };

    // Repair a partial three-card layout without probing the two-card positions.
    if existing.len() == 3 && existing.iter().any(|&id| id <= 0) {
        let rects = rects_from_norm_raw(lobby_rect, &CHAMP_CARD_CROP_NORM_3);
        let ids = capture_bgra_rects_batched_with_sig(&rects)
            .and_then(|(imgs, _)| resolve(&[], &imgs))
            .unwrap_or_default();
        return (ids, None);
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
        let Ok(three) = resolve(&[], &raw_imgs) else {
            return (Vec::new(), None);
        };
        let valid = three.iter().filter(|&&id| id > 0).count();
        if valid == 3 {
            return (three, Some(cur_fp));
        }
        // Two matches may mean an in-progress card flip. Retry next tick.
        return (Vec::new(), (valid < 2).then_some(cur_fp));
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

    let ids = resolve(&slice_rects(&rects_2), &slice_rects(&rects_3)).unwrap_or_default();
    (ids, None)
}

type AugmentTitles<'a> = (Vec<String>, Vec<Option<AugmentMatch<'a>>>, &'static str);

/// Keep catalog confidence separate from the recognizer's per-character confidence.
fn recognize_augment_titles<'a>(
    raw: &[BgraImage],
    prepared: &[BgraImage],
    found: &[bool],
    catalog: &'a HashMap<u32, AugmentCatalogItem>,
) -> Result<AugmentTitles<'a>, String> {
    let engine = title_engine()?;
    let mut batch = engine.recognize_primary_batch(prepared, paddle::REC_TITLE_MAX_W)?;
    retry_weak_titles(&mut batch, raw, prepared, found, false, |imgs, _| {
        engine.recognize_primary_batch(imgs, paddle::REC_TITLE_MAX_W)
    })?;
    let mut texts: Vec<_> = batch.into_iter().map(|(t, _)| t).collect();
    let mut matches = match_augment_texts(&texts, catalog);
    if let Some(secondary) = engine.secondary() {
        // At most two v4 calls: one adaptive batch, then only still-weak, actually cropped slots.
        for (imgs, raw_pass) in [(prepared, false), (raw, true)] {
            let slots: Vec<_> = (0..matches.len())
                .filter(|&i| matches[i].as_ref().is_none_or(|m| m.score < 0.85))
                .filter(|&i| !raw_pass || found[i])
                .collect();
            if slots.is_empty() {
                break;
            }
            let crops: Vec<_> = slots.iter().map(|&i| imgs[i].clone()).collect();
            let results = secondary.recognize_bgra_batch(&crops, paddle::REC_TITLE_MAX_W)?;
            for (i, (candidate, _)) in slots.into_iter().zip(results) {
                let next = rank_augment_text(&candidate, catalog, None, 0.56);
                let current_score = matches[i].as_ref().map_or(0.0, |m| m.score);
                if next.as_ref().is_some_and(|m| m.score > current_score) {
                    matches[i] = next;
                    texts[i] = candidate;
                } else if texts[i].trim().is_empty() {
                    texts[i] = candidate;
                }
            }
        }
    }
    Ok((texts, matches, engine.source_label()))
}

pub(super) fn match_augment_texts<'a>(
    texts: &[String],
    catalog: &'a HashMap<u32, AugmentCatalogItem>,
) -> Vec<Option<AugmentMatch<'a>>> {
    texts.iter().map(|t| rank_augment_text(t, catalog, None, 0.56)).collect()
}

pub(super) fn text_matches_for_merge<'a>(
    ranked: &[Option<AugmentMatch<'a>>],
    icons: &[Option<(u32, f64)>],
) -> Vec<Option<(&'a AugmentCatalogItem, f64)>> {
    ranked.iter().enumerate().map(|(i, entry)| {
        entry.as_ref()?.text_before_icon_merge(icons.get(i).copied().flatten())
    }).collect()
}

fn count_unique_matches(matches: &[Option<AugmentMatch<'_>>]) -> usize {
    matches.iter().flatten().map(|m| m.item.id).collect::<std::collections::HashSet<_>>().len()
}

/// Channel 2 official icon template recovery:
/// Capture missed, weak and ambiguous slots together. Distinct clean hits need no extra capture.
fn recover_weak_slots_with_icons(
    game_rect: ScreenRect,
    card_count: usize,
    chosen_texts: &[String],
    text_matches: &[Option<AugmentMatch<'_>>],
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
        let needs_check = text_matches[i].as_ref().is_none_or(AugmentMatch::needs_icon);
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

pub type ConfirmedSlot = (u32, String, f64);
type IncrementalPlan = (Vec<Option<ConfirmedSlot>>, Vec<usize>);
type IncrementalTitles<'a> = (
    Vec<String>,
    Vec<Option<AugmentMatch<'a>>>,
    &'static str,
    usize,
    Vec<usize>,
);

/// Previously confirmed title slots eligible for zero-OCR reuse when their title crop
/// fingerprint is unchanged in the current frame (e.g. non-rerolled cards during a reroll).
#[derive(Debug, Clone)]
pub struct SlotReuseHint {
    pub prev_fp: StripFingerprint,
    pub card_count: usize,
    /// Confirmed `(augment_id, raw_text, match_confidence)` per slot; `None` forces fresh OCR.
    pub confirmed: Vec<Option<ConfirmedSlot>>,
}

/// Pure slot-partition planner for incremental reroll OCR:
/// returns `Some((reused_slots, dirty_indices))` only when >=2 confirmed slots have matching
/// fingerprints and >=1 slot still needs fresh OCR.
pub(super) fn plan_incremental_slots(
    hint: &SlotReuseHint,
    active_fp: StripFingerprint,
    catalog: &HashMap<u32, AugmentCatalogItem>,
) -> Option<IncrementalPlan> {
    let n = hint.card_count;
    if !matches!(n, 3 | 4)
        || hint.confirmed.len() != n
        || usize::from(hint.prev_fp.card_count) != n
        || usize::from(active_fp.card_count) != n
    {
        return None;
    }
    let mut reused: Vec<Option<ConfirmedSlot>> = vec![None; n];
    let mut dirty_indices: Vec<usize> = Vec::new();
    let mut reused_count = 0usize;

    for i in 0..n {
        if let Some((id, ref prev_text, prev_conf)) = hint.confirmed[i] {
            if prev_conf.is_finite()
                && prev_conf >= 0.85
                && hint.prev_fp.slot_similar(&active_fp, i)
                && catalog.contains_key(&id)
            {
                reused[i] = Some((id, prev_text.clone(), prev_conf));
                reused_count += 1;
                continue;
            }
        }
        dirty_indices.push(i);
    }

    if reused_count < 2 || dirty_indices.is_empty() {
        return None;
    }
    Some((reused, dirty_indices))
}

fn try_incremental_slot_recognition<'a>(
    hint: &SlotReuseHint,
    raw_3: &[BgraImage],
    raw_4: &[BgraImage],
    fp_3: StripFingerprint,
    fp_4: StripFingerprint,
    catalog: &'a HashMap<u32, AugmentCatalogItem>,
) -> Option<Result<IncrementalTitles<'a>, String>> {
    let (active_raw, active_fp) = if hint.card_count == 4 {
        (raw_4, fp_4)
    } else {
        (raw_3, fp_3)
    };
    if active_raw.len() != hint.card_count {
        return None;
    }
    let (reused, dirty_indices) = plan_incremental_slots(hint, active_fp, catalog)?;
    let n = active_raw.len();
    let mut texts: Vec<String> = vec![String::new(); n];
    let mut matches: Vec<Option<AugmentMatch<'a>>> = vec![None; n];
    for (i, entry) in reused.into_iter().enumerate() {
        if let Some((id, prev_text, prev_conf)) = entry {
            if let Some(item) = catalog.get(&id) {
                texts[i] = prev_text;
                matches[i] = Some(AugmentMatch::confirmed(item, prev_conf));
            }
        }
    }

    let dirty_raw: Vec<BgraImage> = dirty_indices.iter().map(|&i| active_raw[i].clone()).collect();
    let mut dirty_prepared: Vec<BgraImage> = Vec::with_capacity(dirty_raw.len());
    let mut dirty_found: Vec<bool> = Vec::with_capacity(dirty_raw.len());
    for img in &dirty_raw {
        if let Some(cropped) = extract_if_augment_title_crop(img) {
            dirty_prepared.push(cropped);
            dirty_found.push(true);
        } else {
            let (cropped, found) = extract_adaptive_title_crop_ex(img);
            dirty_prepared.push(cropped);
            dirty_found.push(found);
        }
    }

    let res = recognize_augment_titles(&dirty_raw, &dirty_prepared, &dirty_found, catalog).map(
        |(dirty_texts, dirty_matches, engine_source)| {
            for ((&slot_i, txt), matched) in
                dirty_indices.iter().zip(dirty_texts).zip(dirty_matches)
            {
                texts[slot_i] = txt;
                matches[slot_i] = matched;
            }
            (texts, matches, engine_source, n, dirty_indices)
        },
    );
    Some(res)
}

/// Performance-optimized augment OCR supporting:
/// 1) Single GPU/GDI unified capture for BOTH 3-card and 4-card title layouts,
/// 2) Perceptual inner-crop `StripFingerprint` static-frame skip (immune to 3D fountain/shimmer background),
/// 3) Zero-duplicate adaptive title pre-filter when `silent_probe == true`,
/// 4) Return title results immediately. The watcher fills in bonus text asynchronously.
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
) -> (Option<OcrAugmentResultEvent>, Option<StripFingerprint>, Option<u64>) {
    let (ev, fp, sig, _) = run_native_augment_ocr_incremental(
        game_rect,
        hex_data,
        hero_champion_id,
        hero_build,
        owned_item_ids,
        tactics,
        special_rules,
        current_round,
        big_data,
        ddragon,
        prev_fp,
        prev_strip_sig,
        allow_skip_if_unchanged,
        empty_mode,
        None,
    );
    (ev, fp, sig)
}

/// Same as `run_native_augment_ocr_ex`, plus optional per-slot incremental reuse so rerolling one
/// card only runs ONNX inference on the changed/rerolled slot(s) instead of all 3/4 cards.
#[allow(clippy::too_many_arguments)]
pub fn run_native_augment_ocr_incremental(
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
    reuse_hint: Option<&SlotReuseHint>,
) -> (
    Option<OcrAugmentResultEvent>,
    Option<StripFingerprint>,
    Option<u64>,
    bool,
) {
    let _prio_guard = OcrThreadPriorityGuard::enter();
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
            return (None, prev_fp, prev_strip_sig, false);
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
            false,
        );
    };

    let (raw_3, raw_4) = match capture_augment_title_strip(rect) {
        Ok(v) => v,
        Err(err) => {
            if silent_probe {
                return (None, prev_fp, prev_strip_sig, false);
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
                false,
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
                return (None, Some(pf), Some(pf.to_u64_sig()), false);
            }
        } else if prev_strip_sig == Some(fp_3.to_u64_sig()) {
            return (None, Some(fp_3), Some(fp_3.to_u64_sig()), false);
        }
    }

    // Fast incremental reroll path: when >=2 confirmed slots have unchanged fingerprints, run
    // ONNX inference ONLY on the dirty/rerolled slot(s) and skip probing the alternate layout.
    let incremental = if empty_mode == EmptyFrameMode::FullScan {
        None
    } else {
        reuse_hint.and_then(|hint| {
            try_incremental_slot_recognition(hint, &raw_3, &raw_4, fp_3, fp_4, &hex_data.catalog)
        })
    };

    let (
        chosen_texts,
        chosen_matches,
        engine_source,
        card_count,
        used_incremental,
        incremental_dirty,
    ) = match incremental {
        Some(Ok((texts, matches, eng, count, dirty))) => {
            (texts, matches, eng, count, true, Some(dirty))
        }
        Some(Err(err)) => {
            if silent_probe {
                return (None, None, None, false);
            }
            let count = reuse_hint.map_or(3, |h| h.card_count);
            let empty = vec![String::new(); count];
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
                    card_count: count as u8,
                    slots: empty_ocr_slots(&empty),
                }),
                None,
                None,
                false,
            );
        }
        None => {
            let (texts_3, matches_3, engine_source, hits_3, try_4_card, prepared_4_opt) = if use_prefilter {
        let prep_3: Vec<Option<BgraImage>> =
            raw_3.iter().map(extract_if_augment_title_crop).collect();
        let card_like_3 = prep_3.iter().filter(|o| o.is_some()).count();
        let prep_4: Vec<Option<BgraImage>> =
            raw_4.iter().map(extract_if_augment_title_crop).collect();
        let card_like_4 = prep_4.iter().filter(|o| o.is_some()).count();
        if card_like_3 < 2 && card_like_4 < 2 {
            if silent_probe {
                return (None, Some(fp_3), Some(fp_3.to_u64_sig()), false);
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
                false,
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
            match recognize_augment_titles(&raw_3, &prepared_imgs, &found_bands, &hex_data.catalog) {
                Ok((t, m, e)) => {
                    let h = count_unique_matches(&m);
                    (t, m, e, h)
                }
                Err(err) => {
                    if silent_probe {
                        // Cards were visually detected (`card_like_3 >= 2`) but OCR errored:
                        // never lock `fp_3` onto a failed card frame so the next probe retries.
                        return (None, None, None, false);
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
                        false,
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
        let (t3, m3, eng) = match recognize_augment_titles(&raw_3, &prepared_3, &found_3, &hex_data.catalog) {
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
                    false,
                );
            }
        };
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
        match recognize_augment_titles(&raw_4, &prepared_4, &found_4, &hex_data.catalog) {
            Ok((texts_4, matches_4, _)) => {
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
            Err(_) if silent_probe => return (None, None, None, false),
            Err(err) => {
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
                    false,
                );
            }
        }
    } else {
        (texts_3, matches_3, 3usize)
    };
            (chosen_texts, chosen_matches, engine_source, card_count, false, None)
        }
    };

    let raw_active_fp = if card_count == 4 { fp_4 } else { fp_3 };
    let active_fp = match (reuse_hint, incremental_dirty.as_deref()) {
        (Some(hint), Some(dirty)) => hint.prev_fp.with_updated_slots(&raw_active_fp, dirty),
        _ => raw_active_fp,
    };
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
    let chosen_matches = text_matches_for_merge(&chosen_matches, &icon_overrides);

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
        return (None, None, None, false);
    }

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
                &[],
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
        used_incremental,
    )
}

type TitleBatch = Vec<(String, f32)>;

fn title_engine() -> Result<std::sync::Arc<paddle::DualPaddleEngine>, String> {
    paddle::global_engine().ok_or_else(|| {
        let st = paddle::status_snapshot(0);
        if st.downloading {
            return "PaddleOCR 模型正在初始化，请稍候…".to_string();
        }
        st.last_error
            .map(|e| format!("PaddleOCR 未就绪（{e}）"))
            .unwrap_or_else(|| "PaddleOCR 引擎尚未就绪，请在设置页点击「重新体检」重试".to_string())
    })
}

/// Each pass retries only the remaining weak slots. Preserve the slot order when scattering
/// sparse results and keep the previous text if the retry is less certain.
fn retry_weak_titles(
    results: &mut [(String, f32)],
    raw: &[BgraImage],
    prepared: &[BgraImage],
    found: &[bool],
    has_secondary: bool,
    mut infer: impl FnMut(&[BgraImage], bool) -> Result<TitleBatch, String>,
) -> Result<(), String> {
    for (secondary, use_raw) in [(false, true), (true, false), (true, true)] {
        if secondary && !has_secondary {
            break;
        }
        let slots: Vec<_> = results.iter().enumerate()
            .filter(|(i, (txt, conf))| (!use_raw || found[*i]) && (txt.is_empty() || *conf < 0.72))
            .map(|(i, _)| i)
            .collect();
        if slots.is_empty() {
            continue;
        }
        let source = if use_raw { raw } else { prepared };
        let crops: Vec<_> = slots.iter().map(|&i| source[i].clone()).collect();
        let batch = infer(&crops, secondary)?;
        if batch.len() != slots.len() {
            return Err("PaddleOCR 重试结果数量异常".into());
        }
        let margin = if secondary { 0.05 } else { 0.0 };
        for (i, (txt, conf)) in slots.into_iter().zip(batch) {
            if !txt.is_empty() && (results[i].0.is_empty() || conf > results[i].1 + margin) {
                results[i] = (txt, conf);
            }
        }
    }
    Ok(())
}

// The two layouts are offset by half a card. Their outer edges overlap, but a centered
// title occupies the middle half only in its own layout. This orders probes, never rejects one.
fn centered_title_count(crops: &[BgraImage]) -> usize {
    crops.iter().filter(|img| {
        let (w, h) = (img.width, img.height);
        if w < 4 || h < 4 || img.data.len() < w * h * 4 {
            return false;
        }
        let mut rows = 0;
        for y in h / 6..h * 5 / 6 {
            let center = &img.data[(y * w + w / 4) * 4..(y * w + w * 3 / 4) * 4];
            let bright = center.as_chunks::<4>().0.iter().filter(|p| {
                let min = p[0].min(p[1]).min(p[2]);
                min >= 150 && p[0].max(p[1]).max(p[2]) - min <= 68
            }).count();
            if bright >= 3 && bright < w / 3 {
                rows += 1;
            }
        }
        rows >= (h / 8).max(3)
    }).count()
}

fn champion_ids(batch: &[(String, f32)], catalog: &DDragonCatalog) -> Vec<i64> {
    let mut seen = std::collections::HashSet::new();
    batch.iter().map(|(text, _)| {
        match_champion_from_text(text, catalog)
            .map(|(id, _)| id)
            .filter(|id| seen.insert(*id))
            .unwrap_or(0)
    }).collect()
}

/// Pure crop-to-IDs entry point shared by live capture and offline screenshot replay.
/// An empty two-card slice requests the existing three-card repair / expansion probe.
pub(super) fn recognize_champion_layouts(
    two: &[BgraImage],
    three: &[BgraImage],
    catalog: &DDragonCatalog,
    has_secondary: bool,
    mut infer: impl FnMut(&[BgraImage], bool) -> Result<TitleBatch, String>,
) -> Result<Vec<i64>, String> {
    let layouts = if two.is_empty() || centered_title_count(three) > centered_title_count(two) {
        [three, two]
    } else {
        [two, three]
    };
    let min_valid = if two.is_empty() { 1 } else { 2 };
    let mut probes = Vec::new();
    for raw in layouts.into_iter().filter(|imgs| !imgs.is_empty()) {
        let (prepared, found): (Vec<_>, Vec<_>) = raw.iter().map(extract_adaptive_title_crop_ex).unzip();
        let mut batch = infer(&prepared, false)?;
        if batch.len() != raw.len() {
            return Err("PaddleOCR 标题结果数量异常".into());
        }
        let ids = champion_ids(&batch, catalog);
        let hits = ids.iter().filter(|&&id| id > 0).count();
        if hits == raw.len() && batch.iter().all(|(_, conf)| *conf >= 0.72) {
            return Ok(ids);
        }
        if hits < min_valid {
            probes.push((hits, raw, prepared, found, batch));
            continue;
        }
        // Weak fragments can match a hero before a clearer retry disproves the match.
        // Only commit to this layout if it still meets the threshold after retrying.
        retry_weak_titles(&mut batch, raw, &prepared, &found, has_secondary, &mut infer)?;
        let ids = champion_ids(&batch, catalog);
        if ids.iter().filter(|&&id| id > 0).count() >= min_valid {
            return Ok(ids);
        }
    }
    // Never retry a speculative layout slot by slot. If both primary passes are weak, start
    // with the layout that matched more names, breaking ties by centered-title evidence.
    probes.sort_by_key(|probe| std::cmp::Reverse(probe.0));
    for (_, raw, prepared, found, mut batch) in probes {
        retry_weak_titles(&mut batch, raw, &prepared, &found, has_secondary, &mut infer)?;
        let ids = champion_ids(&batch, catalog);
        if ids.iter().filter(|&&id| id > 0).count() >= min_valid {
            return Ok(ids);
        }
    }
    Ok(Vec::new())
}

/// Select only the highest-signal bonus body lines per card to keep ONNX latency tiny:
/// always keep the bottom-most 5 lines (where encounter gold/anvil/stat rewards live),
/// plus up to 2 earlier lines containing colored highlight pixels (gold/green/orange/cyan),
/// preserving top-to-bottom order.
pub(super) fn select_bonus_line_crops(img: &BgraImage) -> Vec<BgraImage> {
    const TRAILING_KEEP: usize = 5;
    const MAX_SELECTED: usize = 7;
    let lines = extract_multiline_text_crops(img);
    if lines.len() <= TRAILING_KEEP {
        return lines;
    }
    let tail_start = lines.len() - TRAILING_KEEP;
    let mut colored_earlier: Vec<usize> = Vec::new();
    for (idx, crop) in lines[..tail_start].iter().enumerate() {
        if line_has_colored_bonus_pixels(crop) {
            colored_earlier.push(idx);
        }
    }
    let extra_budget = MAX_SELECTED - TRAILING_KEEP;
    let mut keep_indices: Vec<usize> = if colored_earlier.len() > extra_budget {
        colored_earlier[colored_earlier.len() - extra_budget..].to_vec()
    } else {
        colored_earlier
    };
    keep_indices.extend(tail_start..lines.len());
    lines
        .into_iter()
        .enumerate()
        .filter_map(|(i, crop)| keep_indices.binary_search(&i).ok().map(|_| crop))
        .collect()
}

fn line_has_colored_bonus_pixels(img: &BgraImage) -> bool {
    if img.width == 0 || img.height == 0 || img.data.len() < img.width * img.height * 4 {
        return false;
    }
    let mx = (img.width * 4 / 100).min(img.width / 6);
    let x_end = img.width.saturating_sub(mx);
    if x_end <= mx {
        return false;
    }
    let min_colored = (img.height / 2).clamp(8, 36);
    let mut colored = 0usize;
    for y in 0..img.height {
        let row_start = y * img.width;
        for x in mx..x_end {
            let off = (row_start + x) * 4;
            let b = img.data[off];
            let g = img.data[off + 1];
            let r = img.data[off + 2];
            let max_c = b.max(g).max(r);
            let min_c = b.min(g).min(r);
            if max_c >= 145 && max_c - min_c >= 48 {
                colored += 1;
                if colored >= min_colored {
                    return true;
                }
            }
        }
    }
    false
}

/// Recognize only the verified, uncached card bodies for this watcher frame.
pub(super) fn recognize_bonus_rects_paddle(
    imgs: &[BgraImage],
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<Vec<String>, String> {
    let _prio_guard = OcrThreadPriorityGuard::enter();
    let engine = paddle::global_engine().ok_or("PaddleOCR 引擎未就绪")?;
    let mut all_lines: Vec<BgraImage> = Vec::new();
    let mut line_owners: Vec<usize> = Vec::new();
    for (slot_idx, img) in imgs.iter().enumerate() {
        for line_crop in select_bonus_line_crops(img) {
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
                .zip(engine.recognize_bonus_batch(&short_imgs, 256, cancelled)?)
            {
                recognized[pos] = res;
            }
        }
        if !long_imgs.is_empty() {
            for (pos, res) in long_pos
                .into_iter()
                .zip(engine.recognize_bonus_batch(&long_imgs, paddle::REC_BONUS_MAX_W, cancelled)?)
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

#[cfg(test)]
mod title_tests {
    use super::*;
    use crate::sources::ddragon::ChampionMeta;

    fn crop(centered: bool) -> BgraImage {
        let mut img = BgraImage { width: 80, height: 24, data: vec![0; 80 * 24 * 4] };
        let x = if centered { 34 } else { 2 };
        for y in 6..18 {
            img.data[(80 * y + x) * 4..(80 * y + x + 12) * 4].fill(240);
        }
        img
    }

    #[test]
    fn visual_evidence_reaches_final_slot_even_when_text_was_exact() {
        let cat = [(1322, "罪恶快感"), (3004, "罪恶快感！"), (1, "会心防御")]
            .into_iter()
            .map(|(id, name)| (id, AugmentCatalogItem {
                id, name: name.into(), name_en: String::new(), level: String::new(),
                level_zh: String::new(), tooltip: String::new(),
                icon_url: String::new(), small_icon_url: String::new(),
            }))
            .collect();
        let ranked = match_augment_texts(&["罪恶快感".into(), "会心防御".into()], &cat);
        let icons = [Some((3004, 0.91)), Some((1322, 0.99))];
        let text = text_matches_for_merge(&ranked, &icons);
        let slots = merge_text_and_icon_matches(&text, &icons, &cat, 2);
        assert_eq!(slots[0].unwrap().0.id, 3004);
        assert_eq!(slots[1].unwrap().0.id, 1);
    }

    #[test]
    fn first_pass_only_runs_the_layout_with_centered_titles() {
        let mut dd = DDragonCatalog::default();
        for (id, title) in [(1, "酒桶"), (2, "光辉女郎"), (3, "炼金术士")] {
            dd.champions.insert(id, ChampionMeta {
                id, title: title.into(), name: String::new(), key: String::new(),
                icon_url: String::new(), tags: vec![], attack_rating: 0, magic_rating: 0,
            });
        }
        for count in [2, 3] {
            let mut calls = Vec::new();
            let ids = recognize_champion_layouts(
                &vec![crop(count == 2); 2], &vec![crop(count == 3); 3], &dd, true,
                |imgs, secondary| {
                    calls.push((imgs.len(), secondary));
                    Ok(["酒桶", "光辉女郎", "炼金术士"].iter().take(imgs.len()).map(|&t| (t.into(), 0.99)).collect())
                },
            ).unwrap();
            assert_eq!(ids, &([1, 2, 3])[..count]);
            assert_eq!(calls, [(count, false)]);
        }
    }

    #[test]
    fn failed_two_card_retry_still_probes_three_card_titles() {
        let mut dd = DDragonCatalog::default();
        for (id, title) in [(1, "酒桶"), (2, "光辉女郎"), (3, "炼金术士"), (4, "远古巫灵"), (5, "无极剑圣")] {
            dd.champions.insert(id, ChampionMeta { id, title: title.into(), ..Default::default() });
        }
        let mut calls = Vec::new();
        let ids = recognize_champion_layouts(
            &[crop(true), crop(true)],
            &[crop(true), crop(true), crop(false)],
            &dd,
            true,
            |imgs, secondary| {
                calls.push((imgs.len(), secondary));
                Ok(match (calls.len(), imgs.len()) {
                    (1, 2) => vec![("远古".into(), 0.54), ("剑圣".into(), 0.49)],
                    (_, 2) => vec![("无关".into(), 0.98), ("无关".into(), 0.94)],
                    (_, 3) => vec![("酒桶".into(), 0.99), ("光辉女郎".into(), 0.99), ("炼金术士".into(), 0.99)],
                    _ => panic!("unexpected calls: {calls:?}"),
                })
            },
        ).unwrap();
        assert_eq!(ids, [1, 2, 3]);
        assert_eq!(calls, [(2, false), (2, false), (3, false)]);
    }

    #[test]
    fn retries_are_batched_scattered_and_fallible() {
        let raw = vec![crop(true); 3];
        let mut results = vec![(String::new(), 0.0), ("留".into(), 0.97), ("错".into(), 0.33)];
        let mut calls = Vec::new();
        retry_weak_titles(&mut results, &raw, &raw, &[true; 3], true, |imgs, secondary| {
            calls.push((imgs.len(), secondary));
            Ok(if secondary { vec![("丙".into(), 0.89)] } else { vec![("甲".into(), 0.98), ("乙".into(), 0.54)] })
        }).unwrap();
        assert_eq!(calls, [(2, false), (1, true)]);
        assert_eq!(results, [("甲".into(), 0.98), ("留".into(), 0.97), ("丙".into(), 0.89)]);
        results[0] = (String::new(), 0.0);
        for cropped in [true, false] {
            assert!(retry_weak_titles(&mut results, &raw, &raw, &[cropped; 3], true,
                |_, _| Err("injected inference failure".into())).is_err());
        }
    }
}
