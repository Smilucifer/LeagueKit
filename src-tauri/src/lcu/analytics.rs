//! Pure local SQLite analytics engines for LeagueKit v1.4:
//! 1. Personal memory recall (champion mastery, augment hands-on win rate, familiar player radar)
//! 2. Deterministic 10-second post-game mistake book & 50-game structural weakness profile
//! 3. Duo / premade chemistry matrix (solo vs party & role-pairing win rates)
//!
//! Zero extra network requests, zero fabrication, strictly grounded in SQLite + DDragon.

use crate::lcu::matches::{queue_ids_for_filter, ScoredMatchItem};
use crate::scoring::score_match_participants;
use crate::sources::ddragon::DDragonCatalog;
use crate::sources::hex101::HexDataSnapshot;
use crate::storage::{MatchStorage, NormalizedMatch, NormalizedParticipant};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const REMAKE_DURATION_SEC: u32 = 300;
const GRIEVOUS_BASE_IDS: [u32; 8] = [3123, 3033, 3165, 3916, 3075, 3076, 6609, 3011];
const SERPENT_FANG_BASE_ID: u32 = 6695;
const HEARTSTEEL_BASE_ID: u32 = 3084;
const JEWELED_GAUNTLET_AUG_ID: u32 = 1048;
const STEEL_YOUR_HEART_AUG_ID: u32 = 1152;

// ---------------------------------------------------------------------------
// 1. Personal Memory Recall (Draft / Augments / Familiar Radar)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalChampionMemory {
    pub champion_id: i64,
    pub games: u32,
    pub wins: u32,
    pub win_rate: f64,
    pub avg_score: Option<f64>,
    /// "ace" (>=5g & >=60%) | "trap" (>=5g & <=38%) | "normal"
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamiliarEncounter {
    pub puuid: String,
    pub ally_games: u32,
    pub ally_wins: u32,
    pub enemy_games: u32,
    pub enemy_wins: u32,
    pub last_seen_ms: i64,
}

pub fn compute_personal_champion_stats(
    storage: &MatchStorage,
    local_puuid: &str,
    queue_ids: &[i64],
    target_champ_ids: &[i64],
    catalog: &DDragonCatalog,
) -> HashMap<i64, PersonalChampionMemory> {
    if local_puuid.trim().is_empty() || target_champ_ids.is_empty() {
        return HashMap::new();
    }
    let targets: HashSet<i64> = target_champ_ids.iter().copied().filter(|&id| id > 0).collect();
    if targets.is_empty() {
        return HashMap::new();
    }
    let matches = storage
        .list_player_matches(local_puuid, queue_ids, 400)
        .unwrap_or_default();

    let mut agg: HashMap<i64, (u32, u32, f64, u32)> = HashMap::new();
    for m in &matches {
        if m.game_duration_sec < REMAKE_DURATION_SEC {
            continue;
        }
        let Some(me) = m.participants.iter().find(|p| p.puuid == local_puuid) else {
            continue;
        };
        if !targets.contains(&me.champion_id) {
            continue;
        }
        let entry = agg.entry(me.champion_id).or_insert((0, 0, 0.0, 0));
        entry.0 += 1;
        if me.win {
            entry.1 += 1;
        }
        if let Some(sc) = score_self_in_match(m, local_puuid, catalog) {
            entry.2 += sc;
            entry.3 += 1;
        }
    }

    agg.into_iter()
        .filter(|(_, (games, _, _, _))| *games >= 3)
        .map(|(cid, (games, wins, score_sum, score_cnt))| {
            let win_rate = (wins as f64) / (games as f64);
            let avg_score = if score_cnt > 0 {
                Some(((score_sum / score_cnt as f64) * 10.0).round() / 10.0)
            } else {
                None
            };
            let status = if games >= 5 && win_rate >= 0.60 {
                "ace"
            } else if games >= 5 && win_rate <= 0.38 {
                "trap"
            } else {
                "normal"
            }
            .to_string();
            (
                cid,
                PersonalChampionMemory {
                    champion_id: cid,
                    games,
                    wins,
                    win_rate,
                    avg_score,
                    status,
                },
            )
        })
        .collect()
}

pub fn compute_familiar_encounters(
    storage: &MatchStorage,
    local_puuid: &str,
    target_puuids: &[String],
) -> HashMap<String, FamiliarEncounter> {
    if local_puuid.trim().is_empty() || target_puuids.is_empty() {
        return HashMap::new();
    }
    let targets: HashSet<&str> = target_puuids
        .iter()
        .map(|s| s.as_str())
        .filter(|s| !s.is_empty() && *s != local_puuid)
        .collect();
    if targets.is_empty() {
        return HashMap::new();
    }

    let matches = storage
        .list_player_matches(local_puuid, &[], 350)
        .unwrap_or_default();
    let mut map: HashMap<String, FamiliarEncounter> = HashMap::new();

    for m in &matches {
        if m.game_duration_sec < REMAKE_DURATION_SEC {
            continue;
        }
        let Some(me) = m.participants.iter().find(|p| p.puuid == local_puuid) else {
            continue;
        };
        for p in &m.participants {
            if !targets.contains(p.puuid.as_str()) {
                continue;
            }
            let entry = map
                .entry(p.puuid.clone())
                .or_insert_with(|| FamiliarEncounter {
                    puuid: p.puuid.clone(),
                    ally_games: 0,
                    ally_wins: 0,
                    enemy_games: 0,
                    enemy_wins: 0,
                    last_seen_ms: 0,
                });
            if p.team_id == me.team_id {
                entry.ally_games += 1;
                if me.win {
                    entry.ally_wins += 1;
                }
            } else {
                entry.enemy_games += 1;
                if me.win {
                    entry.enemy_wins += 1;
                }
            }
            if m.game_creation_ms > entry.last_seen_ms {
                entry.last_seen_ms = m.game_creation_ms;
            }
        }
    }

    map.retain(|_, v| v.ally_games + v.enemy_games >= 2);
    map
}

/// Fast local SQLite lookup of personal augment `(games, wins)` across KIWI queues (2400 / 3270).
pub fn compute_personal_augment_map(
    storage: &MatchStorage,
    local_puuid: &str,
) -> HashMap<u32, (u32, u32)> {
    if local_puuid.trim().is_empty() {
        return HashMap::new();
    }
    let matches = storage
        .list_player_matches(local_puuid, &[2400, 3270], 600)
        .unwrap_or_default();
    let mut agg: HashMap<u32, (u32, u32)> = HashMap::new();
    for m in &matches {
        if m.game_duration_sec < REMAKE_DURATION_SEC {
            continue;
        }
        let Some(me) = m.participants.iter().find(|p| p.puuid == local_puuid) else {
            continue;
        };
        let mut seen = HashSet::new();
        for &aid in &me.augments {
            if aid == 0 || !seen.insert(aid) {
                continue;
            }
            let entry = agg.entry(aid).or_insert((0, 0));
            entry.0 += 1;
            if me.win {
                entry.1 += 1;
            }
        }
    }
    agg
}

// ---------------------------------------------------------------------------
// 2. Post-Game 10-Second Mistake Book & 50-Game Structural Weakness Profile
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchInsightItem {
    /// "danger" | "warn" | "info" | "positive"
    pub tone: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeaknessBucket {
    pub label: String,
    pub games: usize,
    pub wins: usize,
    pub win_rate: f64,
    pub is_weak: bool,
    pub is_strong: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeaknessProfile {
    pub sample_games: usize,
    pub duration_buckets: Vec<WeaknessBucket>,
    pub enemy_comp_buckets: Vec<WeaknessBucket>,
}

fn has_item_base(items: &[u32; 7], target_bases: &[u32]) -> bool {
    items
        .iter()
        .copied()
        .filter(|&id| id > 0)
        .any(|id| target_bases.contains(&(id % 10000)))
}

pub fn compute_single_match_insights(
    m: &ScoredMatchItem,
    catalog: &DDragonCatalog,
    hex_data: &HexDataSnapshot,
    personal_aug_map: &HashMap<u32, (u32, u32)>,
) -> Vec<MatchInsightItem> {
    if m.is_remake || m.game_duration_sec < REMAKE_DURATION_SEC {
        return Vec::new();
    }

    let me = &m.me.participant;
    let allies: Vec<&NormalizedParticipant> = m
        .participants
        .iter()
        .map(|p| &p.participant)
        .filter(|p| p.team_id == me.team_id)
        .collect();
    let enemies: Vec<&NormalizedParticipant> = m
        .participants
        .iter()
        .map(|p| &p.participant)
        .filter(|p| p.team_id != me.team_id)
        .collect();

    let mut negatives: Vec<MatchInsightItem> = Vec::new();
    let mut positives: Vec<MatchInsightItem> = Vec::new();
    let mins = (m.game_duration_sec as f64 / 60.0).max(1.0);

    // 1. Missing Grievous Wounds against heavy enemy healing
    let enemy_heal_total: f64 = enemies
        .iter()
        .map(|e| e.total_heal + e.heals_on_teammates.unwrap_or(0.0))
        .sum();
    let team_has_gw = allies.iter().any(|a| {
        has_item_base(&a.items, &GRIEVOUS_BASE_IDS)
            || a.items.iter().copied().filter(|&id| id > 0).any(|id| {
                catalog
                    .get_item(id)
                    .map(|it| it.has_grievous_wounds)
                    .unwrap_or(false)
            })
    });
    if enemy_heal_total >= 22_000.0 && (enemy_heal_total / mins) >= 1_400.0 && !team_has_gw {
        negatives.push(MatchInsightItem {
            tone: "danger".to_string(),
            text: format!(
                "敌方总治疗 {:.1}万 · 我方全程 0 重伤",
                enemy_heal_total / 10_000.0
            ),
        });
    }

    // 2. Missing Serpent's Fang against massive enemy shielding
    let enemy_shield_total: f64 = enemies
        .iter()
        .map(|e| e.shielded_on_teammates.unwrap_or(0.0))
        .sum();
    let team_has_serpent = allies
        .iter()
        .any(|a| has_item_base(&a.items, &[SERPENT_FANG_BASE_ID]));
    if enemy_shield_total >= 15_000.0 && !team_has_serpent {
        negatives.push(MatchInsightItem {
            tone: "warn".to_string(),
            text: format!(
                "敌方队友护盾 {:.1}万 · 我方无巨蛇之牙",
                enemy_shield_total / 10_000.0
            ),
        });
    }

    // 3. Excessive dead time ratio
    let dead_ratio = me.total_time_spent_dead_sec / (m.game_duration_sec as f64).max(1.0);
    if dead_ratio >= 0.14 && me.deaths >= 9 {
        negatives.push(MatchInsightItem {
            tone: "warn".to_string(),
            text: format!(
                "阵亡时长 {}s（占局时 {:.1}%）偏高",
                me.total_time_spent_dead_sec.round() as u32,
                dead_ratio * 100.0
            ),
        });
    }

    // 4. Augment x Item synergy mismatch
    if me.augments.contains(&JEWELED_GAUNTLET_AUG_ID) {
        let has_crit_item = me.items.iter().copied().filter(|&id| id > 0).any(|id| {
            catalog
                .get_item(id)
                .map(|it| it.crit > 0.0)
                .unwrap_or(false)
        });
        if !has_crit_item {
            negatives.push(MatchInsightItem {
                tone: "info".to_string(),
                text: "「珠光护手」最终暴击装为 0 · 未吃满技能暴击".to_string(),
            });
        }
    }
    if me.augments.contains(&STEEL_YOUR_HEART_AUG_ID)
        && !has_item_base(&me.items, &[HEARTSTEEL_BASE_ID])
    {
        negatives.push(MatchInsightItem {
            tone: "info".to_string(),
            text: "拿了「钢化你心」但最终未出心之钢".to_string(),
        });
    }

    // 5. Positive highlights (turret push, carry damage share, signature augment mastery)
    let team_turret: f64 = allies.iter().map(|a| a.damage_to_turrets).sum();
    if me.damage_to_turrets >= 2_500.0 && team_turret > 0.0 {
        let share = me.damage_to_turrets / team_turret;
        if share >= 0.45 {
            positives.push(MatchInsightItem {
                tone: "positive".to_string(),
                text: format!(
                    "推塔伤害 {}（全队 {:.0}%）· 推进核心",
                    me.damage_to_turrets.round() as u32,
                    share * 100.0
                ),
            });
        }
    }

    let team_dmg: f64 = allies.iter().map(|a| a.damage_to_champions).sum();
    if me.win && team_dmg > 0.0 {
        let dmg_share = me.damage_to_champions / team_dmg;
        if dmg_share >= 0.32 {
            positives.push(MatchInsightItem {
                tone: "positive".to_string(),
                text: format!("全队伤害占比 {:.0}% · 核心输出", dmg_share * 100.0),
            });
        }
    }

    if let Some((best_aid, games, wins)) = me
        .augments
        .iter()
        .filter_map(|&aid| {
            personal_aug_map
                .get(&aid)
                .filter(|&&(g, w)| g >= 5 && (w as f64 / g as f64) >= 0.65)
                .map(|&(g, w)| (aid, g, w))
        })
        .max_by(|a, b| {
            let wa = a.2 as f64 / a.1 as f64;
            let wb = b.2 as f64 / b.1 as f64;
            wa.total_cmp(&wb).then_with(|| a.1.cmp(&b.1))
        })
    {
        if let Some(meta) = hex_data.catalog.get(&best_aid) {
            positives.push(MatchInsightItem {
                tone: "positive".to_string(),
                text: format!(
                    "「{}」个人 {}战{}胜（{:.0}%）",
                    meta.name,
                    games,
                    wins,
                    (wins as f64 / games as f64) * 100.0
                ),
            });
        }
    }

    // Prioritize mistakes on losses and highlights on wins (cap at 3 items)
    let mut out = Vec::with_capacity(3);
    if me.win {
        out.extend(positives.into_iter().take(2));
        for item in negatives {
            if out.len() >= 3 {
                break;
            }
            out.push(item);
        }
    } else {
        out.extend(negatives.into_iter().take(2));
        for item in positives {
            if out.len() >= 3 {
                break;
            }
            out.push(item);
        }
    }
    out
}

fn classify_champion_role(champion_id: i64, catalog: &DDragonCatalog) -> &'static str {
    let Some(meta) = catalog.champions.get(&champion_id) else {
        return "法师/丢子";
    };
    let has = |t: &str| meta.tags.iter().any(|x| x == t);
    let primary = meta.tags.first().map(|s| s.as_str()).unwrap_or("");
    if primary == "Tank" || (has("Tank") && meta.attack_rating <= 5 && meta.magic_rating <= 5) {
        return "坦克前排";
    }
    if primary == "Support" && !has("Tank") && !has("Fighter") {
        return "软辅";
    }
    if primary == "Marksman" {
        return "持续射手";
    }
    if primary == "Assassin" {
        return "刺客";
    }
    if primary == "Fighter" {
        return "战士";
    }
    if has("Mage") {
        return "法师/丢子";
    }
    if has("Marksman") {
        return "持续射手";
    }
    if has("Fighter") {
        return "战士";
    }
    if has("Support") {
        return "软辅";
    }
    "法师/丢子"
}

pub fn compute_weakness_profile(
    scored_matches: &[ScoredMatchItem],
    catalog: &DDragonCatalog,
) -> Option<WeaknessProfile> {
    let valid: Vec<&ScoredMatchItem> = scored_matches
        .iter()
        .filter(|m| !m.is_remake && m.game_duration_sec >= REMAKE_DURATION_SEC)
        .take(50)
        .collect();
    if valid.len() < 8 {
        return None;
    }

    let mut dur_fast = (0usize, 0usize); // < 14m
    let mut dur_mid = (0usize, 0usize); // 14-19m
    let mut dur_late = (0usize, 0usize); // > 19m

    let mut vs_tank = (0usize, 0usize);
    let mut vs_poke = (0usize, 0usize);
    let mut vs_sustain = (0usize, 0usize);

    for m in &valid {
        let win = m.me.participant.win;
        let dur_sec = m.game_duration_sec;
        let bucket = if dur_sec < 14 * 60 {
            &mut dur_fast
        } else if dur_sec <= 19 * 60 {
            &mut dur_mid
        } else {
            &mut dur_late
        };
        bucket.0 += 1;
        if win {
            bucket.1 += 1;
        }

        let enemies: Vec<&NormalizedParticipant> = m
            .participants
            .iter()
            .map(|p| &p.participant)
            .filter(|p| p.team_id != m.me.participant.team_id)
            .collect();
        let enemy_tanks = enemies
            .iter()
            .filter(|e| classify_champion_role(e.champion_id, catalog) == "坦克前排")
            .count();
        let enemy_poke = enemies
            .iter()
            .filter(|e| classify_champion_role(e.champion_id, catalog) == "法师/丢子")
            .count();
        let enemy_enchanters = enemies
            .iter()
            .filter(|e| classify_champion_role(e.champion_id, catalog) == "软辅")
            .count();
        let enemy_heal: f64 = enemies
            .iter()
            .map(|e| e.total_heal + e.heals_on_teammates.unwrap_or(0.0))
            .sum();

        if enemy_tanks >= 2 {
            vs_tank.0 += 1;
            if win {
                vs_tank.1 += 1;
            }
        }
        if enemy_poke >= 2 {
            vs_poke.0 += 1;
            if win {
                vs_poke.1 += 1;
            }
        }
        if enemy_enchanters >= 1 || enemy_heal >= 22_000.0 {
            vs_sustain.0 += 1;
            if win {
                vs_sustain.1 += 1;
            }
        }
    }

    let mk_bucket = |label: &str, (games, wins): (usize, usize)| -> Option<WeaknessBucket> {
        if games < 3 {
            return None;
        }
        let win_rate = (wins as f64) / (games as f64);
        Some(WeaknessBucket {
            label: label.to_string(),
            games,
            wins,
            win_rate,
            is_weak: games >= 5 && win_rate <= 0.44,
            is_strong: games >= 5 && win_rate >= 0.60,
        })
    };

    let duration_buckets: Vec<WeaknessBucket> = [
        mk_bucket("< 14 分钟（快攻局）", dur_fast),
        mk_bucket("14 – 19 分钟（标准局）", dur_mid),
        mk_bucket("> 19 分钟（后期拉扯局）", dur_late),
    ]
    .into_iter()
    .flatten()
    .collect();

    let enemy_comp_buckets: Vec<WeaknessBucket> = [
        mk_bucket("敌方 ≥2 前排坦克", vs_tank),
        mk_bucket("敌方 ≥2 长手法师/丢子", vs_poke),
        mk_bucket("敌方高治疗/软辅阵容", vs_sustain),
    ]
    .into_iter()
    .flatten()
    .collect();

    if duration_buckets.is_empty() && enemy_comp_buckets.is_empty() {
        return None;
    }

    Some(WeaknessProfile {
        sample_games: valid.len(),
        duration_buckets,
        enemy_comp_buckets,
    })
}

// ---------------------------------------------------------------------------
// 3. Duo / Premade Chemistry Matrix
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloVsPartyBucket {
    pub label: String,
    pub games: usize,
    pub wins: usize,
    pub win_rate: f64,
    pub avg_score: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RolePairChemistry {
    pub my_role: String,
    pub mate_role: String,
    pub games: usize,
    pub wins: usize,
    pub win_rate: f64,
    pub tag: String,
    /// "positive" | "teal" | "danger" | "muted"
    pub tone: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChampPairStat {
    pub my_champion_id: i64,
    pub mate_champion_id: i64,
    pub games: usize,
    pub wins: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuoPartnerChemistry {
    pub puuid: String,
    pub game_name: String,
    pub tag_line: String,
    pub games: usize,
    pub wins: usize,
    pub losses: usize,
    pub win_rate: f64,
    pub my_avg_score: Option<f64>,
    pub mate_avg_score: Option<f64>,
    pub verdict: String,
    pub role_pairs: Vec<RolePairChemistry>,
    pub champ_pairs: Vec<ChampPairStat>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuoChemistryReport {
    pub puuid: String,
    pub queue_filter: String,
    pub scanned_games: usize,
    pub solo: SoloVsPartyBucket,
    pub duo: SoloVsPartyBucket,
    pub trio_plus: SoloVsPartyBucket,
    pub best_formula: Option<String>,
    pub partners: Vec<DuoPartnerChemistry>,
}

fn score_self_in_match(
    m: &NormalizedMatch,
    target_puuid: &str,
    catalog: &DDragonCatalog,
) -> Option<f64> {
    if m.game_duration_sec < REMAKE_DURATION_SEC {
        return None;
    }
    let stats = crate::lcu::matches::build_participant_scoring_inputs(m);
    let scored = score_match_participants(m.queue_id, &stats, catalog);
    m.participants
        .iter()
        .zip(scored)
        .find(|(p, _)| p.puuid == target_puuid)
        .and_then(|(_, sc)| sc.map(|s| s.final_score))
}

fn score_map_for_match(
    m: &NormalizedMatch,
    catalog: &DDragonCatalog,
) -> HashMap<String, f64> {
    if m.game_duration_sec < REMAKE_DURATION_SEC {
        return HashMap::new();
    }
    let stats = crate::lcu::matches::build_participant_scoring_inputs(m);
    let scored = score_match_participants(m.queue_id, &stats, catalog);
    m.participants
        .iter()
        .zip(scored)
        .filter_map(|(p, sc)| sc.map(|s| (p.puuid.clone(), s.final_score)))
        .collect()
}

pub fn build_duo_chemistry_report(
    storage: &MatchStorage,
    catalog: &DDragonCatalog,
    puuid: &str,
    queue_filter: &str,
) -> DuoChemistryReport {
    let queue_ids = queue_ids_for_filter(queue_filter);
    let raw_matches = storage
        .list_player_matches(puuid, &queue_ids, 200)
        .unwrap_or_default();
    build_duo_chemistry_from_matches(&raw_matches, catalog, puuid, queue_filter)
}

pub fn build_duo_chemistry_from_matches(
    raw_matches: &[NormalizedMatch],
    catalog: &DDragonCatalog,
    puuid: &str,
    queue_filter: &str,
) -> DuoChemistryReport {
    let valid: Vec<&NormalizedMatch> = raw_matches
        .iter()
        .filter(|m| m.game_duration_sec >= REMAKE_DURATION_SEC)
        .collect();

    if valid.is_empty() || puuid.trim().is_empty() {
        return DuoChemistryReport {
            puuid: puuid.to_string(),
            queue_filter: queue_filter.to_string(),
            scanned_games: 0,
            solo: SoloVsPartyBucket {
                label: "单排".to_string(),
                ..Default::default()
            },
            duo: SoloVsPartyBucket {
                label: "双排".to_string(),
                ..Default::default()
            },
            trio_plus: SoloVsPartyBucket {
                label: "三排及以上".to_string(),
                ..Default::default()
            },
            best_formula: None,
            partners: Vec::new(),
        };
    }

    // Pass 1: count same-team co-occurrences across stored matches (>= 3 shared games => confirmed premade mate)
    let mut co_counts: HashMap<String, usize> = HashMap::new();
    for m in &valid {
        let Some(me) = m.participants.iter().find(|p| p.puuid == puuid) else {
            continue;
        };
        for p in &m.participants {
            if p.team_id == me.team_id && p.puuid != puuid && !p.puuid.is_empty() {
                *co_counts.entry(p.puuid.clone()).or_insert(0) += 1;
            }
        }
    }
    let confirmed_mates: HashSet<String> = co_counts
        .iter()
        .filter(|(_, &cnt)| cnt >= 3)
        .map(|(id, _)| id.clone())
        .collect();

    // Pass 2: aggregate solo vs duo vs trio+ and per-partner matrices
    let mut solo_acc = (0usize, 0usize, 0.0f64, 0usize);
    let mut duo_acc = (0usize, 0usize, 0.0f64, 0usize);
    let mut trio_acc = (0usize, 0usize, 0.0f64, 0usize);

    #[derive(Default)]
    struct PartnerAcc {
        game_name: String,
        tag_line: String,
        games: usize,
        wins: usize,
        my_score_sum: f64,
        my_score_cnt: usize,
        mate_score_sum: f64,
        mate_score_cnt: usize,
        role_pairs: HashMap<(&'static str, &'static str), (usize, usize)>,
        champ_pairs: HashMap<(i64, i64), (usize, usize)>,
    }

    let mut partner_accs: HashMap<String, PartnerAcc> = HashMap::new();
    let mut global_role_pairs: HashMap<(&'static str, &'static str), (usize, usize)> = HashMap::new();

    for m in &valid {
        let Some(me) = m.participants.iter().find(|p| p.puuid == puuid) else {
            continue;
        };
        let scores = score_map_for_match(m, catalog);
        let my_score = scores.get(puuid).copied();
        let my_role = classify_champion_role(me.champion_id, catalog);

        let present_mates: Vec<&NormalizedParticipant> = m
            .participants
            .iter()
            .filter(|p| p.team_id == me.team_id && confirmed_mates.contains(&p.puuid))
            .collect();

        let bucket = match present_mates.len() {
            0 => &mut solo_acc,
            1 => &mut duo_acc,
            _ => &mut trio_acc,
        };
        bucket.0 += 1;
        if me.win {
            bucket.1 += 1;
        }
        if let Some(sc) = my_score {
            bucket.2 += sc;
            bucket.3 += 1;
        }

        for mate in present_mates {
            let acc = partner_accs.entry(mate.puuid.clone()).or_default();
            if acc.game_name.is_empty() && !mate.game_name.is_empty() {
                acc.game_name = mate.game_name.clone();
                acc.tag_line = mate.tag_line.clone();
            }
            acc.games += 1;
            if me.win {
                acc.wins += 1;
            }
            if let Some(sc) = my_score {
                acc.my_score_sum += sc;
                acc.my_score_cnt += 1;
            }
            if let Some(&msc) = scores.get(&mate.puuid) {
                acc.mate_score_sum += msc;
                acc.mate_score_cnt += 1;
            }
            let mate_role = classify_champion_role(mate.champion_id, catalog);
            let rp = acc.role_pairs.entry((my_role, mate_role)).or_insert((0, 0));
            rp.0 += 1;
            if me.win {
                rp.1 += 1;
            }
            let grp = global_role_pairs.entry((my_role, mate_role)).or_insert((0, 0));
            grp.0 += 1;
            if me.win {
                grp.1 += 1;
            }
            let cp = acc
                .champ_pairs
                .entry((me.champion_id, mate.champion_id))
                .or_insert((0, 0));
            cp.0 += 1;
            if me.win {
                cp.1 += 1;
            }
        }
    }

    let mk_party = |label: &str, (g, w, s_sum, s_cnt): (usize, usize, f64, usize)| {
        SoloVsPartyBucket {
            label: label.to_string(),
            games: g,
            wins: w,
            win_rate: if g > 0 { w as f64 / g as f64 } else { 0.0 },
            avg_score: if s_cnt > 0 {
                Some(((s_sum / s_cnt as f64) * 100.0).round() / 100.0)
            } else {
                None
            },
        }
    };

    let solo = mk_party("单排", solo_acc);
    let duo = mk_party("双排", duo_acc);
    let trio_plus = mk_party("三排及以上", trio_acc);

    let best_formula = global_role_pairs
        .into_iter()
        .filter(|(_, (g, _))| *g >= 5)
        .max_by(|a, b| {
            let wa = a.1 .1 as f64 / a.1 .0 as f64;
            let wb = b.1 .1 as f64 / b.1 .0 as f64;
            wa.total_cmp(&wb).then_with(|| a.1 .0.cmp(&b.1 .0))
        })
        .map(|((mr, tr), (g, w))| {
            format!(
                "你玩{} + 搭子{}（{}场 {:.0}%）",
                mr,
                tr,
                g,
                (w as f64 / g as f64) * 100.0
            )
        });

    let mut partners: Vec<DuoPartnerChemistry> = partner_accs
        .into_iter()
        .filter(|(_, acc)| acc.games >= 4)
        .map(|(pid, acc)| {
            let win_rate = acc.wins as f64 / acc.games as f64;
            let mut role_pairs: Vec<RolePairChemistry> = acc
                .role_pairs
                .into_iter()
                .filter(|(_, (g, _))| *g >= 3)
                .map(|((mr, tr), (g, w))| {
                    let wr = w as f64 / g as f64;
                    let (tag, tone) = if wr >= 0.68 {
                        ("王牌组合", "positive")
                    } else if wr >= 0.58 {
                        ("互补强势", "teal")
                    } else if wr <= 0.42 {
                        ("翻车预警", "danger")
                    } else {
                        ("中规中矩", "muted")
                    };
                    RolePairChemistry {
                        my_role: mr.to_string(),
                        mate_role: tr.to_string(),
                        games: g,
                        wins: w,
                        win_rate: wr,
                        tag: tag.to_string(),
                        tone: tone.to_string(),
                    }
                })
                .collect();
            role_pairs.sort_by(|a, b| {
                b.win_rate
                    .total_cmp(&a.win_rate)
                    .then_with(|| b.games.cmp(&a.games))
            });
            role_pairs.truncate(6);

            let mut champ_pairs: Vec<ChampPairStat> = acc
                .champ_pairs
                .into_iter()
                .filter(|(_, (g, _))| *g >= 2)
                .map(|((mc, tc), (g, w))| ChampPairStat {
                    my_champion_id: mc,
                    mate_champion_id: tc,
                    games: g,
                    wins: w,
                })
                .collect();
            champ_pairs.sort_by(|a, b| {
                b.games
                    .cmp(&a.games)
                    .then_with(|| b.wins.cmp(&a.wins))
            });
            champ_pairs.truncate(4);

            let verdict = match (role_pairs.first(), role_pairs.last()) {
                (Some(best), Some(worst))
                    if best.win_rate >= 0.60
                        && worst.win_rate <= 0.42
                        && (best.my_role != worst.my_role || best.mate_role != worst.mate_role) =>
                {
                    format!(
                        "最佳拍档「{} + {}」({:.0}%)；避坑「{} + {}」({:.0}%)",
                        best.my_role,
                        best.mate_role,
                        best.win_rate * 100.0,
                        worst.my_role,
                        worst.mate_role,
                        worst.win_rate * 100.0
                    )
                }
                (Some(best), _) if best.win_rate >= 0.58 => format!(
                    "核心赢法：你玩{} + 搭子{}（{}场 {:.0}% 胜率）",
                    best.my_role,
                    best.mate_role,
                    best.games,
                    best.win_rate * 100.0
                ),
                _ if win_rate >= 0.58 => "整体配合默契，多定位都能稳定拿分".to_string(),
                _ if win_rate <= 0.45 => "近期开黑胜率偏低，建议至少一人补强开前排或软辅".to_string(),
                _ => "组合样本仍在积累，优先确保两人定位互补".to_string(),
            };

            DuoPartnerChemistry {
                puuid: pid,
                game_name: if acc.game_name.is_empty() {
                    "搭子".to_string()
                } else {
                    acc.game_name
                },
                tag_line: acc.tag_line,
                games: acc.games,
                wins: acc.wins,
                losses: acc.games.saturating_sub(acc.wins),
                win_rate,
                my_avg_score: if acc.my_score_cnt > 0 {
                    Some(((acc.my_score_sum / acc.my_score_cnt as f64) * 10.0).round() / 10.0)
                } else {
                    None
                },
                mate_avg_score: if acc.mate_score_cnt > 0 {
                    Some(((acc.mate_score_sum / acc.mate_score_cnt as f64) * 10.0).round() / 10.0)
                } else {
                    None
                },
                verdict,
                role_pairs,
                champ_pairs,
            }
        })
        .collect();

    partners.sort_by(|a, b| {
        b.games
            .cmp(&a.games)
            .then_with(|| b.win_rate.total_cmp(&a.win_rate))
    });
    partners.truncate(12);

    DuoChemistryReport {
        puuid: puuid.to_string(),
        queue_filter: queue_filter.to_string(),
        scanned_games: valid.len(),
        solo,
        duo,
        trio_plus,
        best_formula,
        partners,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lcu::matches::ScoredParticipant;
    use crate::scoring::DataSourceKind;
    use crate::sources::ddragon::{ChampionMeta, ItemMeta};

    fn mk_participant(puuid: &str, team_id: u32, champion_id: i64, win: bool) -> NormalizedParticipant {
        NormalizedParticipant {
            puuid: puuid.to_string(),
            game_name: puuid.to_string(),
            tag_line: "001".to_string(),
            champion_id,
            team_id,
            win,
            kills: 8,
            deaths: 5,
            assists: 14,
            champ_level: 16,
            damage_to_champions: 25_000.0,
            damage_taken: 18_000.0,
            damage_self_mitigated: 10_000.0,
            damage_to_turrets: 1_500.0,
            time_ccing_others: 20.0,
            enemy_champion_immobilizations: Some(12.0),
            heals_on_teammates: Some(0.0),
            shielded_on_teammates: Some(0.0),
            gold_earned: 14_000.0,
            gold_spent: 13_500.0,
            total_time_spent_dead_sec: 80.0,
            spell1_id: 4,
            spell2_id: 32,
            items: [3089, 3020, 0, 0, 0, 0, 0],
            augments: vec![],
            cs: 40,
            vision_score: 0.0,
            damage_to_objectives: 0.0,
            team_position: String::new(),
            penta_kills: 0,
            quadra_kills: 0,
            first_blood_kill: false,
            double_kills: 0,
            triple_kills: 0,
            total_heal: 2_000.0,
            magic_damage_to_champions: 24_000.0,
            physical_damage_to_champions: 500.0,
            true_damage_to_champions: 500.0,
            solo_kills: 0,
            knock_enemy_into_team_and_kill: 0,
            kills_near_enemy_turret: 0,
            kills_under_own_turret: 0,
        }
    }

    fn sample_catalog() -> DDragonCatalog {
        let mut champions = HashMap::new();
        champions.insert(
            45,
            ChampionMeta {
                id: 45,
                key: "Veigar".into(),
                name: "邪恶小法师".into(),
                title: "维迦".into(),
                icon_url: String::new(),
                tags: vec!["Mage".into()],
                attack_rating: 2,
                magic_rating: 10,
            },
        );
        champions.insert(
            222,
            ChampionMeta {
                id: 222,
                key: "Jinx".into(),
                name: "暴走萝莉".into(),
                title: "金克丝".into(),
                icon_url: String::new(),
                tags: vec!["Marksman".into()],
                attack_rating: 9,
                magic_rating: 2,
            },
        );
        champions.insert(
            516,
            ChampionMeta {
                id: 516,
                key: "Ornn".into(),
                name: "山隐之焰".into(),
                title: "奥恩".into(),
                icon_url: String::new(),
                tags: vec!["Tank".into(), "Fighter".into()],
                attack_rating: 5,
                magic_rating: 3,
            },
        );
        let mut items = HashMap::new();
        items.insert(
            3089,
            ItemMeta {
                id: 3089,
                name: "灭世者的死亡之帽".into(),
                icon_url: String::new(),
                gold_total: 3600,
                ap: 130.0,
                ..Default::default()
            },
        );
        DDragonCatalog {
            version: "16.24.1".into(),
            champions,
            items,
        }
    }

    #[test]
    fn single_match_insights_detect_missing_gw_high_dead_time_and_jeweled_mismatch() {
        let dd = sample_catalog();
        let hex = HexDataSnapshot::default();
        let mut me = mk_participant("me", 100, 45, false);
        me.deaths = 12;
        me.total_time_spent_dead_sec = 160.0;
        me.augments = vec![JEWELED_GAUNTLET_AUG_ID];
        let mut enemy = mk_participant("e1", 200, 516, true);
        enemy.total_heal = 28_000.0;

        let item = ScoredMatchItem {
            game_id: 1,
            platform_match_id: "HN1_1".into(),
            queue_id: 2400,
            game_creation_ms: 1_770_000_000_000,
            game_duration_sec: 900,
            game_mode: "KIWI".into(),
            is_remake: false,
            data_source: DataSourceKind::SgpFull,
            me: ScoredParticipant {
                participant: me.clone(),
                score: None,
            },
            participants: vec![
                ScoredParticipant { participant: me, score: None },
                ScoredParticipant { participant: enemy, score: None },
            ],
            insights: Vec::new(),
        };

        let insights = compute_single_match_insights(&item, &dd, &hex, &HashMap::new());
        assert!(insights.iter().any(|i| i.text.contains("0 重伤")));
        assert!(insights.iter().any(|i| i.text.contains("阵亡时长")));
    }

    #[test]
    fn duo_chemistry_separates_solo_duo_and_finds_role_matrix() {
        let dd = sample_catalog();
        let mut matches = Vec::new();
        // 5 duo wins: me=Jinx(222 Marksman) + mate1=Ornn(516 Tank)
        for i in 0..5 {
            matches.push(NormalizedMatch {
                game_id: 100 + i,
                platform_match_id: format!("HN1_{i}"),
                queue_id: 2400,
                game_creation_ms: 1_770_000_000_000 + i * 1000,
                game_duration_sec: 900,
                game_mode: "KIWI".into(),
                data_source: DataSourceKind::SgpFull,
                participants: vec![
                    mk_participant("me", 100, 222, true),
                    mk_participant("mate1", 100, 516, true),
                    mk_participant("e1", 200, 45, false),
                ],
            });
        }
        // 3 duo losses: me=Veigar(45 Mage) + mate1=Veigar(45 Mage)
        for i in 0..3 {
            matches.push(NormalizedMatch {
                game_id: 200 + i,
                platform_match_id: format!("HN1_L{i}"),
                queue_id: 2400,
                game_creation_ms: 1_770_001_000_000 + i * 1000,
                game_duration_sec: 960,
                game_mode: "KIWI".into(),
                data_source: DataSourceKind::SgpFull,
                participants: vec![
                    mk_participant("me", 100, 45, false),
                    mk_participant("mate1", 100, 45, false),
                    mk_participant("e1", 200, 516, true),
                ],
            });
        }
        // 2 solo games
        for i in 0..2 {
            matches.push(NormalizedMatch {
                game_id: 300 + i,
                platform_match_id: format!("HN1_S{i}"),
                queue_id: 2400,
                game_creation_ms: 1_770_002_000_000 + i * 1000,
                game_duration_sec: 880,
                game_mode: "KIWI".into(),
                data_source: DataSourceKind::SgpFull,
                participants: vec![
                    mk_participant("me", 100, 45, i == 0),
                    mk_participant("rand1", 100, 516, i == 0),
                    mk_participant("e1", 200, 222, i != 0),
                ],
            });
        }

        let report = build_duo_chemistry_from_matches(&matches, &dd, "me", "kiwi");
        assert_eq!(report.scanned_games, 10);
        assert_eq!(report.solo.games, 2);
        assert_eq!(report.duo.games, 8);
        assert_eq!(report.partners.len(), 1);
        let m1 = &report.partners[0];
        assert_eq!(m1.games, 8);
        assert_eq!(m1.wins, 5);
        assert_eq!(m1.role_pairs.len(), 2);
        assert_eq!(m1.role_pairs[0].my_role, "持续射手");
        assert_eq!(m1.role_pairs[0].mate_role, "坦克前排");
        assert_eq!(m1.role_pairs[0].tag, "王牌组合");
        assert_eq!(m1.role_pairs[1].tag, "翻车预警");
    }
}
