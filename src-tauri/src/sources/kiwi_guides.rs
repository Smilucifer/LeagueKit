//! Curated high-Elo KIWI (Hextech ARAM) hero guides + global high-Elo merge + anti-Luden filter.
//!
//! 3-layer precedence for skill order & core builds:
//! 1. Curated high-Elo KIWI consensus (`data/kiwi-guides.json`, compiled into the binary)
//! 2. Global high-Elo `aramkit` stats (`pick_rate >= 5% && sample_count >= 300`, sorted by `win_rate`,
//!    with automatic Anti-Luden demotion unless Luden's beats the best non-Luden build by > 1.5%)
//! 3. 101 fallback (also passed through the Anti-Luden filter; preserves 101 augments/starter/boots/6-item pool)

use crate::sources::aramkit::AramkitHeroHighElo;
use crate::sources::hex101::{
    HeroKiwiGuideSummary, HexAugmentCombo, HexBuildArchetype, HexBuildItemRow, HexHeroAugmentPick,
    HexHeroBuildDetail, HexSkillPlan, HexSummonerPair,
};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

const RAW_GUIDES_JSON: &str = include_str!("../../data/kiwi-guides.json");

/// Luden's Companion / 卢登的回声 (base ID 6655) — notorious ARAM/KIWI pick-rate trap for most mages.
pub const ITEM_LUDEN_COMPANION: u32 = 6655;
/// Luden's must beat the best non-Luden build by strictly more than +1.5% win rate to stay #1
/// (keeps genuine single-target burst outliers like Xerath/Nidalee/LeBlanc/Zoe while clearing 30+ traps).
const LUDEN_KEEP_WINRATE_MARGIN: f64 = 0.015;
/// Minimum sample count & pick rate for high-Elo skill orders so 0.x% noise never ranks #1.
const MIN_SKILL_SAMPLES: u64 = 300;
const MIN_SKILL_PICK_RATE: f64 = 0.05;
/// Minimum sample count for high-Elo build profiles.
const MIN_BUILD_SAMPLES: u64 = 300;
/// Single source of truth for dual-augment synergy combo gating & Empirical-Bayes shrinkage.
pub const MIN_COMBO_SAMPLES: u64 = 100;
pub const MIN_COMBO_SHRUNK_WR: f64 = 0.555;
pub const STRONG_COMBO_SHRUNK_WR: f64 = 0.58;
const COMBO_SHRINK_PRIOR_N: f64 = 120.0;

/// Empirical-Bayes shrunk win rate toward 50% baseline so 55-game 74% outliers never outrank
/// 3,000-game 60% proven synergies.
pub fn shrunk_combo_win_rate(win_rate: f64, sample_count: u64) -> f64 {
    let n = sample_count as f64;
    (win_rate * n + 0.50 * COMBO_SHRINK_PRIOR_N) / (n + COMBO_SHRINK_PRIOR_N)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuratedHeroGuide {
    #[serde(default)]
    pub champion_name: String,
    #[serde(default)]
    pub skill_order: Vec<String>,
    #[serde(default)]
    pub skill_reason: Option<String>,
    #[serde(default)]
    pub play_tip: Option<String>,
    #[serde(default)]
    pub avoid_tip: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GuidesFile {
    #[serde(default)]
    guides: HashMap<String, CuratedHeroGuide>,
}

fn guides_map() -> &'static HashMap<i64, CuratedHeroGuide> {
    static MAP: OnceLock<HashMap<i64, CuratedHeroGuide>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut out = HashMap::new();
        if let Ok(parsed) = serde_json::from_str::<GuidesFile>(RAW_GUIDES_JSON) {
            for (k, v) in parsed.guides {
                if let Ok(id) = k.parse::<i64>() {
                    out.insert(id, v);
                }
            }
        }
        out
    })
}

pub fn curated_guide_for(champion_id: i64) -> Option<&'static CuratedHeroGuide> {
    guides_map().get(&champion_id)
}

/// Format `["E", "Q", "W"]` -> `"主E副Q"`.
pub fn format_skill_main_label(order: &[String]) -> String {
    match (order.first(), order.get(1)) {
        (Some(first), Some(second)) if !first.is_empty() && !second.is_empty() => {
            format!("主{}副{}", first.trim(), second.trim())
        }
        (Some(first), _) if !first.is_empty() => format!("主{}", first.trim()),
        _ => String::new(),
    }
}

fn row_has_luden(row: &HexBuildItemRow) -> bool {
    row.item_ids
        .iter()
        .any(|&id| id % 10000 == ITEM_LUDEN_COMPANION)
}

/// Reorder build rows by win_rate descending while demoting Luden's Companion (6655) unless
/// Luden's beats the best non-Luden build by strictly more than `LUDEN_KEEP_WINRATE_MARGIN`.
/// Returns `true` if Luden's was demoted or moved behind a non-Luden build.
pub fn apply_anti_luden_reorder(rows: &mut Vec<HexBuildItemRow>) -> bool {
    if rows.is_empty() {
        return false;
    }
    let original_top_had_luden = row_has_luden(&rows[0]);

    let mut non_luden: Vec<HexBuildItemRow> = Vec::new();
    let mut with_luden: Vec<HexBuildItemRow> = Vec::new();
    for r in rows.drain(..) {
        if row_has_luden(&r) {
            with_luden.push(r);
        } else {
            non_luden.push(r);
        }
    }

    let cmp_wr = |a: &HexBuildItemRow, b: &HexBuildItemRow| {
        b.win_rate
            .unwrap_or(0.0)
            .total_cmp(&a.win_rate.unwrap_or(0.0))
            .then_with(|| {
                b.pick_rate
                    .unwrap_or(0.0)
                    .total_cmp(&a.pick_rate.unwrap_or(0.0))
            })
    };
    non_luden.sort_by(cmp_wr);
    with_luden.sort_by(cmp_wr);

    if non_luden.is_empty() {
        *rows = with_luden;
        return false;
    }
    if with_luden.is_empty() {
        *rows = non_luden;
        return false;
    }

    let best_non_wr = non_luden[0].win_rate.unwrap_or(0.0);
    let best_luden_wr = with_luden[0].win_rate.unwrap_or(0.0);
    let luden_strongly_better = (best_luden_wr > 0.0 && best_non_wr <= 0.0)
        || (best_luden_wr > 0.0
            && best_non_wr > 0.0
            && (best_luden_wr - best_non_wr) > LUDEN_KEEP_WINRATE_MARGIN);

    if luden_strongly_better {
        // Genuine single-target burst outlier (e.g. Xerath, Nidalee, LeBlanc, Zoe)
        let mut combined = with_luden;
        combined.extend(non_luden);
        combined.sort_by(cmp_wr);
        *rows = combined;
        false
    } else {
        // Demote Luden's below non-Luden builds; only flag `luden_filtered = true` if Luden was
        // actually demoted from above at least one non-Luden build (not already dead last).
        let worst_non_wr = non_luden
            .last()
            .and_then(|r| r.win_rate)
            .unwrap_or(0.0);
        let actually_demoted = original_top_had_luden
            || (best_luden_wr > 0.0 && best_luden_wr > worst_non_wr);
        let mut combined = non_luden;
        combined.extend(with_luden);
        *rows = combined;
        actually_demoted
    }
}

fn archetype_label_zh(key: &str) -> String {
    match key.trim().to_ascii_lowercase().as_str() {
        "ap" | "mage" => "法术流".to_string(),
        "crit" => "暴击流".to_string(),
        "on_hit" | "onhit" => "特效流".to_string(),
        "hybrid" => "双修流".to_string(),
        "lethality" | "assassin" => "穿甲流".to_string(),
        "tank" => "纯肉流".to_string(),
        "bruiser" | "fighter" => "战士流".to_string(),
        "support" | "enchanter" => "辅助流".to_string(),
        "ad" => "物理流".to_string(),
        other if !other.is_empty() => other.to_string(),
        _ => "常规流".to_string(),
    }
}

/// Enrich a 101 `HexHeroBuildDetail` in place with:
/// 1) Curated high-Elo KIWI guide overrides (highest priority)
/// 2) Global high-Elo `aramkit` skill orders (pick>=5%, n>=300, sorted by winRate) & core builds
/// 3) Automatic Anti-Luden filtering across core & first-item recommendations
pub fn enrich_hero_build(
    detail: &mut HexHeroBuildDetail,
    high_elo: Option<&AramkitHeroHighElo>,
) {
    let curated = curated_guide_for(detail.champion_id);
    let mut used_high_elo_skills = false;
    let mut used_high_elo_builds = false;
    let mut auto_skill_reason: Option<String> = None;
    let data_version = high_elo
        .map(|h| h.version.clone())
        .filter(|v| !v.is_empty());

    // --- 1. Skills: High-Elo aramkit (gated by pickRate >= 5% & sampleCount >= 300) ---
    if let Some(he) = high_elo {
        let mut gated: Vec<_> = he
            .skills
            .iter()
            .filter(|s| s.sample_count >= MIN_SKILL_SAMPLES && s.pick_rate >= MIN_SKILL_PICK_RATE)
            .cloned()
            .collect();
        if gated.is_empty() {
            gated = he
                .skills
                .iter()
                .filter(|s| s.sample_count >= 100)
                .cloned()
                .collect();
        }
        if !gated.is_empty() {
            let most_popular = gated
                .iter()
                .max_by(|a, b| a.pick_rate.total_cmp(&b.pick_rate))
                .cloned();
            gated.sort_by(|a, b| {
                b.win_rate
                    .total_cmp(&a.win_rate)
                    .then_with(|| b.pick_rate.total_cmp(&a.pick_rate))
            });

            if let Some(pop) = most_popular {
                let top = &gated[0];
                if top.order != pop.order && (top.win_rate - pop.win_rate) >= 0.008 {
                    let top_lbl = format_skill_main_label(&top.order);
                    let pop_lbl = format_skill_main_label(&pop.order);
                    auto_skill_reason = Some(format!(
                        "高分段{}胜率 {:.1}%（比热门{}高 +{:.1}%）",
                        top_lbl,
                        top.win_rate * 100.0,
                        pop_lbl,
                        (top.win_rate - pop.win_rate) * 100.0
                    ));
                }
            }

            let prev_seq_by_qwe: HashMap<Vec<String>, Vec<String>> = detail
                .skills
                .iter()
                .filter(|p| !p.seq.is_empty())
                .map(|p| (p.qwe.clone(), p.seq.clone()))
                .collect();
            detail.skills = gated
                .into_iter()
                .take(3)
                .map(|s| {
                    let seq = prev_seq_by_qwe.get(&s.order).cloned().unwrap_or_default();
                    HexSkillPlan {
                        qwe: s.order,
                        seq,
                        pick_rate: Some(s.pick_rate),
                        win_rate: Some(s.win_rate),
                    }
                })
                .collect();
            used_high_elo_skills = true;
        }
    }

    // --- 2. Curated skill-order override (highest priority, e.g. Twitch Q>E>W, Lucian Q>W>E) ---
    if let Some(cg) = curated {
        if cg.skill_order.len() >= 2 {
            // Try to preserve real win_rate / pick_rate stats if this exact order exists in high-Elo data
            let matched_idx = detail
                .skills
                .iter()
                .position(|p| p.qwe == cg.skill_order);
            if let Some(idx) = matched_idx {
                let row = detail.skills.remove(idx);
                detail.skills.insert(0, row);
            } else {
                // Also check unfiltered high_elo skills for accurate win/pick numbers
                let found_he = high_elo.and_then(|he| {
                    he.skills.iter().find(|s| s.order == cg.skill_order)
                });
                detail.skills.insert(
                    0,
                    HexSkillPlan {
                        qwe: cg.skill_order.clone(),
                        seq: Vec::new(),
                        pick_rate: found_he.map(|s| s.pick_rate),
                        win_rate: found_he.map(|s| s.win_rate),
                    },
                );
            }
        }
    }

    // --- 3. Core Builds: High-Elo aramkit profiles + Global Anti-Luden rule ---
    let mut luden_filtered = false;
    if let Some(he) = high_elo {
        let mut profiles: Vec<HexBuildItemRow> = he
            .builds
            .iter()
            .filter(|b| b.sample_count >= MIN_BUILD_SAMPLES && b.item_ids.len() >= 2)
            .map(|b| HexBuildItemRow {
                item_ids: b.item_ids.clone(),
                pick_rate: Some(b.pick_rate),
                win_rate: Some(b.win_rate),
            })
            .collect();
        if profiles.is_empty() {
            profiles = he
                .builds
                .iter()
                .filter(|b| b.item_ids.len() >= 2)
                .map(|b| HexBuildItemRow {
                    item_ids: b.item_ids.clone(),
                    pick_rate: Some(b.pick_rate),
                    win_rate: Some(b.win_rate),
                })
                .collect();
        }
        if !profiles.is_empty() {
            // Deduplicate identical item sets keeping highest win_rate
            let mut dedup: Vec<HexBuildItemRow> = Vec::new();
            for row in profiles {
                if let Some(existing) = dedup.iter_mut().find(|r| r.item_ids == row.item_ids) {
                    if row.win_rate.unwrap_or(0.0) > existing.win_rate.unwrap_or(0.0) {
                        *existing = row;
                    }
                } else {
                    dedup.push(row);
                }
            }
            if apply_anti_luden_reorder(&mut dedup) {
                luden_filtered = true;
            }
            dedup.truncate(4);
            detail.core = dedup;
            used_high_elo_builds = true;
        }
    }

    // Apply Anti-Luden on 101 fallback core & first_items too
    if !used_high_elo_builds && apply_anti_luden_reorder(&mut detail.core) {
        luden_filtered = true;
    }
    // Reorder first_items for consistency, but only let core builds drive the `luden_filtered` banner
    let _ = apply_anti_luden_reorder(&mut detail.first_items);

    // --- 3.5. Populate Dual-Augment Combos, Hero High-Elo Augments, High-Elo Items, Summoners & Archetypes ---
    if let Some(he) = high_elo {
        let mut combos: Vec<HexAugmentCombo> = he
            .augment_combinations
            .iter()
            .filter(|c| {
                c.sample_count >= MIN_COMBO_SAMPLES
                    && shrunk_combo_win_rate(c.win_rate, c.sample_count) >= MIN_COMBO_SHRUNK_WR
            })
            .map(|c| HexAugmentCombo {
                augment_ids: c.augment_ids,
                sample_count: c.sample_count,
                pick_rate: c.pick_rate,
                win_rate: c.win_rate,
            })
            .collect();
        combos.sort_by(|a, b| {
            shrunk_combo_win_rate(b.win_rate, b.sample_count)
                .total_cmp(&shrunk_combo_win_rate(a.win_rate, a.sample_count))
                .then_with(|| b.sample_count.cmp(&a.sample_count))
        });
        detail.augment_combos = combos;
        if !he.augment_stats.is_empty() {
            detail.hero_augment_stages = he.augment_stats.clone();

            // Upgrade `detail.augments` (used by Draft overlay Top-3 & hero_map) to high-Elo win-rate order
            // so popularity-sorted 101 picks (e.g. 47.7% Super Evil rated S) never outrank true S-tier augments.
            let prev_meta: HashMap<u32, (String, String)> = detail
                .augments
                .iter()
                .map(|a| (a.augment_id, (a.level.clone(), a.tier.clone())))
                .collect();
            let mut gated_augs: Vec<&crate::sources::aramkit::AramkitHeroAugmentStat> = he
                .augment_stats
                .values()
                .filter_map(|p| p.all.as_ref())
                .filter(|a| a.sample_count >= 300)
                .collect();
            if gated_augs.len() < 3 {
                gated_augs = he
                    .augment_stats
                    .values()
                    .filter_map(|p| p.all.as_ref())
                    .filter(|a| a.sample_count >= 150)
                    .collect();
            }
            if !gated_augs.is_empty() {
                gated_augs.sort_by(|a, b| {
                    b.win_rate
                        .total_cmp(&a.win_rate)
                        .then_with(|| b.sample_count.cmp(&a.sample_count))
                });
                let mut seen_ids = HashSet::with_capacity(gated_augs.len());
                let mut upgraded: Vec<HexHeroAugmentPick> = gated_augs
                    .into_iter()
                    .enumerate()
                    .map(|(i, a)| {
                        seen_ids.insert(a.augment_id);
                        let (level, tier) = prev_meta
                            .get(&a.augment_id)
                            .cloned()
                            .unwrap_or_default();
                        HexHeroAugmentPick {
                            augment_id: a.augment_id,
                            rank: if a.rank > 0 { a.rank } else { (i + 1) as u32 },
                            level,
                            tier,
                            pick_rate: a.pick_rate,
                            grade: a.tier.clone(),
                        }
                    })
                    .collect();
                // Preserve any long-tail 101 entries absent from aramkit at the tail
                for old in &detail.augments {
                    if !seen_ids.contains(&old.augment_id) {
                        upgraded.push(old.clone());
                    }
                }
                detail.augments = upgraded;
            }
        }

        // Prepend high-Elo sample-gated single items into situational pool so OverlayBuild Pass 1
        // prioritizes proven high-Elo options before falling back to 101 6-item rows.
        if !he.high_elo_items.is_empty() {
            let mut gated_items: Vec<&crate::sources::aramkit::AramkitHeroItemStat> = he
                .high_elo_items
                .iter()
                .filter(|it| it.sample_count >= 500 && it.pick_rate >= 0.02)
                .collect();
            if gated_items.len() < 4 {
                gated_items = he
                    .high_elo_items
                    .iter()
                    .filter(|it| it.sample_count >= 200 && it.pick_rate >= 0.01)
                    .collect();
            }
            if !gated_items.is_empty() {
                gated_items.sort_by(|a, b| {
                    b.win_rate
                        .total_cmp(&a.win_rate)
                        .then_with(|| b.sample_count.cmp(&a.sample_count))
                });
                let mut seen_item = HashSet::new();
                let top_item_ids: Vec<u32> = gated_items
                    .into_iter()
                    .filter(|it| !(luden_filtered && it.item_id == ITEM_LUDEN_COMPANION))
                    .filter(|it| seen_item.insert(it.item_id))
                    .take(12)
                    .map(|it| it.item_id)
                    .collect();
                if !top_item_ids.is_empty() {
                    detail.situational.insert(
                        0,
                        HexBuildItemRow {
                            item_ids: top_item_ids,
                            pick_rate: None,
                            win_rate: None,
                        },
                    );
                }
            }
        }

        let mut sums: Vec<HexSummonerPair> = he
            .summoners
            .iter()
            .filter(|s| s.pick_rate >= 0.05 && s.sample_count >= 200)
            .map(|s| HexSummonerPair {
                spell_ids: s.spell_ids,
                sample_count: s.sample_count,
                pick_rate: s.pick_rate,
                win_rate: s.win_rate,
            })
            .collect();
        if sums.is_empty() {
            sums = he
                .summoners
                .iter()
                .map(|s| HexSummonerPair {
                    spell_ids: s.spell_ids,
                    sample_count: s.sample_count,
                    pick_rate: s.pick_rate,
                    win_rate: s.win_rate,
                })
                .collect();
        }
        sums.sort_by(|a, b| {
            b.win_rate
                .total_cmp(&a.win_rate)
                .then_with(|| b.pick_rate.total_cmp(&a.pick_rate))
        });
        sums.truncate(3);
        detail.summoners = sums;

        let arch_samples = |a: &crate::sources::aramkit::AramkitHeroArchetype| -> u64 {
            a.profiles.iter().map(|p| p.sample_count).sum()
        };
        let has_viable_arch = he
            .archetypes
            .iter()
            .any(|a| a.pick_rate >= 0.05 && arch_samples(a) >= 100);
        let mut arch_list: Vec<HexBuildArchetype> = Vec::new();
        for arch in &he.archetypes {
            if has_viable_arch && (arch.pick_rate < 0.05 || arch_samples(arch) < 100) {
                continue;
            }
            let mut gated_profiles: Vec<&crate::sources::aramkit::AramkitHeroBuildProfile> = arch
                .profiles
                .iter()
                .filter(|p| p.item_ids.len() >= 2 && p.sample_count >= MIN_BUILD_SAMPLES)
                .collect();
            if gated_profiles.is_empty() {
                gated_profiles = arch
                    .profiles
                    .iter()
                    .filter(|p| p.item_ids.len() >= 2 && p.sample_count >= 50)
                    .collect();
            }
            if gated_profiles.is_empty() {
                gated_profiles = arch
                    .profiles
                    .iter()
                    .filter(|p| p.item_ids.len() >= 2)
                    .collect();
            }
            let mut best_by_set: HashMap<Vec<u32>, HexBuildItemRow> = HashMap::new();
            for p in gated_profiles {
                let candidate = HexBuildItemRow {
                    item_ids: p.item_ids.clone(),
                    pick_rate: Some(p.pick_rate),
                    win_rate: Some(p.win_rate),
                };
                match best_by_set.get_mut(&p.item_ids) {
                    Some(existing)
                        if existing.win_rate.unwrap_or(0.0) >= candidate.win_rate.unwrap_or(0.0) => {}
                    Some(existing) => *existing = candidate,
                    None => {
                        best_by_set.insert(p.item_ids.clone(), candidate);
                    }
                }
            }
            let mut rows: Vec<HexBuildItemRow> = best_by_set.into_values().collect();
            rows.sort_by(|a, b| {
                b.win_rate
                    .unwrap_or(0.0)
                    .total_cmp(&a.win_rate.unwrap_or(0.0))
                    .then_with(|| {
                        b.pick_rate
                            .unwrap_or(0.0)
                            .total_cmp(&a.pick_rate.unwrap_or(0.0))
                    })
            });
            if rows.is_empty() {
                continue;
            }
            apply_anti_luden_reorder(&mut rows);
            rows.truncate(2);
            arch_list.push(HexBuildArchetype {
                key: arch.key.clone(),
                label: archetype_label_zh(&arch.key),
                pick_rate: arch.pick_rate,
                win_rate: arch.win_rate,
                core: rows,
            });
        }
        arch_list.sort_by(|a, b| {
            b.win_rate
                .total_cmp(&a.win_rate)
                .then_with(|| b.pick_rate.total_cmp(&a.pick_rate))
        });
        arch_list.truncate(4);
        detail.build_archetypes = arch_list;
    }

    // --- 4. Assemble concise HeroKiwiGuideSummary for Draft & Build overlays ---
    let final_order: Vec<String> = detail
        .skills
        .first()
        .map(|s| s.qwe.clone())
        .unwrap_or_default();
    let skill_main_label = format_skill_main_label(&final_order);

    let source_label = match (curated.is_some(), used_high_elo_skills || used_high_elo_builds) {
        (true, true) => "海斗精修 + 高分数据".to_string(),
        (true, false) => "海斗精修".to_string(),
        (false, true) => "高分胜率最优".to_string(),
        (false, false) => "101 兜底".to_string(),
    };

    let skill_reason = curated
        .and_then(|c| c.skill_reason.clone())
        .or(auto_skill_reason);
    let play_tip = curated.and_then(|c| c.play_tip.clone());
    let avoid_tip = curated.and_then(|c| c.avoid_tip.clone()).or_else(|| {
        if luden_filtered {
            Some("已自动避开卢登陷阱：优先高分段胜率更高的非卢登核心路线".to_string())
        } else {
            None
        }
    });

    if !skill_main_label.is_empty()
        || skill_reason.is_some()
        || play_tip.is_some()
        || avoid_tip.is_some()
    {
        detail.guide = Some(HeroKiwiGuideSummary {
            skill_main_label,
            skill_order: final_order,
            source_label,
            is_curated: curated.is_some(),
            skill_reason,
            play_tip,
            avoid_tip,
            luden_filtered,
            data_version,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::aramkit::{AramkitHeroBuildProfile, AramkitHeroSkill};

    #[test]
    fn curated_guides_load_all_flagship_heroes() {
        let twitch = curated_guide_for(29).expect("twitch guide");
        assert_eq!(twitch.skill_order, vec!["Q", "E", "W"]);
        assert_eq!(format_skill_main_label(&twitch.skill_order), "主Q副E");

        let syndra = curated_guide_for(134).expect("syndra guide");
        assert_eq!(syndra.skill_order, vec!["Q", "W", "E"]);
        assert_eq!(format_skill_main_label(&syndra.skill_order), "主Q副W");

        let lucian = curated_guide_for(236).expect("lucian guide");
        assert_eq!(lucian.skill_order, vec!["Q", "W", "E"]);
        assert_eq!(format_skill_main_label(&lucian.skill_order), "主Q副W");

        let brand = curated_guide_for(63).expect("brand guide");
        assert_eq!(brand.skill_order, vec!["E", "Q", "W"]);
        assert_eq!(format_skill_main_label(&brand.skill_order), "主E副Q");
    }

    #[test]
    fn anti_luden_demotes_luden_when_non_luden_is_competitive_but_keeps_xerath_outlier() {
        // Syndra: Blackfire Torch (53.5%) vs Luden (52.5%) -> Luden demoted
        let mut syndra_rows = vec![
            HexBuildItemRow {
                item_ids: vec![6655, 3089, 4645],
                pick_rate: Some(0.35),
                win_rate: Some(0.525),
            },
            HexBuildItemRow {
                item_ids: vec![2503, 3089, 4645],
                pick_rate: Some(0.32),
                win_rate: Some(0.535),
            },
        ];
        assert!(apply_anti_luden_reorder(&mut syndra_rows));
        assert_eq!(syndra_rows[0].item_ids[0], 2503);

        // Xerath: Luden (51.2%) beats Blackfire Torch (48.8%) by +2.4% > 1.5% -> keep Luden
        let mut xerath_rows = vec![
            HexBuildItemRow {
                item_ids: vec![6655, 4628, 3089],
                pick_rate: Some(0.28),
                win_rate: Some(0.512),
            },
            HexBuildItemRow {
                item_ids: vec![2503, 4645, 3089],
                pick_rate: Some(0.18),
                win_rate: Some(0.488),
            },
        ];
        assert!(!apply_anti_luden_reorder(&mut xerath_rows));
        assert_eq!(xerath_rows[0].item_ids[0], 6655);
    }

    #[test]
    fn high_elo_skill_gate_blocks_low_pick_noise_and_enriches_twitch_curated_override() {
        // Uncurated hero with 1% noise skill order: must pick >=5% gated skill
        let mut detail = HexHeroBuildDetail {
            champion_id: 9999,
            ..Default::default()
        };
        let he = AramkitHeroHighElo {
            champion_id: 9999,
            version: "16.24".to_string(),
            data_date: "2026-12-11".to_string(),
            fetched_at_ms: 0,
            skills: vec![
                AramkitHeroSkill {
                    order: vec!["W".into(), "Q".into(), "E".into()],
                    sample_count: 180,
                    pick_rate: 0.01,
                    win_rate: 0.59,
                },
                AramkitHeroSkill {
                    order: vec!["E".into(), "W".into(), "Q".into()],
                    sample_count: 12000,
                    pick_rate: 0.25,
                    win_rate: 0.515,
                },
                AramkitHeroSkill {
                    order: vec!["E".into(), "Q".into(), "W".into()],
                    sample_count: 30000,
                    pick_rate: 0.70,
                    win_rate: 0.49,
                },
            ],
            builds: vec![
                AramkitHeroBuildProfile {
                    archetype: "ap".into(),
                    item_ids: vec![6655, 3089, 4645],
                    sample_count: 4000,
                    pick_rate: 0.30,
                    win_rate: 0.495,
                },
                AramkitHeroBuildProfile {
                    archetype: "ap".into(),
                    item_ids: vec![2503, 3089, 4645],
                    sample_count: 3200,
                    pick_rate: 0.24,
                    win_rate: 0.512,
                },
            ],
            ..Default::default()
        };
        enrich_hero_build(&mut detail, Some(&he));
        assert_eq!(detail.skills[0].qwe, vec!["E", "W", "Q"]);
        assert_eq!(detail.core[0].item_ids[0], 2503);
        let g = detail.guide.expect("auto guide");
        assert_eq!(g.skill_main_label, "主E副W");
        assert!(g.luden_filtered);
        assert!(g.skill_reason.unwrap().contains("+2.5%"));

        // Twitch (29): curated Q>E>W overrides popular E>Q>W
        let mut tw = HexHeroBuildDetail {
            champion_id: 29,
            ..Default::default()
        };
        let tw_he = AramkitHeroHighElo {
            champion_id: 29,
            version: "16.24".to_string(),
            data_date: "2026-12-11".to_string(),
            fetched_at_ms: 0,
            skills: vec![
                AramkitHeroSkill {
                    order: vec!["E".into(), "Q".into(), "W".into()],
                    sample_count: 55000,
                    pick_rate: 0.74,
                    win_rate: 0.4805,
                },
                AramkitHeroSkill {
                    order: vec!["Q".into(), "E".into(), "W".into()],
                    sample_count: 8500,
                    pick_rate: 0.115,
                    win_rate: 0.4799,
                },
            ],
            builds: vec![],
            ..Default::default()
        };
        enrich_hero_build(&mut tw, Some(&tw_he));
        assert_eq!(tw.skills[0].qwe, vec!["Q", "E", "W"]);
        assert_eq!(tw.guide.as_ref().unwrap().skill_main_label, "主Q副E");
        assert!(tw.guide.as_ref().unwrap().is_curated);
    }

    #[test]
    fn regression_anti_luden_no_false_positive_and_archetype_gating() {
        use crate::sources::aramkit::{
            AramkitHeroArchetype, AramkitHeroBuildProfile, AramkitHeroHighElo, AramkitHeroSkill,
            AramkitSummonerPair,
        };
        use crate::sources::hex101::HexSkillPlan;

        // 1. Luden already dead last (not demoted from above any non-Luden build) -> luden_filtered = false
        let mut already_last = vec![
            HexBuildItemRow {
                item_ids: vec![2503, 3089],
                pick_rate: Some(0.30),
                win_rate: Some(0.54),
            },
            HexBuildItemRow {
                item_ids: vec![6655, 3089],
                pick_rate: Some(0.10),
                win_rate: Some(0.49),
            },
        ];
        assert!(!apply_anti_luden_reorder(&mut already_last));
        assert_eq!(already_last[0].item_ids[0], 2503);

        // 2. Non-Luden missing win_rate while Luden has positive win_rate -> keep Luden on top, don't flag
        let mut missing_non_wr = vec![
            HexBuildItemRow {
                item_ids: vec![6655, 3089],
                pick_rate: Some(0.25),
                win_rate: Some(0.51),
            },
            HexBuildItemRow {
                item_ids: vec![2503, 3089],
                pick_rate: Some(0.20),
                win_rate: None,
            },
        ];
        assert!(!apply_anti_luden_reorder(&mut missing_non_wr));
        assert_eq!(missing_non_wr[0].item_ids[0], 6655);

        // 3. enrich_hero_build preserves existing 101 `seq`, filters low-sample archetypes & deduplicates profiles,
        //    only lets core (not first_items) trigger `luden_filtered`, and scans all summoners in fallback
        let mut detail = HexHeroBuildDetail {
            champion_id: 99999,
            skills: vec![HexSkillPlan {
                qwe: vec!["W".into(), "Q".into(), "E".into()],
                seq: vec!["Q".into(), "W".into(), "E".into(), "W".into()],
                pick_rate: Some(0.2),
                win_rate: Some(0.52),
            }],
            first_items: vec![
                HexBuildItemRow {
                    item_ids: vec![6655],
                    pick_rate: Some(0.40),
                    win_rate: Some(0.50),
                },
                HexBuildItemRow {
                    item_ids: vec![2503],
                    pick_rate: Some(0.30),
                    win_rate: Some(0.52),
                },
            ],
            ..Default::default()
        };
        let he = AramkitHeroHighElo {
            champion_id: 99999,
            version: "16.24".into(),
            data_date: "2026-12-13".into(),
            fetched_at_ms: 0,
            skills: vec![
                AramkitHeroSkill {
                    order: vec!["Q".into(), "W".into(), "E".into()],
                    sample_count: 5000,
                    pick_rate: 0.60,
                    win_rate: 0.50,
                },
                AramkitHeroSkill {
                    order: vec!["W".into(), "Q".into(), "E".into()],
                    sample_count: 1500,
                    pick_rate: 0.18,
                    win_rate: 0.535,
                },
            ],
            builds: vec![AramkitHeroBuildProfile {
                archetype: "ap".into(),
                item_ids: vec![2503, 3089],
                sample_count: 2000,
                pick_rate: 0.30,
                win_rate: 0.53,
            }],
            summoners: vec![
                AramkitSummonerPair {
                    spell_ids: [4, 32],
                    sample_count: 30,
                    pick_rate: 0.40,
                    win_rate: 0.48,
                },
                AramkitSummonerPair {
                    spell_ids: [4, 14],
                    sample_count: 25,
                    pick_rate: 0.30,
                    win_rate: 0.49,
                },
                AramkitSummonerPair {
                    spell_ids: [4, 6],
                    sample_count: 20,
                    pick_rate: 0.20,
                    win_rate: 0.55,
                },
            ],
            archetypes: vec![
                AramkitHeroArchetype {
                    key: "ap".into(),
                    pick_rate: 0.80,
                    win_rate: 0.52,
                    profiles: vec![
                        AramkitHeroBuildProfile {
                            archetype: "ap".into(),
                            item_ids: vec![2503, 3089],
                            sample_count: 400,
                            pick_rate: 0.30,
                            win_rate: 0.53,
                        },
                        AramkitHeroBuildProfile {
                            archetype: "ap".into(),
                            item_ids: vec![2503, 3089],
                            sample_count: 250,
                            pick_rate: 0.20,
                            win_rate: 0.52,
                        },
                    ],
                },
                AramkitHeroArchetype {
                    key: "tank".into(),
                    pick_rate: 0.02,
                    win_rate: 0.62,
                    profiles: vec![AramkitHeroBuildProfile {
                        archetype: "tank".into(),
                        item_ids: vec![3084, 3075],
                        sample_count: 15,
                        pick_rate: 0.02,
                        win_rate: 0.62,
                    }],
                },
            ],
            ..Default::default()
        };
        enrich_hero_build(&mut detail, Some(&he));
        assert_eq!(detail.skills[0].qwe, vec!["W", "Q", "E"]);
        assert_eq!(
            detail.skills[0].seq,
            vec!["Q", "W", "E", "W"],
            "101 skill seq should be preserved across high-elo skill enrichment"
        );
        assert_eq!(detail.first_items[0].item_ids, vec![2503]);
        assert!(
            !detail.guide.as_ref().unwrap().luden_filtered,
            "first_items reorder alone must not raise luden_filtered banner"
        );
        assert_eq!(detail.summoners[0].spell_ids, [4, 6]);
        assert_eq!(detail.build_archetypes.len(), 1);
        assert_eq!(detail.build_archetypes[0].key, "ap");
        assert_eq!(
            detail.build_archetypes[0].core.len(),
            1,
            "duplicate item_ids inside an archetype should be deduplicated"
        );
    }

    #[test]
    fn enrich_upgrades_hero_augments_shrinks_combos_and_prepends_high_elo_items() {
        use crate::sources::aramkit::{
            AramkitAugmentCombo, AramkitHeroAugmentProfile, AramkitHeroAugmentStat,
            AramkitHeroItemStat,
        };

        let mut detail = HexHeroBuildDetail {
            champion_id: 45,
            augments: vec![
                // Legacy 101 popularity order: Super Evil (1390) rated S at #1
                HexHeroAugmentPick {
                    augment_id: 1390,
                    rank: 1,
                    level: "kGold".into(),
                    tier: "S".into(),
                    pick_rate: 0.113,
                    grade: "S".into(),
                },
                HexHeroAugmentPick {
                    augment_id: 1030,
                    rank: 2,
                    level: "kPrismatic".into(),
                    tier: "S".into(),
                    pick_rate: 0.172,
                    grade: "S".into(),
                },
            ],
            situational: vec![HexBuildItemRow {
                item_ids: vec![3157, 3135],
                pick_rate: Some(0.02),
                win_rate: Some(0.51),
            }],
            ..Default::default()
        };

        let mut augment_stats = HashMap::new();
        for (id, rank, tier, n, pr, wr) in [
            (1180u32, 1u32, "S", 31_988u64, 0.0728, 0.5384),
            (1004, 2, "S", 16_258, 0.037, 0.5376),
            (1030, 3, "S", 81_320, 0.185, 0.5341),
            (1390, 48, "B", 47_749, 0.113, 0.4770),
        ] {
            augment_stats.insert(
                id,
                AramkitHeroAugmentProfile {
                    augment_id: id,
                    all: Some(AramkitHeroAugmentStat {
                        augment_id: id,
                        rank,
                        tier: tier.into(),
                        sample_count: n,
                        pick_rate: pr,
                        win_rate: wr,
                    }),
                    stages: [None, None, None, None],
                },
            );
        }

        let he = AramkitHeroHighElo {
            champion_id: 45,
            version: "16.24".into(),
            data_date: "2026-12-20".into(),
            builds: vec![
                AramkitHeroBuildProfile {
                    archetype: "ap".into(),
                    item_ids: vec![6655, 3089, 3135],
                    sample_count: 2000,
                    pick_rate: 0.20,
                    win_rate: 0.48,
                },
                AramkitHeroBuildProfile {
                    archetype: "ap".into(),
                    item_ids: vec![6657, 3089, 3135],
                    sample_count: 5000,
                    pick_rate: 0.40,
                    win_rate: 0.52,
                },
            ],
            augment_combinations: vec![
                // 55-game outlier must be filtered out
                AramkitAugmentCombo {
                    augment_ids: [1062, 2100],
                    sample_count: 55,
                    pick_rate: 0.0001,
                    win_rate: 0.7455,
                },
                AramkitAugmentCombo {
                    augment_ids: [1030, 1098],
                    sample_count: 6419,
                    pick_rate: 0.0146,
                    win_rate: 0.5976,
                },
                AramkitAugmentCombo {
                    augment_ids: [1030, 3051],
                    sample_count: 2944,
                    pick_rate: 0.0067,
                    win_rate: 0.5988,
                },
            ],
            augment_stats,
            high_elo_items: vec![
                AramkitHeroItemStat {
                    item_id: 6655,
                    sample_count: 10_000,
                    pick_rate: 0.05,
                    win_rate: 0.53,
                },
                AramkitHeroItemStat {
                    item_id: 3008,
                    sample_count: 107_855,
                    pick_rate: 0.1889,
                    win_rate: 0.5244,
                },
                AramkitHeroItemStat {
                    item_id: 3089,
                    sample_count: 408_706,
                    pick_rate: 0.7158,
                    win_rate: 0.5067,
                },
                AramkitHeroItemStat {
                    item_id: 9999,
                    sample_count: 30,
                    pick_rate: 0.0001,
                    win_rate: 0.70,
                },
            ],
            ..Default::default()
        };

        enrich_hero_build(&mut detail, Some(&he));

        // #2: Top 3 augments now follow high-Elo win rate, not 101 popularity
        assert_eq!(detail.augments[0].augment_id, 1180);
        assert_eq!(detail.augments[1].augment_id, 1004);
        assert_eq!(detail.augments[2].augment_id, 1030);
        let super_evil = detail
            .augments
            .iter()
            .find(|a| a.augment_id == 1390)
            .expect("super evil");
        assert_eq!(super_evil.grade, "B");
        assert_eq!(super_evil.level, "kGold");

        // #3: 55-game combo filtered; 6419-game combo ranks above 2944-game combo after EB shrinkage
        assert_eq!(detail.augment_combos.len(), 2);
        assert_eq!(detail.augment_combos[0].augment_ids, [1030, 1098]);
        assert_eq!(detail.augment_combos[1].augment_ids, [1030, 3051]);

        // #5: High-Elo single items prepended, Luden's (6655) excluded when luden_filtered, tiny-sample 9999 excluded
        assert_eq!(detail.situational[0].item_ids, vec![3008, 3089]);
        assert_eq!(detail.situational[1].item_ids, vec![3157, 3135]);
    }
}
