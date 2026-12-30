//! Augment slot assembly, stage/hero metric resolution, dual-augment combo boost,
//! and personal augment memory annotation.

use super::bonus::compute_augment_gold_value;
use super::tactics::{self, LiveTeamTactics};
use crate::overlay::SpecialBuildRule;
use crate::sources::aramkit::{
    AramkitHeroAugmentProfile, AugmentBigDataStages, BigDataStageSnapshot, StageAugmentMetric,
};
use crate::sources::ddragon::DDragonCatalog;
use crate::sources::hex101::{
    AugmentCatalogItem, HexAugmentRankRow, HexDataSnapshot, HexHeroAugmentPick, HexHeroBuildDetail,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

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
pub(super) fn resolve_effective_stage_metric(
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
    let ranked = super::pipeline::match_augment_texts(&raw_texts, &hex_data.catalog);
    let prematched = super::pipeline::text_matches_for_merge(&ranked, icon_overrides);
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

pub(super) fn merge_text_and_icon_matches<'a>(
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
pub(crate) fn resolve_ocr_slots_with_prematched(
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
