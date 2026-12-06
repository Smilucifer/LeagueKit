//! Independent Summoner's Rift Ranked (Queue 420 / 440 & Classic SR) Scoring Engine v3.
//!
//! Completely decoupled from ARAM/KIWI scoring:
//! - Uses SR-native 5-lane position resolution + lane-specific archetype soft blending
//!   (explicitly separating Enchanter / Vanguard / Carry-Poke supports, plus fasting Senna).
//! - Computes team-residualized head-to-head lane matchup differentials (gold/CS/level/damage/epic/vision).
//! - Separates pure epic objective damage (`damage_to_objectives - damage_to_turrets`) from turret damage.
//! - Uses 8 non-support trimmed means so supports never distort carry denominators.
//! - Protects effective split-pushing toplaners and caps passive KDA-preserving farmers.
//! - Outputs pure performance score calibrated to 0.0–10.0 (center 7.00) plus light ±0.15 display win tilt.

use crate::scoring::{
    compute_match_grade, trimmed_mean, DataSourceKind, ParticipantMatchStats, SingleMatchScore,
    ENCHANTER_ITEM_BASES, MAGE_OFFENSE_DEF_BASES,
};
use crate::sources::ddragon::DDragonCatalog;

const SPELL_SMITE: u32 = 11;
/// Additional AP bruiser / sustain items treated as offensive in SR.
const SR_AP_SUSTAIN_BASES: &[u32] = &[6657, 3027, 4633];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SrLane {
    Top,
    Jungle,
    Middle,
    Bottom,
    Support,
}

impl SrLane {
    fn from_raw(pos: &str) -> Option<Self> {
        match pos.trim().to_ascii_uppercase().as_str() {
            "TOP" => Some(Self::Top),
            "JUNGLE" => Some(Self::Jungle),
            "MIDDLE" | "MID" => Some(Self::Middle),
            "BOTTOM" | "BOT" | "ADC" | "CARRY" => Some(Self::Bottom),
            "UTILITY" | "SUPPORT" => Some(Self::Support),
            _ => None,
        }
    }

    fn kp_center(self) -> f64 {
        match self {
            Self::Top => 0.35,
            Self::Jungle => 0.50,
            Self::Middle => 0.44,
            Self::Bottom => 0.48,
            Self::Support => 0.54,
        }
    }

    fn vpm_anchor(self) -> f64 {
        match self {
            Self::Top => 0.67,
            Self::Jungle => 0.80,
            Self::Middle => 0.65,
            Self::Bottom => 0.60,
            Self::Support => 2.30,
        }
    }

    fn dispersion_alpha(self) -> f64 {
        match self {
            Self::Top => 1.00,
            Self::Jungle => 0.96,
            Self::Middle => 1.12,
            Self::Bottom => 0.90,
            Self::Support => 1.32,
        }
    }
}

/// Resolve reliable SR lanes for all participants, falling back to Smite / CS+Vision heuristics
/// when LCU fallback omits or duplicates `team_position`.
fn resolve_team_lanes(participants: &[ParticipantMatchStats]) -> Vec<SrLane> {
    let mut lanes: Vec<Option<SrLane>> = participants
        .iter()
        .map(|p| SrLane::from_raw(&p.team_position))
        .collect();

    for team_id in [100u32, 200u32] {
        let idxs: Vec<usize> = participants
            .iter()
            .enumerate()
            .filter(|(_, p)| p.team_id == team_id)
            .map(|(i, _)| i)
            .collect();
        if idxs.is_empty() {
            continue;
        }

        // Check if team already has 5 distinct resolved lanes
        let all_set = idxs.iter().all(|&i| lanes[i].is_some());
        let unique_cnt = {
            let mut seen = Vec::new();
            for &i in &idxs {
                if let Some(l) = lanes[i] {
                    if !seen.contains(&l) {
                        seen.push(l);
                    }
                }
            }
            seen.len()
        };
        if all_set && unique_cnt == idxs.len() {
            continue;
        }

        // Heuristic fill for missing/colliding lanes inside this team
        let mut taken = [false; 5]; // Top, Jg, Mid, Bot, Sup
        let mut unassigned = Vec::new();
        for &i in &idxs {
            if let Some(l) = lanes[i] {
                let slot = l as usize;
                if !taken[slot] {
                    taken[slot] = true;
                } else {
                    lanes[i] = None;
                    unassigned.push(i);
                }
            } else {
                unassigned.push(i);
            }
        }

        // 1. Smite -> Jungle
        if !taken[SrLane::Jungle as usize] {
            if let Some(pos) = unassigned
                .iter()
                .position(|&i| participants[i].spell1_id == SPELL_SMITE || participants[i].spell2_id == SPELL_SMITE)
            {
                let i = unassigned.remove(pos);
                lanes[i] = Some(SrLane::Jungle);
                taken[SrLane::Jungle as usize] = true;
            }
        }

        // 2. Lowest CS (tie-broken by highest vision) -> Support
        if !taken[SrLane::Support as usize] && !unassigned.is_empty() {
            if let Some((pos, _)) = unassigned.iter().enumerate().min_by(|(_, &a), (_, &b)| {
                let pa = &participants[a];
                let pb = &participants[b];
                pa.cs
                    .cmp(&pb.cs)
                    .then_with(|| pb.vision_score.total_cmp(&pa.vision_score))
            }) {
                let i = unassigned.remove(pos);
                lanes[i] = Some(SrLane::Support);
                taken[SrLane::Support as usize] = true;
            }
        }

        // 3. Remaining slots in deterministic order
        let rem_lanes = [
            SrLane::Top,
            SrLane::Jungle,
            SrLane::Middle,
            SrLane::Bottom,
            SrLane::Support,
        ];
        for l in rem_lanes {
            if !taken[l as usize] && !unassigned.is_empty() {
                let i = unassigned.remove(0);
                lanes[i] = Some(l);
                taken[l as usize] = true;
            }
        }
    }

    lanes
        .into_iter()
        .map(|l| l.unwrap_or(SrLane::Middle))
        .collect()
}

/// SR-native item profile for a participant (strictly completed items >= 1800g, excluding boots).
struct SrItemProfile {
    enchanter: f64,
    tank: f64,
    bruiser: f64,
    offense: f64,
    completed_count: usize,
}

fn classify_sr_items(items: &[u32; 7], catalog: &DDragonCatalog) -> SrItemProfile {
    let mut prof = SrItemProfile {
        enchanter: 0.0,
        tank: 0.0,
        bruiser: 0.0,
        offense: 0.0,
        completed_count: 0,
    };

    for &raw_id in &items[0..6] {
        if raw_id == 0 {
            continue;
        }
        let base = raw_id % 10_000;
        if ENCHANTER_ITEM_BASES.contains(&base) {
            prof.enchanter += 1.25;
            prof.completed_count += 1;
            continue;
        }
        let Some(item) = catalog.items.get(&raw_id).or_else(|| catalog.items.get(&base)) else {
            continue;
        };
        if item.gold_total < 1800 || item.tags.iter().any(|t| t == "Boots") {
            continue;
        }
        prof.completed_count += 1;

        if item.heal_shield_power > 0.0 {
            prof.enchanter += 1.25;
        } else if MAGE_OFFENSE_DEF_BASES.contains(&base) || SR_AP_SUSTAIN_BASES.contains(&base) {
            prof.offense += 1.0;
        } else {
            let is_off_ad = item.ad >= 30.0 || item.crit > 0.0 || item.attack_speed >= 0.20;
            let is_off_ap = item.ap >= 50.0;
            let is_def = item.armor >= 30.0 || item.mr >= 30.0 || item.hp >= 350.0;
            if is_def && (item.ad >= 25.0 || item.ap >= 45.0) {
                prof.bruiser += 1.0;
            } else if is_def {
                prof.tank += 1.0;
            } else if is_off_ad || is_off_ap {
                prof.offense += 1.0;
            } else {
                prof.bruiser += 0.5;
                prof.tank += 0.5;
            }
        }
    }

    prof
}

/// 8 SR canonical dimensions:
/// [0]=Matchup, [1]=Damage, [2]=Economy, [3]=Survival, [4]=KP, [5]=Objectives, [6]=Vision, [7]=Utility
struct LaneArchetype {
    weights: [f64; 8],
    cc_anchor_per_min: f64,
    enchanter_ratio: f64,
    tank_ratio: f64,
    label: &'static str,
}

fn infer_sr_archetype(
    lane: SrLane,
    p: &ParticipantMatchStats,
    catalog: &DDragonCatalog,
) -> LaneArchetype {
    let tags = catalog
        .champions
        .get(&p.champion_id)
        .map(|c| c.tags.as_slice())
        .unwrap_or(&[]);
    let primary = tags.first().map(|s| s.as_str()).unwrap_or("");
    let has_tag = |t: &str| tags.iter().any(|x| x == t);
    let ip = classify_sr_items(&p.items, catalog);
    let iw = if ip.completed_count == 0 {
        0.0
    } else {
        (0.25 + 0.12 * ip.completed_count as f64).min(0.65)
    };
    let item_sum = (ip.enchanter + ip.tank + ip.bruiser + ip.offense).max(1e-6);

    match lane {
        SrLane::Top => {
            let (p_tank, p_bru, p_car) = match primary {
                "Tank" => (0.75, 0.20, 0.05),
                "Fighter" => (0.15, 0.70, 0.15),
                _ => (0.05, 0.25, 0.70),
            };
            let i_tank = ip.tank / item_sum;
            let i_bru = ip.bruiser / item_sum;
            let i_car = (ip.offense + ip.enchanter) / item_sum;
            let mut a = (1.0 - iw) * p_tank + iw * i_tank;
            let mut b = (1.0 - iw) * p_bru + iw * i_bru;
            let mut c = (1.0 - iw) * p_car + iw * i_car;
            let s = (a + b + c).max(1e-6);
            a /= s;
            b /= s;
            c /= s;

            const W_TANK: [f64; 8] = [0.20, 0.11, 0.10, 0.15, 0.10, 0.11, 0.05, 0.18];
            const W_BRU: [f64; 8] = [0.22, 0.18, 0.12, 0.15, 0.09, 0.11, 0.04, 0.09];
            const W_CAR: [f64; 8] = [0.22, 0.24, 0.14, 0.16, 0.08, 0.10, 0.04, 0.02];
            let mut w = [0.0; 8];
            for k in 0..8 {
                w[k] = a * W_TANK[k] + b * W_BRU[k] + c * W_CAR[k];
            }
            LaneArchetype {
                weights: w,
                cc_anchor_per_min: a * 1.65 + b * 1.10 + c * 0.85,
                enchanter_ratio: 0.0,
                tank_ratio: a + 0.55 * b,
                label: "上单",
            }
        }
        SrLane::Jungle => {
            let (p_tank, p_bru, p_car) = match primary {
                "Tank" => (0.72, 0.23, 0.05),
                "Fighter" => (0.18, 0.65, 0.17),
                _ => (0.05, 0.22, 0.73),
            };
            let i_tank = ip.tank / item_sum;
            let i_bru = ip.bruiser / item_sum;
            let i_car = (ip.offense + ip.enchanter) / item_sum;
            let mut a = (1.0 - iw) * p_tank + iw * i_tank;
            let mut b = (1.0 - iw) * p_bru + iw * i_bru;
            let mut c = (1.0 - iw) * p_car + iw * i_car;
            let s = (a + b + c).max(1e-6);
            a /= s;
            b /= s;
            c /= s;

            const W_TANK: [f64; 8] = [0.18, 0.09, 0.09, 0.15, 0.15, 0.15, 0.06, 0.13];
            const W_BRU: [f64; 8] = [0.20, 0.16, 0.11, 0.15, 0.14, 0.14, 0.05, 0.05];
            const W_CAR: [f64; 8] = [0.21, 0.22, 0.13, 0.15, 0.12, 0.12, 0.05, 0.00];
            let mut w = [0.0; 8];
            for k in 0..8 {
                w[k] = a * W_TANK[k] + b * W_BRU[k] + c * W_CAR[k];
            }
            LaneArchetype {
                weights: w,
                cc_anchor_per_min: a * 1.60 + b * 1.15 + c * 0.90,
                enchanter_ratio: 0.0,
                tank_ratio: a + 0.50 * b,
                label: "打野",
            }
        }
        SrLane::Middle => {
            let (p_mage, p_assn, p_util) = if primary == "Assassin" {
                (0.20, 0.78, 0.02)
            } else if primary == "Support" || (primary == "Mage" && has_tag("Support") && ip.enchanter > 0.0) {
                (0.40, 0.05, 0.55)
            } else if primary == "Tank" {
                (0.20, 0.05, 0.75)
            } else {
                (0.78, 0.12, 0.10)
            };
            let i_util = (ip.enchanter + ip.tank) / item_sum;
            let i_mage = (ip.offense + ip.bruiser) / item_sum;
            let mut a = (1.0 - iw) * p_mage + iw * i_mage * (1.0 - p_assn * 0.5);
            let mut b = (1.0 - iw) * p_assn + iw * i_mage * (p_assn * 0.5);
            let mut c = (1.0 - iw) * p_util + iw * i_util;
            let s = (a + b + c).max(1e-6);
            a /= s;
            b /= s;
            c /= s;

            const W_MAGE: [f64; 8] = [0.21, 0.25, 0.13, 0.16, 0.11, 0.08, 0.04, 0.02];
            const W_ASSN: [f64; 8] = [0.23, 0.23, 0.10, 0.17, 0.13, 0.08, 0.04, 0.02];
            const W_UTIL: [f64; 8] = [0.18, 0.14, 0.10, 0.15, 0.14, 0.08, 0.06, 0.15];
            let mut w = [0.0; 8];
            for k in 0..8 {
                w[k] = a * W_MAGE[k] + b * W_ASSN[k] + c * W_UTIL[k];
            }
            LaneArchetype {
                weights: w,
                cc_anchor_per_min: 1.15,
                enchanter_ratio: if ip.enchanter > 0.0 { c } else { 0.0 },
                tank_ratio: 0.25 * c,
                label: "中单",
            }
        }
        SrLane::Bottom => LaneArchetype {
            weights: [0.22, 0.26, 0.16, 0.16, 0.09, 0.08, 0.03, 0.00],
            cc_anchor_per_min: 0.80,
            enchanter_ratio: 0.0,
            tank_ratio: 0.0,
            label: "下路",
        },
        SrLane::Support => {
            // Strictly separate Enchanter / Vanguard / Carry-Poke supports so Mage/Assassin supports
            // (Lux, Xerath, Brand, Vel'Koz, Pyke, Ashe) NEVER receive enchanter heal/shield penalties!
            let is_true_enchanter_prior =
                primary == "Support" && !has_tag("Tank") && !has_tag("Assassin") && !has_tag("Marksman");
            let is_vanguard_prior = has_tag("Tank") || primary == "Fighter";
            let (p_ench, p_van, p_poke) = if is_true_enchanter_prior {
                (0.75, 0.05, 0.20)
            } else if is_vanguard_prior {
                (0.00, 0.88, 0.12)
            } else {
                // Mage / Assassin / Marksman supports -> pure carry-poke unless buying enchanter items
                (0.00, 0.05, 0.95)
            };

            let i_ench = ip.enchanter / item_sum;
            let i_van = (ip.tank + 0.5 * ip.bruiser) / item_sum;
            let i_poke = (ip.offense + 0.5 * ip.bruiser) / item_sum;

            let mut ench = (1.0 - iw) * p_ench + iw * i_ench;
            let mut van = (1.0 - iw) * p_van + iw * i_van;
            let mut poke = (1.0 - iw) * p_poke + iw * i_poke;

            // SGP telemetry guard: if player has zero enchanter items and negligible ally HS, strip enchanter
            if p.data_source == DataSourceKind::SgpFull {
                let hs = p.heals_on_teammates.unwrap_or(0.0).max(0.0)
                    + p.shielded_on_teammates.unwrap_or(0.0).max(0.0);
                let mins = (p.game_duration_sec as f64 / 60.0).max(5.0);
                if ip.enchanter < 0.5 && hs < 60.0 * mins {
                    poke += ench;
                    ench = 0.0;
                } else if !is_vanguard_prior && hs >= 220.0 * mins && ench < 0.35 {
                    let boost = (0.45 - ench).max(0.0);
                    ench += boost;
                    poke = (poke - boost * 0.7).max(0.0);
                    van = (van - boost * 0.3).max(0.0);
                }
            }

            let s = (ench + van + poke).max(1e-6);
            ench /= s;
            van /= s;
            poke /= s;

            const W_ENCH: [f64; 8] = [0.16, 0.04, 0.00, 0.16, 0.18, 0.02, 0.20, 0.24];
            const W_VAN: [f64; 8] = [0.16, 0.05, 0.00, 0.15, 0.18, 0.02, 0.20, 0.24];
            const W_POKE: [f64; 8] = [0.18, 0.20, 0.00, 0.18, 0.16, 0.02, 0.18, 0.08];
            let mut w = [0.0; 8];
            for k in 0..8 {
                w[k] = ench * W_ENCH[k] + van * W_VAN[k] + poke * W_POKE[k];
            }
            let label = if ench >= van && ench >= poke {
                "软辅"
            } else if van >= poke {
                "硬辅"
            } else {
                "法游辅"
            };
            LaneArchetype {
                weights: w,
                cc_anchor_per_min: ench * 1.50 + van * 2.35 + poke * 1.45,
                enchanter_ratio: ench,
                tank_ratio: van,
                label,
            }
        }
    }
}

fn phi_sr(ratio: f64, k: f64) -> f64 {
    (70.0 + k * ratio.max(0.06).ln()).clamp(28.0, 98.0)
}

/// Score all participants of a Summoner's Rift match using the dedicated SR Engine v3.
pub fn score_sr_match(
    all_participants: &[ParticipantMatchStats],
    catalog: &DDragonCatalog,
) -> Vec<Option<SingleMatchScore>> {
    if all_participants.is_empty() || all_participants[0].game_duration_sec < 300 {
        return vec![None; all_participants.len()];
    }

    let lanes = resolve_team_lanes(all_participants);
    let n = all_participants.len();
    let minutes = (all_participants[0].game_duration_sec as f64 / 60.0).max(5.0);
    let dur_sec = (all_participants[0].game_duration_sec as f64).max(300.0);

    // 8 non-support trimmed means (prevents supports from distorting carry denominators)
    let non_sup: Vec<&ParticipantMatchStats> = all_participants
        .iter()
        .zip(lanes.iter())
        .filter(|(_, &l)| l != SrLane::Support)
        .map(|(p, _)| p)
        .collect();
    let pool: &[&ParticipantMatchStats] = if non_sup.len() >= 4 {
        &non_sup
    } else {
        // Fallback for degenerate custom matches
        return vec![None; n];
    };

    let dmg_trim = trimmed_mean(&pool.iter().map(|p| p.damage_to_champions.max(0.0)).collect::<Vec<_>>())
        .max(450.0 * minutes);
    let dpg_trim = trimmed_mean(
        &pool
            .iter()
            .map(|p| p.damage_to_champions.max(0.0) / p.gold_earned.max(1000.0))
            .collect::<Vec<_>>(),
    )
    .max(0.90);
    let cs_pm_trim = trimmed_mean(&pool.iter().map(|p| p.cs as f64 / minutes).collect::<Vec<_>>()).max(4.5);
    let gpm_trim = trimmed_mean(&pool.iter().map(|p| p.gold_earned.max(0.0) / minutes).collect::<Vec<_>>())
        .max(320.0);

    let tank_all: Vec<f64> = all_participants
        .iter()
        .map(|p| (p.damage_taken + p.damage_self_mitigated).max(0.0))
        .collect();
    let tank_trim = trimmed_mean(&tank_all).max(750.0 * minutes);
    let tpd_trim = trimmed_mean(
        &all_participants
            .iter()
            .map(|p| (p.damage_taken + p.damage_self_mitigated).max(0.0) / (p.deaths.max(1) as f64))
            .collect::<Vec<_>>(),
    )
    .max(3000.0);
    let avg_deaths_match = (all_participants.iter().map(|p| p.deaths as f64).sum::<f64>()
        / (n as f64))
        .max(2.0);

    // Precompute team totals for residualization
    let mut team_kills = [1.0f64; 2];
    let mut team_gold = [0.0f64; 2];
    let mut team_lvl = [0.0f64; 2];
    let mut team_cnt = [0.0f64; 2];
    let mut team_turret = [0.0f64; 2];
    let mut team_epic = [0.0f64; 2];

    for p in all_participants {
        let ti = if p.team_id == 100 { 0 } else { 1 };
        team_kills[ti] += p.kills as f64;
        team_gold[ti] += p.gold_earned.max(0.0);
        team_lvl[ti] += p.champ_level as f64;
        team_cnt[ti] += 1.0;
        let tur = p.damage_to_turrets.max(0.0);
        let epic = (p.damage_to_objectives.max(0.0) - tur).max(0.0);
        team_turret[ti] += tur;
        team_epic[ti] += epic;
    }
    // Remove initial +1 seed when actual kills > 0
    for tk in &mut team_kills {
        if *tk > 1.5 {
            *tk -= 1.0;
        }
    }

    // Duration-adjusted vision factor for early support item quest ramp
    let vis_dur_factor = ((minutes - 4.0) / 18.0).clamp(0.68, 1.0);
    // Duration-adjusted farming ramp (avoids penalizing <20m surrenders)
    let econ_dur_factor = ((minutes - 3.0) / 22.0).clamp(0.80, 1.0);

    let mut out = Vec::with_capacity(n);

    for (idx, p) in all_participants.iter().enumerate() {
        let lane = lanes[idx];
        let ti = if p.team_id == 100 { 0 } else { 1 };
        let oi = 1 - ti;
        let arch = infer_sr_archetype(lane, p, catalog);

        // Locate lane opponent on enemy team
        let opp = all_participants
            .iter()
            .zip(lanes.iter())
            .find(|(other, &ol)| other.team_id != p.team_id && ol == lane)
            .map(|(other, _)| other);

        // Detect fasting Senna (BOT with low CS/m paired with farming ally SUP)
        let ally_sup_cs_pm = all_participants
            .iter()
            .zip(lanes.iter())
            .find(|(other, &ol)| other.team_id == p.team_id && ol == SrLane::Support)
            .map(|(other, _)| other.cs as f64 / minutes)
            .unwrap_or(0.0);
        let my_cs_pm = p.cs as f64 / minutes;
        let is_fasting_bot = lane == SrLane::Bottom && my_cs_pm < 3.5 && ally_sup_cs_pm >= 4.0;

        let kp = ((p.kills + p.assists) as f64 / team_kills[ti]).clamp(0.0, 1.0);
        let tur = p.damage_to_turrets.max(0.0);
        let epic = (p.damage_to_objectives.max(0.0) - tur).max(0.0);
        let turret_share = if team_turret[ti] > 500.0 {
            (tur / team_turret[ti]).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let epic_share = if team_epic[ti] > 1500.0 {
            (epic / team_epic[ti]).clamp(0.0, 1.0)
        } else {
            0.20
        };
        let gold_util = if p.gold_earned > 1.0 {
            (p.gold_spent / p.gold_earned).clamp(0.0, 1.0)
        } else {
            0.85
        };

        // 1. Team-residualized head-to-head lane matchup differential (S_matchup)
        let avg_team_gdiff = (team_gold[ti] - team_gold[oi]) / team_cnt[ti].max(1.0);
        let avg_team_ldiff = (team_lvl[ti] / team_cnt[ti].max(1.0))
            - (team_lvl[oi] / team_cnt[oi].max(1.0));
        let (s_matchup, raw_gdiff) = if let Some(op) = opp {
            let gdiff = p.gold_earned - op.gold_earned;
            let g_eff = (0.45 * gdiff + 0.55 * (gdiff - avg_team_gdiff)) / minutes;
            let ldiff = (p.champ_level as f64) - (op.champ_level as f64);
            let l_eff = 0.45 * ldiff + 0.55 * (ldiff - avg_team_ldiff);
            let cs_diff = (p.cs as f64 - op.cs as f64) / minutes;
            let dmg_ratio_ln = ((p.damage_to_champions.max(0.0) + 2500.0)
                / (op.damage_to_champions.max(0.0) + 2500.0))
                .ln();

            let z_m = match lane {
                SrLane::Support => {
                    let vpm_i = p.vision_score.max(0.0) / minutes;
                    let vpm_o = op.vision_score.max(0.0) / minutes;
                    let opp_kp = ((op.kills + op.assists) as f64 / team_kills[oi]).clamp(0.0, 1.0);
                    let imp_i = (p.kills as f64 + 0.75 * p.assists as f64 - 1.5 * p.deaths as f64)
                        / (minutes / 10.0).max(1.0);
                    let imp_o = (op.kills as f64 + 0.75 * op.assists as f64 - 1.5 * op.deaths as f64)
                        / (minutes / 10.0).max(1.0);
                    0.30 * ((vpm_i - vpm_o) / 0.80).tanh()
                        + 0.25 * ((kp - opp_kp) / 0.20).tanh()
                        + 0.25 * ((imp_i - imp_o) / 4.5).tanh()
                        + 0.20 * (l_eff / 2.2).tanh()
                }
                SrLane::Jungle => {
                    let op_tur = op.damage_to_turrets.max(0.0);
                    let op_epic = (op.damage_to_objectives.max(0.0) - op_tur).max(0.0);
                    let epic_ln = ((epic + 3000.0) / (op_epic + 3000.0)).ln();
                    0.36 * (g_eff / 90.0).tanh()
                        + 0.18 * (cs_diff / 1.9).tanh()
                        + 0.14 * (l_eff / 2.2).tanh()
                        + 0.16 * (dmg_ratio_ln / 0.60).tanh()
                        + 0.16 * (epic_ln / 0.85).tanh()
                }
                SrLane::Bottom if is_fasting_bot => {
                    0.45 * (g_eff / 90.0).tanh()
                        + 0.20 * (l_eff / 2.2).tanh()
                        + 0.35 * (dmg_ratio_ln / 0.60).tanh()
                }
                _ => {
                    0.42 * (g_eff / 90.0).tanh()
                        + 0.20 * (cs_diff / 1.9).tanh()
                        + 0.16 * (l_eff / 2.2).tanh()
                        + 0.22 * (dmg_ratio_ln / 0.60).tanh()
                }
            };
            ((70.0 + 26.0 * z_m).clamp(32.0, 98.0), gdiff)
        } else {
            (70.0, 0.0)
        };

        // 2. Damage & gold conversion (S_dmg)
        let r_dmg = p.damage_to_champions.max(0.0) / dmg_trim;
        let dpg = p.damage_to_champions.max(0.0) / p.gold_earned.max(1000.0);
        let r_dpg = dpg / dpg_trim;
        let eff_dmg = r_dmg.powf(0.75) * r_dpg.powf(0.25) * (0.90 + 0.22 * kp).clamp(0.90, 1.12);
        let dmg_role_expect = match lane {
            SrLane::Support => 0.72,
            SrLane::Jungle => 0.90,
            _ => 1.00,
        };
        let s_dmg = phi_sr(eff_dmg / dmg_role_expect, 26.0);

        // 3. Farming & Economy (S_econ) — relative to 8 non-support pool + duration-adjusted anchor
        let my_gpm = p.gold_earned.max(0.0) / minutes;
        let cs_base = 0.55 * cs_pm_trim + 0.45 * (6.4 * econ_dur_factor);
        let gpm_base = 0.55 * gpm_trim + 0.45 * (385.0 * econ_dur_factor);
        let s_econ = if is_fasting_bot {
            phi_sr(my_gpm / gpm_base, 26.0)
        } else {
            0.55 * phi_sr(my_cs_pm / cs_base, 24.0) + 0.45 * phi_sr(my_gpm / gpm_base, 26.0)
        };

        // 4. Survival, death-time cost & anti-KDA-farmer cap (S_surv)
        let kda = (p.kills as f64 + 0.80 * p.assists as f64) / ((p.deaths as f64) + 0.8);
        let kda_expect = if lane == SrLane::Support { 2.65 } else { 2.25 };
        let s_kda = phi_sr(kda / kda_expect, 21.0);
        let death_ratio = (p.deaths as f64) / avg_deaths_match;
        let dead_time_ratio = (p.total_time_spent_dead_sec.max(0.0) / dur_sec).clamp(0.0, 1.0);
        let feed_pen = ((death_ratio - 1.15).max(0.0) * 14.0
            + (dead_time_ratio - 0.14).max(0.0) * 55.0)
            .min(26.0);
        let mut s_surv = (s_kda - feed_pen).clamp(30.0, 96.0);

        // Anti-KDA-farmer cap: refusing to participate in active games without split-pushing
        if team_kills[ti] >= 8.0 && kp < 0.30 && turret_share < 0.30 {
            let cap = (62.0 + 25.0 * (r_dmg - 0.65).max(0.0)).clamp(60.0, 74.0);
            s_surv = s_surv.min(cap);
        }

        // 5. Lane-centered Kill Participation with split-push protection (S_kp)
        let c_kp = lane.kp_center();
        let kp_smooth = ((p.kills + p.assists) as f64 + 2.5 * c_kp) / (team_kills[ti] + 2.5);
        let s_kp_abs = (70.0 + (kp_smooth - c_kp) * 82.0).clamp(32.0, 97.0);
        let s_kp_diff = if let Some(op) = opp {
            let opp_kp = ((op.kills + op.assists) as f64 + 2.5 * c_kp) / (team_kills[oi] + 2.5);
            (70.0 + (kp_smooth - opp_kp) * 75.0).clamp(35.0, 97.0)
        } else {
            70.0
        };
        let mut s_kp = 0.72 * s_kp_abs + 0.28 * s_kp_diff;

        // 6. Separated Turret & Epic Objective contribution (S_obj)
        let s_tur = if team_turret[ti] > 800.0 {
            let tur_expect = match lane {
                SrLane::Top => 0.26,
                SrLane::Bottom => 0.24,
                SrLane::Middle => 0.20,
                SrLane::Jungle => 0.14,
                SrLane::Support => 0.08,
            };
            phi_sr(turret_share / tur_expect, 16.0).clamp(50.0, 95.0)
        } else {
            70.0
        };
        let s_epic = if team_epic[ti] > 2000.0 {
            let epic_expect = match lane {
                SrLane::Jungle => 0.42,
                SrLane::Bottom => 0.20,
                SrLane::Top | SrLane::Middle => 0.14,
                SrLane::Support => 0.06,
            };
            phi_sr(epic_share / epic_expect, 16.0).clamp(50.0, 95.0)
        } else {
            70.0
        };
        let s_obj = match lane {
            SrLane::Jungle => 0.78 * s_epic + 0.22 * s_tur,
            SrLane::Top => 0.80 * s_tur + 0.20 * s_epic,
            SrLane::Middle => 0.75 * s_tur + 0.25 * s_epic,
            SrLane::Bottom => 0.65 * s_tur + 0.35 * s_epic,
            SrLane::Support => 0.50 * s_tur + 0.50 * s_epic,
        };

        // Effective Top split-push protection (must hold lane gold & not int)
        if lane == SrLane::Top
            && turret_share >= 0.35
            && raw_gdiff >= -500.0
            && (p.deaths as f64) <= 1.25 * avg_deaths_match
        {
            s_kp = s_kp.max(0.45 * s_kp + 0.55 * s_tur);
        }

        // 7. Vision control (S_vis) with duration adjustment + lane opponent comparison
        let my_vpm = p.vision_score.max(0.0) / minutes;
        let vis_anchor = lane.vpm_anchor() * vis_dur_factor;
        let s_vis_abs = phi_sr(my_vpm / vis_anchor, 22.0);
        let s_vis_opp = if let Some(op) = opp {
            let op_vpm = (op.vision_score.max(0.0) / minutes).max(0.25);
            phi_sr(my_vpm.max(0.15) / op_vpm, 20.0)
        } else {
            s_vis_abs
        };
        let s_vis = (0.45 * s_vis_abs + 0.55 * s_vis_opp).clamp(34.0, 96.0);

        // 8. Role-specific Utility (S_util): Tankiness (65% total + 35% per-death) + CC + Ally HS
        let my_tank = (p.damage_taken + p.damage_self_mitigated).max(0.0);
        let r_tank = (my_tank / tank_trim).powf(0.65)
            * ((my_tank / (p.deaths.max(1) as f64)) / tpd_trim).powf(0.35);
        let tank_expect = if lane == SrLane::Support { 0.85 } else { 1.15 };
        let s_tank = phi_sr(r_tank / tank_expect, 24.0);

        let has_immob = p.enemy_champion_immobilizations.is_some();
        let cc_anchor = arch.cc_anchor_per_min * if has_immob { 1.0 } else { 0.72 };
        let cc_pm = (p.time_ccing_others.max(0.0)
            + 0.5 * p.enemy_champion_immobilizations.unwrap_or(0.0))
            / minutes;
        let s_cc = phi_sr(cc_pm / cc_anchor.max(0.4), 20.0);

        let has_ally_hs = p.heals_on_teammates.is_some() || p.shielded_on_teammates.is_some();
        let s_hs = if has_ally_hs {
            let hs = p.heals_on_teammates.unwrap_or(0.0).max(0.0)
                + p.shielded_on_teammates.unwrap_or(0.0).max(0.0);
            let hs_base = (265.0 * minutes).max(1800.0);
            Some(phi_sr(hs / hs_base, 24.0))
        } else {
            None
        };

        let mut weights = arch.weights;
        let mut lcu_shield_degraded = false;
        let s_util = if arch.enchanter_ratio >= 0.30 {
            if let Some(hs_val) = s_hs {
                0.68 * hs_val + 0.32 * s_cc
            } else {
                // LCU fallback for true enchanter: keep CC, trim missing HS share and renormalize
                lcu_shield_degraded = p.data_source == DataSourceKind::LcuDetailFallback;
                weights[7] = (weights[7] - 0.14 * arch.enchanter_ratio).max(0.04);
                s_cc
            }
        } else if arch.tank_ratio >= 0.35 {
            0.55 * s_tank + 0.45 * s_cc
        } else {
            s_cc
        };

        let w_sum: f64 = weights.iter().sum();
        if w_sum > 1e-9 {
            for w in &mut weights {
                *w /= w_sum;
            }
        }

        let subs = [s_matchup, s_dmg, s_econ, s_surv, s_kp, s_obj, s_vis, s_util];
        let perf_raw: f64 = weights.iter().zip(subs.iter()).map(|(w, s)| w * s).sum();
        // Recenter (-1.43 empirical offset) & calibrate spread to target μ=7.00, σ≈1.00 across all 5 lanes
        let perf_100 = (70.0 + (lane.dispersion_alpha() * 1.22) * (perf_raw - 68.57)).clamp(25.0, 99.0);

        // Core output excludes survival/KDA & win/loss (used for passive-OB hunzi guard)
        let core_indices = [0usize, 1, 2, 5, 6, 7];
        let core_w_sum: f64 = core_indices.iter().map(|&i| weights[i]).sum();
        let core_100 = if core_w_sum > 1e-9 {
            core_indices
                .iter()
                .map(|&i| (weights[i] / core_w_sum) * subs[i])
                .sum::<f64>()
        } else {
            perf_100
        };

        // Pure performance score on OP.GG 0.0–10.0 scale (used for aggregation & MVP/SVP)
        let perf_10 = ((perf_100 / 10.0) * 100.0).round() / 100.0;
        let core_10 = ((core_100 / 10.0) * 100.0).round() / 100.0;
        // Light ±0.15 display win tilt ONLY on single-match display score (zero contamination in aggregation)
        let win_tilt = if p.win { 0.15 } else { -0.15 };
        let final_10 = (((perf_100 / 10.0) + win_tilt).clamp(2.5, 10.0) * 10.0).round() / 10.0;

        out.push(Some(SingleMatchScore {
            performance_score: perf_10,
            final_score: final_10,
            core_output_score: core_10,
            kill_participation: kp,
            lane_kp_ratio: (kp / c_kp).clamp(0.0, 3.0),
            turret_share,
            epic_share,
            cs_per_min: my_cs_pm,
            vision_per_min: my_vpm,
            deaths_per_10m: (p.deaths as f64) / (minutes / 10.0).max(0.5),
            deaths_ratio_to_match: death_ratio,
            gold_utilization: gold_util,
            dominant_role: arch.label.to_string(),
            match_grade: compute_match_grade(final_10).to_string(),
            is_mvp: false,
            is_svp: false,
            lcu_shield_degraded,
            win: p.win,
        }));
    }

    out
}
