//! Approved 27-tag player personality & playstyle engine (up to 5 color-coded tags per player).
//!
//! All triggers operate strictly on real persisted SGP/LCU match telemetry, DDragon item stats,
//! and 101 five-tier Hextech augment ratings. Percentage/average tags enforce n >= 8 valid games;
//! real-time streaks (>= 4 W/L) and concrete Pentakills are exempt from the sample floor.

use crate::lcu::matches::{RecentTeammateStat, ScoredMatchItem};
use crate::scoring::{DataSourceKind, AGGREGATION_WINDOW};
use crate::sources::ddragon::DDragonCatalog;
use crate::sources::hex101::HexDataSnapshot;
use crate::storage::NormalizedParticipant;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Cap applied strictly on the 10-player Ongoing Game board (excluding premade/tier/flash).
/// Personal profile pages display ALL triggered tags sorted by priority.
pub const ONGOING_GAME_MAX_FUN_TAGS: usize = 5;
const MIN_VALID_SAMPLES: usize = 8;

/// Known Grievous Wounds component & completed item base IDs (fallback when DDragon is uncached).
const KNOWN_GW_BASE_IDS: &[u32] = &[3123, 3916, 3076, 3165, 3033, 3075, 6609, 3011];
const SERPENTS_FANG_ID: u32 = 6695;
const COLLECTOR_ID: u32 = 6676;
const WARMOG_ID: u32 = 3083;
const ZHONYA_ID: u32 = 3157;
const BURN_BASE_IDS: &[u32] = &[6653, 2503, 3118];
/// Permanent stacking items (excluding Tear of the Goddess series):
/// 心之钢 (3084), 狂妄 (6697), 黑暗封印 (1082), 梅贾的窃魂卷 (3041),
/// 时光之杖 (6657 / 3027).
const STACKING_BASE_IDS: &[u32] = &[3084, 6697, 1082, 3041, 6657, 3027];
/// Tear of the Goddess series (水滴系列):
/// 女神之泪 (3070), 大天使/炽天使 (3003/3040), 魔宗/魔切 (3004/3042),
/// 凛冬/末日寒冬 (3119/3121), 耳语头环/歌之权冠 (2526/2530).
const TEAR_BASE_IDS: &[u32] = &[3070, 3003, 3040, 3004, 3042, 3119, 3121, 2526, 2530];

const SPELL_EXHAUST: u32 = 3;
const SPELL_SNOWBALL: u32 = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FunTagTone {
    /// Gold/amber highlight & positive badges
    Highlight,
    /// Cyan/blue playstyle badges
    Style,
    /// Violet/orange humorous & meme badges
    Meme,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerFunTag {
    pub id: String,
    pub label: String,
    pub tone: FunTagTone,
    pub detail: String,
}

struct CandidateTag {
    tag: PlayerFunTag,
    priority: u32,
}

fn has_base_item(items: &[u32; 7], target_base: u32) -> bool {
    items[0..6]
        .iter()
        .any(|&id| id > 0 && (id == target_base || id % 10_000 == target_base))
}

fn has_any_base_item(items: &[u32; 7], bases: &[u32]) -> bool {
    bases.iter().any(|&b| has_base_item(items, b))
}

fn is_team_conscience_item(id: u32, catalog: &DDragonCatalog) -> bool {
    if id == 0 {
        return false;
    }
    let base = id % 10_000;
    if base == SERPENTS_FANG_ID || KNOWN_GW_BASE_IDS.contains(&base) {
        return true;
    }
    catalog
        .items
        .get(&id)
        .map(|m| m.has_grievous_wounds)
        .unwrap_or(false)
}

fn count_mana_items(items: &[u32; 7], catalog: &DDragonCatalog) -> usize {
    items[0..6]
        .iter()
        .filter(|&&id| {
            id > 0
                && catalog
                    .items
                    .get(&id)
                    .map(|m| m.has_mana)
                    .unwrap_or(false)
        })
        .count()
}

fn has_spell(p: &NormalizedParticipant, spell_id: u32) -> bool {
    p.spell1_id == spell_id || p.spell2_id == spell_id
}

/// Compute up to 5 color-coded personality/fun tags for a player in the given queue filter.
pub fn compute_player_fun_tags(
    queue_filter: &str,
    scored_matches: &[ScoredMatchItem],
    recent_teammates: &[RecentTeammateStat],
    catalog: &DDragonCatalog,
    hex_data: &HexDataSnapshot,
) -> Vec<PlayerFunTag> {
    let valid: Vec<&ScoredMatchItem> = scored_matches
        .iter()
        .filter(|m| !m.is_remake)
        .take(AGGREGATION_WINDOW)
        .collect();
    let n = valid.len();
    if n == 0 {
        return Vec::new();
    }

    let is_aram_like = queue_filter == "kiwi" || queue_filter == "aram";
    let is_kiwi = queue_filter == "kiwi";
    let is_ranked = queue_filter == "ranked";

    let mut cands: Vec<CandidateTag> = Vec::new();

    // --- Real-time streak (#26, exempt from n >= 8) ---
    let first_win = valid[0].me.participant.win;
    let streak = valid
        .iter()
        .take_while(|m| m.me.participant.win == first_win)
        .count();
    if streak >= 4 {
        if first_win {
            cands.push(CandidateTag {
                tag: PlayerFunTag {
                    id: "hot_streak".to_string(),
                    label: format!("手感火热 · {streak}连胜"),
                    tone: FunTagTone::Highlight,
                    detail: format!("当前同模式已豪取 {streak} 连胜"),
                },
                priority: 96 + (streak.min(10) as u32),
            });
        } else {
            cands.push(CandidateTag {
                tag: PlayerFunTag {
                    id: "tilt_streak".to_string(),
                    label: format!("渡劫中 · {streak}连败"),
                    tone: FunTagTone::Meme,
                    detail: format!("当前同模式已连续 {streak} 场失利，急需一场翻身仗"),
                },
                priority: 95 + (streak.min(10) as u32),
            });
        }
    }

    // --- Multi-kill highlight (#27, Pentakill exempt from n >= 8) ---
    let total_pentas: u32 = valid.iter().map(|m| m.me.participant.penta_kills).sum();
    let total_quadras: u32 = valid.iter().map(|m| m.me.participant.quadra_kills).sum();
    if total_pentas >= 1 {
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "pentakill".to_string(),
                label: "五杀战神".to_string(),
                tone: FunTagTone::Highlight,
                detail: format!("近 {n} 场拿过 {total_pentas} 次五杀"),
            },
            priority: 110,
        });
    } else if total_quadras >= 2 {
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "quadrakill".to_string(),
                label: "四杀常客".to_string(),
                tone: FunTagTone::Highlight,
                detail: format!("近 {n} 场斩获 {total_quadras} 次四杀"),
            },
            priority: 86,
        });
    }

    // Sample-floor gate for all rate/average personality tags
    if n < MIN_VALID_SAMPLES {
        return finalize_tags(cands);
    }

    let nf = n as f64;

    // Accumulators across valid matches (<= 20)
    let mut collector_games = 0usize;
    let mut stacking_games = 0usize;
    let mut tear_games = 0usize;
    let mut warmog_games = 0usize;
    let mut burn_games = 0usize;
    let mut zhonya_games = 0usize;
    let mut conscience_games = 0usize;
    let mut mana_anxiety_games = 0usize;
    let mut exhaust_games = 0usize;
    let mut snowball_games = 0usize;
    let mut first_blood_games = 0usize;

    let mut deaths_sum = 0.0;
    let mut assists_sum = 0.0;
    let mut kp_sum = 0.0;
    let mut kill_share_sum = 0.0;
    let mut dmg_share_sum = 0.0;
    let mut tank_share_sum = 0.0;
    let mut turret_share_sum = 0.0;
    let mut turret_valid_games = 0usize;
    let mut cc_share_sum = 0.0;
    let mut cc_sec_sum = 0.0;
    let mut dead_ratio_sum = 0.0;
    let mut unspent_gold_sum = 0.0;

    let mut sgp_hs_share_sum = 0.0;
    let mut sgp_hs_games = 0usize;
    let mut sgp_hs_high_games = 0usize;

    let mut sr_non_sup_cs_sum = 0.0;
    let mut sr_non_sup_games = 0usize;
    let mut sr_sup_vis_sum = 0.0;
    let mut sr_sup_games = 0usize;
    let mut sr_non_sup_vis_sum = 0.0;

    // champion_id -> (games, wins)
    let mut champ_counts: HashMap<i64, (usize, usize)> = HashMap::new();
    let mut unique_champs: HashSet<i64> = HashSet::new();

    // 101 five-tier augment tracking for KIWI
    let aug_tier_map: HashMap<u32, &str> = hex_data
        .augments
        .iter()
        .map(|r| (r.augment_id, r.value_tier.as_str()))
        .collect();
    let mut hex_known_augs = 0usize;
    let mut hex_hang_augs = 0usize;
    let mut hex_la_augs = 0usize;

    for m in &valid {
        let me = &m.me.participant;
        let mins = (m.game_duration_sec as f64 / 60.0).max(1.0);
        let dur_sec = (m.game_duration_sec as f64).max(1.0);

        if has_base_item(&me.items, COLLECTOR_ID) {
            collector_games += 1;
        }
        if has_any_base_item(&me.items, STACKING_BASE_IDS) {
            stacking_games += 1;
        }
        if has_any_base_item(&me.items, TEAR_BASE_IDS) {
            tear_games += 1;
        }
        if has_base_item(&me.items, WARMOG_ID) {
            warmog_games += 1;
        }
        if has_any_base_item(&me.items, BURN_BASE_IDS) {
            burn_games += 1;
        }
        if has_base_item(&me.items, ZHONYA_ID) {
            zhonya_games += 1;
        }
        if me.items[0..6].iter().any(|&id| is_team_conscience_item(id, catalog)) {
            conscience_games += 1;
        }
        if count_mana_items(&me.items, catalog) >= 2 {
            mana_anxiety_games += 1;
        }
        if has_spell(me, SPELL_EXHAUST) {
            exhaust_games += 1;
        }
        if has_spell(me, SPELL_SNOWBALL) {
            snowball_games += 1;
        }
        if me.first_blood_kill {
            first_blood_games += 1;
        }

        deaths_sum += me.deaths as f64;
        assists_sum += me.assists as f64;
        cc_sec_sum += me.time_ccing_others.max(0.0);
        dead_ratio_sum += (me.total_time_spent_dead_sec.max(0.0) / dur_sec).clamp(0.0, 1.0);
        unspent_gold_sum += (me.gold_earned - me.gold_spent).max(0.0);

        let teammates: Vec<&NormalizedParticipant> = m
            .participants
            .iter()
            .map(|sp| &sp.participant)
            .filter(|p| p.team_id == me.team_id)
            .collect();

        let team_kills: f64 = teammates.iter().map(|p| p.kills as f64).sum::<f64>().max(1.0);
        let team_dmg: f64 = teammates
            .iter()
            .map(|p| p.damage_to_champions.max(0.0))
            .sum::<f64>()
            .max(1.0);
        let team_tank: f64 = teammates
            .iter()
            .map(|p| (p.damage_taken + p.damage_self_mitigated).max(0.0))
            .sum::<f64>()
            .max(1.0);
        let team_turret: f64 = teammates
            .iter()
            .map(|p| p.damage_to_turrets.max(0.0))
            .sum();
        let team_cc: f64 = teammates
            .iter()
            .map(|p| p.time_ccing_others.max(0.0))
            .sum::<f64>()
            .max(1.0);

        kp_sum += ((me.kills + me.assists) as f64 / team_kills).clamp(0.0, 1.0);
        kill_share_sum += (me.kills as f64 / team_kills).clamp(0.0, 1.0);
        dmg_share_sum += (me.damage_to_champions.max(0.0) / team_dmg).clamp(0.0, 1.0);
        tank_share_sum += ((me.damage_taken + me.damage_self_mitigated).max(0.0) / team_tank).clamp(0.0, 1.0);
        cc_share_sum += (me.time_ccing_others.max(0.0) / team_cc).clamp(0.0, 1.0);

        if team_turret >= 500.0 {
            turret_share_sum += (me.damage_to_turrets.max(0.0) / team_turret).clamp(0.0, 1.0);
            turret_valid_games += 1;
        }

        // SGP-only ally heal + shield telemetry (#7 救世奶妈)
        if m.data_source == DataSourceKind::SgpFull
            && (me.heals_on_teammates.is_some() || me.shielded_on_teammates.is_some())
        {
            let my_hs = me.heals_on_teammates.unwrap_or(0.0).max(0.0)
                + me.shielded_on_teammates.unwrap_or(0.0).max(0.0);
            let team_hs: f64 = teammates
                .iter()
                .map(|p| {
                    p.heals_on_teammates.unwrap_or(0.0).max(0.0)
                        + p.shielded_on_teammates.unwrap_or(0.0).max(0.0)
                })
                .sum();
            sgp_hs_games += 1;
            if team_hs >= 1000.0 {
                let share = (my_hs / team_hs).clamp(0.0, 1.0);
                sgp_hs_share_sum += share;
                if share >= 0.45 && my_hs >= 2500.0 {
                    sgp_hs_high_games += 1;
                }
            }
        }

        if is_ranked {
            let pos = me.team_position.trim().to_ascii_uppercase();
            let role_is_sup = m
                .me
                .score
                .as_ref()
                .map(|s| matches!(s.dominant_role.as_str(), "软辅" | "硬辅" | "法游辅"))
                .unwrap_or(false);
            let is_sup = pos == "UTILITY" || pos == "SUPPORT" || (pos.is_empty() && role_is_sup);
            let vis_pm = me.vision_score.max(0.0) / mins;
            if is_sup {
                sr_sup_games += 1;
                sr_sup_vis_sum += vis_pm;
            } else {
                sr_non_sup_games += 1;
                sr_non_sup_cs_sum += me.cs as f64 / mins;
                sr_non_sup_vis_sum += vis_pm;
            }
        }

        let cc_entry = champ_counts.entry(me.champion_id).or_insert((0, 0));
        cc_entry.0 += 1;
        if me.win {
            cc_entry.1 += 1;
        }
        unique_champs.insert(me.champion_id);

        if is_kiwi && !aug_tier_map.is_empty() {
            for &aug_id in &me.augments {
                if let Some(&tier) = aug_tier_map.get(&aug_id) {
                    hex_known_augs += 1;
                    if tier == "夯" {
                        hex_hang_augs += 1;
                    } else if tier == "拉完了" {
                        hex_la_augs += 1;
                    }
                }
            }
        }
    }

    let avg_deaths = deaths_sum / nf;
    let avg_assists = assists_sum / nf;
    let avg_kp = kp_sum / nf;
    let avg_kill_share = kill_share_sum / nf;
    let avg_dmg_share = dmg_share_sum / nf;
    let avg_tank_share = tank_share_sum / nf;
    let avg_cc_share = cc_share_sum / nf;
    let avg_cc_sec = cc_sec_sum / nf;
    let avg_dead_ratio = dead_ratio_sum / nf;
    let avg_unspent_gold = unspent_gold_sum / nf;

    // #1 收集者
    if collector_games >= 3 && (collector_games as f64 / nf) >= 0.25 {
        let pct = (collector_games as f64 / nf * 100.0).round() as u32;
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "collector".to_string(),
                label: "收集者".to_string(),
                tone: FunTagTone::Meme,
                detail: format!("近 {n} 场中有 {collector_games} 场出收集者（{pct}%）"),
            },
            priority: 88 + (pct / 10),
        });
    }

    // #2 叠层狂魔（合并心之钢/狂妄/黑暗封印/杀人书/时光之杖/育恩塔尔等叠层装备，不含水滴系列）
    if stacking_games >= 3 && (stacking_games as f64 / nf) >= 0.25 {
        let pct = (stacking_games as f64 / nf * 100.0).round() as u32;
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "stacking_maniac".to_string(),
                label: "叠层狂魔".to_string(),
                tone: FunTagTone::Meme,
                detail: format!("近 {n} 场中有 {stacking_games} 场出心之钢/狂妄/杀人书/时光等叠层装（{pct}%）"),
            },
            priority: 87 + (pct / 10),
        });
    }

    // #3 狂徒永动机 (KIWI / ARAM)
    if is_aram_like && warmog_games >= 3 && (warmog_games as f64 / nf) >= 0.25 {
        let pct = (warmog_games as f64 / nf * 100.0).round() as u32;
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "warmog".to_string(),
                label: "狂徒永动机".to_string(),
                tone: FunTagTone::Style,
                detail: format!("近 {n} 场中有 {warmog_games} 场出狂徒铠甲（{pct}%）"),
            },
            priority: 76 + (pct / 12),
        });
    }

    // #13 我真要哭了（水滴系列：女神之泪/大天使/炽天使/魔宗/魔切/凛冬/末日寒冬/耳语头环/歌之权冠）
    if tear_games >= 3 && (tear_games as f64 / nf) >= 0.25 {
        let pct = (tear_games as f64 / nf * 100.0).round() as u32;
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "tear_stacker".to_string(),
                label: "我真要哭了".to_string(),
                tone: FunTagTone::Meme,
                detail: format!("近 {n} 场中有 {tear_games} 场出女神之泪系列装备（{pct}%）"),
            },
            priority: 85 + (pct / 12),
        });
    }

    // #14 折磨烧烤师
    if burn_games >= 4 && (burn_games as f64 / nf) >= 0.40 {
        let pct = (burn_games as f64 / nf * 100.0).round() as u32;
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "burn_chef".to_string(),
                label: "折磨烧烤师".to_string(),
                tone: FunTagTone::Style,
                detail: format!("近 {n} 场中有 {burn_games} 场出大面具/黯炎火炬/残疫（{pct}%）"),
            },
            priority: 74 + (pct / 15),
        });
    }

    // #15 金身艺术家
    if zhonya_games >= 3 && (zhonya_games as f64 / nf) >= 0.35 {
        let pct = (zhonya_games as f64 / nf * 100.0).round() as u32;
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "zhonya_artist".to_string(),
                label: "金身艺术家".to_string(),
                tone: FunTagTone::Style,
                detail: format!("近 {n} 场中有 {zhonya_games} 场出中娅沙漏（{pct}%）"),
            },
            priority: 72 + (pct / 15),
        });
    }

    // #16 团队良心 (重伤小件 / 成装 / 巨蛇之牙 >= 35%)
    if conscience_games >= 3 && (conscience_games as f64 / nf) >= 0.35 {
        let pct = (conscience_games as f64 / nf * 100.0).round() as u32;
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "team_conscience".to_string(),
                label: "团队良心".to_string(),
                tone: FunTagTone::Highlight,
                detail: format!("近 {n} 场中有 {conscience_games} 场主动补重伤装备或巨蛇之牙（{pct}%）"),
            },
            priority: 84 + (pct / 12),
        });
    }

    // #20 蓝量焦虑症 (单局出 >= 2 件基础属性含蓝量装备占比 >= 30%)
    if mana_anxiety_games >= 3 && (mana_anxiety_games as f64 / nf) >= 0.30 {
        let pct = (mana_anxiety_games as f64 / nf * 100.0).round() as u32;
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "mana_anxiety".to_string(),
                label: "蓝量焦虑症".to_string(),
                tone: FunTagTone::Meme,
                detail: format!("近 {n} 场中有 {mana_anxiety_games} 场单局出 ≥2 件基础蓝量装备（{pct}%）"),
            },
            priority: 82 + (pct / 12),
        });
    }

    // #18 大乱斗虚弱怪 (KIWI / ARAM)
    if is_aram_like && exhaust_games >= 4 && (exhaust_games as f64 / nf) >= 0.35 {
        let pct = (exhaust_games as f64 / nf * 100.0).round() as u32;
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "aram_exhaust".to_string(),
                label: "大乱斗虚弱怪".to_string(),
                tone: FunTagTone::Meme,
                detail: format!("近 {n} 场中有 {exhaust_games} 场携带虚弱（{pct}%）"),
            },
            priority: 89 + (pct / 12),
        });
    }

    // #19 雪球莽夫 (KIWI / ARAM)
    if is_aram_like && (snowball_games as f64 / nf) >= 0.80 && avg_deaths >= 9.0 {
        let pct = (snowball_games as f64 / nf * 100.0).round() as u32;
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "snowball_berserker".to_string(),
                label: "雪球莽夫".to_string(),
                tone: FunTagTone::Meme,
                detail: format!("雪球携带率 {pct}% 且场均阵亡 {avg_deaths:.1} 次，砸中必飞"),
            },
            priority: 81,
        });
    }

    // #17 大乱斗守财奴 (KIWI / ARAM)
    if is_aram_like && avg_unspent_gold >= 2800.0 {
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "aram_miser".to_string(),
                label: "大乱斗守财奴".to_string(),
                tone: FunTagTone::Meme,
                detail: format!("场均带着 {:.0} 未花费金币逛街，宁死不回家买装", avg_unspent_gold),
            },
            priority: 80,
        });
    }

    // #4 玻璃大炮
    let glass_death_floor = if is_aram_like { 10.0 } else { 7.5 };
    if avg_dmg_share >= 0.27 && avg_deaths >= glass_death_floor {
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "glass_cannon".to_string(),
                label: "玻璃大炮".to_string(),
                tone: FunTagTone::Meme,
                detail: format!(
                    "场均伤害占比 {:.1}% 且场均阵亡 {:.1} 次，极致互换流",
                    avg_dmg_share * 100.0,
                    avg_deaths
                ),
            },
            priority: 79,
        });
    }

    // #5 全图挨打王
    if avg_tank_share >= 0.28 {
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "damage_sponge".to_string(),
                label: "全图挨打王".to_string(),
                tone: FunTagTone::Style,
                detail: format!("场均有效承伤占比高达 {:.1}%", avg_tank_share * 100.0),
            },
            priority: 77,
        });
    }

    // #6 拆迁大队长
    if turret_valid_games >= 5 && (turret_share_sum / turret_valid_games as f64) >= 0.32 {
        let pct = turret_share_sum / turret_valid_games as f64 * 100.0;
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "turret_wrecker".to_string(),
                label: "拆迁大队长".to_string(),
                tone: FunTagTone::Style,
                detail: format!("有效对局场均推塔伤害占全队 {:.1}%", pct),
            },
            priority: 75,
        });
    }

    // #7 救世奶妈 (SGP-only, never triggers on LCU fallback)
    if sgp_hs_games >= 5 && sgp_hs_high_games >= 3 {
        let avg_hs_pct = sgp_hs_share_sum / sgp_hs_games as f64 * 100.0;
        if avg_hs_pct >= 32.0 {
            cands.push(CandidateTag {
                tag: PlayerFunTag {
                    id: "lifesaver_healer".to_string(),
                    label: "救世奶妈".to_string(),
                    tone: FunTagTone::Highlight,
                    detail: format!(
                        "SGP 遥测 {sgp_hs_games} 场中 {sgp_hs_high_games} 场包办全队 ≥45% 队友治盾（场均 {:.1}%）",
                        avg_hs_pct
                    ),
                },
                priority: 83,
            });
        }
    }

    // #8 绝活哥 / 执念绝活
    if let Some((&top_cid, &(cg, cw))) = champ_counts.iter().max_by_key(|(_, (g, _))| *g) {
        if cg >= 5 && (cg as f64 / nf) >= 0.35 {
            let wr = cw as f64 / cg as f64;
            let cname = catalog
                .champions
                .get(&top_cid)
                .map(|c| c.name.as_str())
                .unwrap_or("本命英雄");
            let (id, label, tone) = if wr >= 0.52 {
                ("otp", format!("{cname}绝活"), FunTagTone::Highlight)
            } else if wr < 0.45 {
                ("obsessed_otp", format!("{cname}执念"), FunTagTone::Meme)
            } else {
                ("otp", format!("{cname}专精"), FunTagTone::Style)
            };
            cands.push(CandidateTag {
                tag: PlayerFunTag {
                    id: id.to_string(),
                    label,
                    tone,
                    detail: format!("近 {n} 场选用 {cname} {cg} 场（胜率 {:.0}%）", wr * 100.0),
                },
                priority: 86,
            });
        }
    }

    // #9 英雄海
    if n >= 16 && unique_champs.len() >= 14 {
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "champion_ocean".to_string(),
                label: "英雄海".to_string(),
                tone: FunTagTone::Style,
                detail: format!("近 {n} 场使用了 {} 位不同英雄", unique_champs.len()),
            },
            priority: 73,
        });
    }

    // #10 补刀机器 (Ranked only)
    if is_ranked && sr_non_sup_games >= 5 {
        let cs_pm = sr_non_sup_cs_sum / sr_non_sup_games as f64;
        if cs_pm >= 7.5 {
            cands.push(CandidateTag {
                tag: PlayerFunTag {
                    id: "cs_machine".to_string(),
                    label: "补刀机器".to_string(),
                    tone: FunTagTone::Highlight,
                    detail: format!("非辅助位场均补刀 {cs_pm:.1} / 分"),
                },
                priority: 84,
            });
        }
    }

    // #11 峡谷灯塔 (Ranked only)
    if is_ranked {
        let sup_ok = sr_sup_games >= 4 && (sr_sup_vis_sum / sr_sup_games as f64) >= 1.8;
        let non_sup_ok = sr_non_sup_games >= 5 && (sr_non_sup_vis_sum / sr_non_sup_games as f64) >= 1.1;
        if sup_ok || non_sup_ok {
            let vis_pm = if sup_ok {
                sr_sup_vis_sum / sr_sup_games as f64
            } else {
                sr_non_sup_vis_sum / sr_non_sup_games as f64
            };
            cands.push(CandidateTag {
                tag: PlayerFunTag {
                    id: "vision_beacon".to_string(),
                    label: "峡谷灯塔".to_string(),
                    tone: FunTagTone::Highlight,
                    detail: format!("峡谷排位场均视野得分 {vis_pm:.2} / 分"),
                },
                priority: 81,
            });
        }
    }

    // #12 车队常客
    if let Some(top_mate) = recent_teammates.first() {
        if top_mate.games >= 5 {
            let name = if top_mate.game_name.is_empty() {
                "固定搭子"
            } else {
                top_mate.game_name.as_str()
            };
            cands.push(CandidateTag {
                tag: PlayerFunTag {
                    id: "premade_regular".to_string(),
                    label: "车队常客".to_string(),
                    tone: FunTagTone::Style,
                    detail: format!("近 60 场同模式与 {name} 同队 {} 场（{}胜{}负）", top_mate.games, top_mate.wins, top_mate.losses),
                },
                priority: 71,
            });
        }
    }

    // #21 教科书抢头
    if avg_kill_share >= 0.30 && avg_dmg_share < 0.22 {
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "kill_stealer".to_string(),
                label: "教科书抢头".to_string(),
                tone: FunTagTone::Meme,
                detail: format!(
                    "击杀占全队 {:.1}%，但伤害占比仅 {:.1}%",
                    avg_kill_share * 100.0,
                    avg_dmg_share * 100.0
                ),
            },
            priority: 83,
        });
    }

    // #22 黑屏 VIP
    if avg_dead_ratio >= 0.26 {
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "grey_screen_vip".to_string(),
                label: "黑屏 VIP".to_string(),
                tone: FunTagTone::Meme,
                detail: format!("场均 {:.1}% 的对局时间都在黑白电视读秒", avg_dead_ratio * 100.0),
            },
            priority: 82,
        });
    }

    // #23 罚站大师
    if avg_cc_share >= 0.38 && avg_cc_sec >= 35.0 {
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "cc_master".to_string(),
                label: "罚站大师".to_string(),
                tone: FunTagTone::Style,
                detail: format!("场均控制 {avg_cc_sec:.1} 秒，占全队 {:.1}%", avg_cc_share * 100.0),
            },
            priority: 76,
        });
    }

    // #24 团战粘合剂
    let assist_floor = if is_aram_like { 22.0 } else { 13.0 };
    if avg_assists >= assist_floor && avg_kp >= 0.75 {
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "teamfight_glue".to_string(),
                label: "团战粘合剂".to_string(),
                tone: FunTagTone::Style,
                detail: format!("场均助攻 {avg_assists:.1}，参团率 {:.1}%", avg_kp * 100.0),
            },
            priority: 75,
        });
    }

    // #25 天胡欧皇 / 逆天改命 (KIWI + 101 five-tier ratings)
    if is_kiwi && hex_known_augs >= 12 {
        let hang_rate = hex_hang_augs as f64 / hex_known_augs as f64;
        let la_rate = hex_la_augs as f64 / hex_known_augs as f64;
        if hang_rate >= 0.35 {
            cands.push(CandidateTag {
                tag: PlayerFunTag {
                    id: "hex_blessed".to_string(),
                    label: "天胡欧皇".to_string(),
                    tone: FunTagTone::Highlight,
                    detail: format!(
                        "近 {n} 场已选 {hex_known_augs} 个已知评级强化中「夯」档占 {:.0}%",
                        hang_rate * 100.0
                    ),
                },
                priority: 90 + (hang_rate * 10.0) as u32,
            });
        } else if la_rate >= 0.30 {
            cands.push(CandidateTag {
                tag: PlayerFunTag {
                    id: "hex_cursed".to_string(),
                    label: "逆天改命".to_string(),
                    tone: FunTagTone::Meme,
                    detail: format!(
                        "近 {n} 场已选 {hex_known_augs} 个强化中「拉完了」档占 {:.0}%",
                        la_rate * 100.0
                    ),
                },
                priority: 88 + (la_rate * 10.0) as u32,
            });
        }
    }

    // #27 一血狂魔
    if first_blood_games >= 3 && (first_blood_games as f64 / nf) >= 0.25 {
        let pct = (first_blood_games as f64 / nf * 100.0).round() as u32;
        cands.push(CandidateTag {
            tag: PlayerFunTag {
                id: "first_blood".to_string(),
                label: "一血狂魔".to_string(),
                tone: FunTagTone::Highlight,
                detail: format!("近 {n} 场中有 {first_blood_games} 场亲手斩获一血（{pct}%）"),
            },
            priority: 85,
        });
    }

    finalize_tags(cands)
}

fn finalize_tags(mut cands: Vec<CandidateTag>) -> Vec<PlayerFunTag> {
    cands.sort_by(|a, b| b.priority.cmp(&a.priority).then_with(|| a.tag.id.cmp(&b.tag.id)));
    cands.into_iter().map(|c| c.tag).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lcu::matches::ScoredParticipant;
    use crate::sources::ddragon::ItemMeta;
    use crate::sources::hex101::HexAugmentRankRow;

    fn mk_part(puuid: &str, team_id: u32, win: bool, items: [u32; 7]) -> ScoredParticipant {
        ScoredParticipant {
            participant: NormalizedParticipant {
                puuid: puuid.to_string(),
                game_name: puuid.to_string(),
                tag_line: "0001".to_string(),
                champion_id: 222,
                team_id,
                win,
                kills: 10,
                deaths: 6,
                assists: 14,
                champ_level: 18,
                damage_to_champions: 35_000.0,
                damage_taken: 20_000.0,
                damage_self_mitigated: 8_000.0,
                damage_to_turrets: 2_000.0,
                time_ccing_others: 15.0,
                enemy_champion_immobilizations: Some(6.0),
                heals_on_teammates: Some(0.0),
                shielded_on_teammates: Some(0.0),
                gold_earned: 16_000.0,
                gold_spent: 15_200.0,
                total_time_spent_dead_sec: 120.0,
                spell1_id: 4,
                spell2_id: 32,
                items,
                augments: vec![1001, 1002],
                cs: 40,
                vision_score: 0.0,
                damage_to_objectives: 1000.0,
                team_position: String::new(),
                penta_kills: 0,
                quadra_kills: 0,
                first_blood_kill: false,
                double_kills: 0,
                triple_kills: 0,
                total_heal: 0.0,
                magic_damage_to_champions: 10_000.0,
                physical_damage_to_champions: 20_000.0,
                true_damage_to_champions: 5_000.0,
                solo_kills: 0,
                knock_enemy_into_team_and_kill: 0,
                kills_near_enemy_turret: 0,
                kills_under_own_turret: 0,
                annual_extras: Default::default(),
            },
            score: None,
        }
    }

    fn mk_scored_match(idx: i64, win: bool, items: [u32; 7], src: DataSourceKind) -> ScoredMatchItem {
        let me = mk_part("me", 100, win, items);
        let ally = mk_part("ally", 100, win, [0; 7]);
        ScoredMatchItem {
            game_id: idx,
            platform_match_id: format!("HN1_{idx}"),
            queue_id: 2400,
            game_creation_ms: idx * 1000,
            game_duration_sec: 1000,
            game_mode: "KIWI".to_string(),
            is_remake: false,
            data_source: src,
            me: me.clone(),
            participants: vec![me, ally],
            insights: Vec::new(),
        }
    }

    fn mk_item(id: u32, has_mana: bool, has_gw: bool) -> ItemMeta {
        ItemMeta {
            id,
            name: format!("Item{id}"),
            gold_total: 2800,
            has_mana,
            has_grievous_wounds: has_gw,
            ..Default::default()
        }
    }

    #[test]
    fn triggers_approved_item_and_hex_tags_and_caps_at_five() {
        let mut catalog = DDragonCatalog::default();
        catalog.items.insert(2503, mk_item(2503, true, false)); // 黯炎火炬
        catalog.items.insert(3118, mk_item(3118, true, false)); // 残疫
        catalog.items.insert(3123, mk_item(3123, false, true)); // 死刑宣告

        let hex = HexDataSnapshot {
            augments: vec![
                HexAugmentRankRow {
                    augment_id: 1001,
                    name: "强力棱彩".to_string(),
                    level: "kPrismatic".to_string(),
                    level_zh: "棱彩".to_string(),
                    tooltip: String::new(),
                    icon_url: String::new(),
                    value_tier: "夯".to_string(),
                    win_rate: 0.59,
                    avg_value_delta: 0.09,
                    pick_rate: 0.08,
                    win_rank: 1,
                    pick_rank: 1,
                    best_hero_ids: vec![],
                    covered_hero_count: 5,
                },
                HexAugmentRankRow {
                    augment_id: 1002,
                    name: "普通强化".to_string(),
                    level: "kGold".to_string(),
                    level_zh: "黄金".to_string(),
                    tooltip: String::new(),
                    icon_url: String::new(),
                    value_tier: "人上人".to_string(),
                    win_rate: 0.52,
                    avg_value_delta: 0.02,
                    pick_rate: 0.05,
                    win_rank: 40,
                    pick_rank: 40,
                    best_hero_ids: vec![],
                    covered_hero_count: 3,
                },
            ],
            ..Default::default()
        };

        // 10 KIWI games with Collector + Hubris + Serpent's Fang + 2 mana items + 4 win streak
        let mut games = Vec::new();
        for i in 0..10 {
            let win = i < 4 || i % 2 == 0;
            let items = [6676, 6697, 6695, 2503, 3118, 0, 0];
            let mut g = mk_scored_match(i + 1, win, items, DataSourceKind::SgpFull);
            if i == 0 {
                g.me.participant.penta_kills = 1;
            }
            games.push(g);
        }

        let tags = compute_player_fun_tags("kiwi", &games, &[], &catalog, &hex);
        assert!(tags.len() >= 6, "personal profile must return all triggered tags, got {:?}", tags);
        assert_eq!(tags[0].id, "pentakill");
        assert!(tags.iter().any(|t| t.id == "hot_streak"));
        assert!(tags.iter().any(|t| t.id == "hex_blessed"));
        assert!(tags.iter().any(|t| t.id == "collector"));
        assert!(tags.iter().any(|t| t.id == "stacking_maniac" && t.label == "叠层狂魔"));
        assert!(!tags.iter().any(|t| t.id == "tear_stacker"));
        assert!(tags.iter().any(|t| t.id == "team_conscience"));
        assert!(tags.iter().any(|t| t.id == "mana_anxiety"));
    }

    #[test]
    fn stacking_maniac_merges_stacking_items_and_excludes_tear_series() {
        let catalog = DDragonCatalog::default();
        // 10 games: 1 Heartsteel (3084), 1 KIWI Hubris (126697), 1 RoA (6657) -> 3/10 = 30% >= 25%
        // Plus 4 games with Tear series (3070, 3040, 3042, 2530) -> 4/10 = 40% >= 25%
        let items_seq: [[u32; 7]; 10] = [
            [3084, 0, 0, 0, 0, 0, 0],
            [126697, 0, 0, 0, 0, 0, 0],
            [6657, 0, 0, 0, 0, 0, 0],
            [3070, 0, 0, 0, 0, 0, 0],
            [3040, 0, 0, 0, 0, 0, 0],
            [3042, 0, 0, 0, 0, 0, 0],
            [2530, 0, 0, 0, 0, 0, 0],
            [0, 0, 0, 0, 0, 0, 0],
            [0, 0, 0, 0, 0, 0, 0],
            [0, 0, 0, 0, 0, 0, 0],
        ];
        let games: Vec<ScoredMatchItem> = items_seq
            .iter()
            .enumerate()
            .map(|(i, &it)| mk_scored_match((i + 1) as i64, i % 2 == 0, it, DataSourceKind::SgpFull))
            .collect();
        let tags = compute_player_fun_tags("kiwi", &games, &[], &catalog, &HexDataSnapshot::default());
        assert!(tags.iter().any(|t| t.id == "stacking_maniac" && t.label == "叠层狂魔"));
        assert!(tags.iter().any(|t| t.id == "tear_stacker" && t.label == "我真要哭了"));

        // Tear-only games must trigger "我真要哭了" and must NOT trigger "叠层狂魔"
        let tear_only: Vec<ScoredMatchItem> = (0..10)
            .map(|i| {
                let it = if i < 4 { [3121, 0, 0, 0, 0, 0, 0] } else { [0; 7] };
                mk_scored_match((i + 1) as i64, i % 2 == 0, it, DataSourceKind::SgpFull)
            })
            .collect();
        let tear_tags = compute_player_fun_tags("ranked", &tear_only, &[], &catalog, &HexDataSnapshot::default());
        assert!(tear_tags.iter().any(|t| t.id == "tear_stacker" && t.label == "我真要哭了"));
        assert!(!tear_tags.iter().any(|t| t.id == "stacking_maniac"));
    }

    #[test]
    fn team_conscience_and_mana_anxiety_work_on_small_gw_and_double_mana() {
        let mut catalog = DDragonCatalog::default();
        catalog.items.insert(3003, mk_item(3003, true, false)); // 大天使
        catalog.items.insert(6655, mk_item(6655, true, false)); // 卢登
        catalog.items.insert(3916, mk_item(3916, false, true)); // 湮灭宝珠

        let games: Vec<ScoredMatchItem> = (0..10)
            .map(|i| {
                let items = if i < 4 {
                    [3003, 6655, 3916, 0, 0, 0, 0]
                } else {
                    [3003, 0, 0, 0, 0, 0, 0]
                };
                mk_scored_match(i + 1, i % 2 == 0, items, DataSourceKind::LcuDetailFallback)
            })
            .collect();

        let tags = compute_player_fun_tags("aram", &games, &[], &catalog, &HexDataSnapshot::default());
        assert!(tags.iter().any(|t| t.id == "team_conscience" && t.label == "团队良心"));
        assert!(tags.iter().any(|t| t.id == "mana_anxiety" && t.label == "蓝量焦虑症"));
        assert!(
            !tags.iter().any(|t| t.id == "lifesaver_healer"),
            "LCU fallback must never trigger lifesaver_healer"
        );
    }

    #[test]
    fn sample_floor_suppresses_rate_tags_below_8_but_keeps_4_streak() {
        let catalog = DDragonCatalog::default();
        let games: Vec<ScoredMatchItem> = (0..5)
            .map(|i| mk_scored_match(i + 1, false, [6676, 0, 0, 0, 0, 0, 0], DataSourceKind::SgpFull))
            .collect();
        let tags = compute_player_fun_tags("kiwi", &games, &[], &catalog, &HexDataSnapshot::default());
        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].id, "tilt_streak");
    }
}
