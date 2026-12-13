//! Curated high-Elo KIWI (Hextech ARAM) hero guides + global high-Elo merge + anti-Luden filter.
//!
//! 3-layer precedence for skill order & core builds:
//! 1. Curated high-Elo KIWI consensus (`data/kiwi-guides.json`, compiled into the binary)
//! 2. Global high-Elo `aramkit` stats (`pick_rate >= 5% && sample_count >= 300`, sorted by `win_rate`,
//!    with automatic Anti-Luden demotion unless Luden's beats the best non-Luden build by > 1.5%)
//! 3. 101 fallback (also passed through the Anti-Luden filter; preserves 101 augments/starter/boots/6-item pool)

use crate::sources::aramkit::AramkitHeroHighElo;
use crate::sources::hex101::{
    HeroKiwiGuideSummary, HexAugmentCombo, HexBuildArchetype, HexBuildItemRow, HexHeroBuildDetail,
    HexSkillPlan, HexSummonerPair,
};
use serde::Deserialize;
use std::collections::HashMap;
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
    let luden_strongly_better =
        best_luden_wr > 0.0 && best_non_wr > 0.0 && (best_luden_wr - best_non_wr) > LUDEN_KEEP_WINRATE_MARGIN;

    if luden_strongly_better {
        // Genuine single-target burst outlier (e.g. Xerath, Nidalee, LeBlanc, Zoe)
        let mut combined = with_luden;
        combined.extend(non_luden);
        combined.sort_by(cmp_wr);
        *rows = combined;
        false
    } else {
        // Demote Luden's below non-Luden builds
        let mut combined = non_luden;
        combined.extend(with_luden);
        *rows = combined;
        original_top_had_luden || best_non_wr >= best_luden_wr - LUDEN_KEEP_WINRATE_MARGIN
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

            detail.skills = gated
                .into_iter()
                .take(3)
                .map(|s| HexSkillPlan {
                    qwe: s.order,
                    seq: Vec::new(),
                    pick_rate: Some(s.pick_rate),
                    win_rate: Some(s.win_rate),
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
    if apply_anti_luden_reorder(&mut detail.first_items) {
        luden_filtered = true;
    }

    // --- 3.5. Populate Dual-Augment Combos, High-Elo Summoners, and Multi-Archetype Core Routes ---
    if let Some(he) = high_elo {
        let mut combos: Vec<HexAugmentCombo> = he
            .augment_combinations
            .iter()
            .filter(|c| c.sample_count >= 40 && c.win_rate >= 0.56)
            .map(|c| HexAugmentCombo {
                augment_ids: c.augment_ids,
                sample_count: c.sample_count,
                pick_rate: c.pick_rate,
                win_rate: c.win_rate,
            })
            .collect();
        combos.sort_by(|a, b| {
            b.win_rate
                .total_cmp(&a.win_rate)
                .then_with(|| b.sample_count.cmp(&a.sample_count))
        });
        detail.augment_combos = combos;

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
                .take(2)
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

        let mut arch_list: Vec<HexBuildArchetype> = Vec::new();
        for arch in &he.archetypes {
            let mut rows: Vec<HexBuildItemRow> = arch
                .profiles
                .iter()
                .filter(|p| p.item_ids.len() >= 2)
                .map(|p| HexBuildItemRow {
                    item_ids: p.item_ids.clone(),
                    pick_rate: Some(p.pick_rate),
                    win_rate: Some(p.win_rate),
                })
                .collect();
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
}
