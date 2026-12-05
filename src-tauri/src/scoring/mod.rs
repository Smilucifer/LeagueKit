//! LeagueKit v2 Scoring Engine
//!
//! Converged from 3-perspective audit (statistics/anti-gaming, KIWI gameplay, real SGP/LCU snapshots):
//! 1. Soft-blended 5-role convex weights (eliminates max() Winner's Curse inflation).
//! 2. Full-match 10-player trimmed mean (TrimMean_G) to eliminate zero-sum team-share distortion.
//! 3. Clamped gold utilization min(1.0, gold_spent / gold_earned) & dead-time ratio to protect tactical ARAM/KIWI resets.
//! 4. SGP/LCU fallback parity via masked renormalization when teammate heal/shield fields are absent in LCU.
//! 5. Bayesian shrinkage + zero-deadzone 3-layer tier & badge classification.

pub mod tags;
pub use tags::{compute_player_fun_tags, FunTagTone, PlayerFunTag};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DataSourceKind {
    SgpFull,
    LcuDetailFallback,
}

/// Soft role tendency vector summing to 1.0 (computed from champion prior + completed item profile).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleBlend {
    pub carry: f64,
    pub tank_frontline: f64,
    pub engage_support: f64,
    pub enchanter_support: f64,
    pub bruiser: f64,
}

impl RoleBlend {
    pub fn normalized(self) -> Self {
        let sum = self.carry.max(0.0)
            + self.tank_frontline.max(0.0)
            + self.engage_support.max(0.0)
            + self.enchanter_support.max(0.0)
            + self.bruiser.max(0.0);
        if sum <= 1e-9 {
            return Self {
                carry: 0.2,
                tank_frontline: 0.2,
                engage_support: 0.2,
                enchanter_support: 0.2,
                bruiser: 0.2,
            };
        }
        Self {
            carry: self.carry.max(0.0) / sum,
            tank_frontline: self.tank_frontline.max(0.0) / sum,
            engage_support: self.engage_support.max(0.0) / sum,
            enchanter_support: self.enchanter_support.max(0.0) / sum,
            bruiser: self.bruiser.max(0.0) / sum,
        }
    }

    pub fn dominant_label(self) -> &'static str {
        let pairs = [
            (self.carry, "输出位"),
            (self.tank_frontline, "硬辅坦"),
            (self.engage_support, "开团辅"),
            (self.enchanter_support, "软辅功能"),
            (self.bruiser, "战士位"),
        ];
        pairs
            .into_iter()
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|p| p.1)
            .unwrap_or("综合位")
    }
}

/// Single participant stats normalized from SGP or LCU full match detail.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParticipantMatchStats {
    pub puuid: String,
    pub team_id: u32,
    pub win: bool,
    pub game_duration_sec: u32,
    pub kills: u32,
    pub deaths: u32,
    pub assists: u32,
    pub damage_to_champions: f64,
    pub damage_taken: f64,
    pub damage_self_mitigated: f64,
    pub damage_to_turrets: f64,
    pub time_ccing_others: f64,
    /// Only available in SGP challenges; None on LCU fallback.
    pub enemy_champion_immobilizations: Option<f64>,
    /// Only available in SGP; None on LCU fallback (never fall back to raw self totalHeal).
    pub heals_on_teammates: Option<f64>,
    pub shielded_on_teammates: Option<f64>,
    pub gold_earned: f64,
    pub gold_spent: f64,
    pub total_time_spent_dead_sec: f64,
    pub spell1_id: u32,
    pub spell2_id: u32,
    pub role_blend: RoleBlend,
    pub data_source: DataSourceKind,
    #[serde(default)]
    pub cs: u32,
    #[serde(default)]
    pub vision_score: f64,
    #[serde(default)]
    pub damage_to_objectives: f64,
    #[serde(default)]
    pub team_position: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SingleMatchScore {
    pub performance_score: f64,
    pub final_score: f64,
    pub core_output_score: f64,
    pub kill_participation: f64,
    pub turret_share: f64,
    pub gold_utilization: f64,
    pub dominant_role: String,
    pub lcu_shield_degraded: bool,
    pub win: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MainTier {
    InsufficientSample,
    TopHorse,
    MidHorse,
    LowHorse,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlashAudit {
    pub flash_games: u32,
    pub flash_on_d: u32,
    pub flash_on_f: u32,
    pub suspicious: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AggregatedPlayerEval {
    pub sample_count: usize,
    pub shrunk_score: Option<f64>,
    pub raw_weighted_score: Option<f64>,
    pub shrunk_win_rate: Option<f64>,
    pub main_tier: MainTier,
    pub win_contrast_suffix: Option<String>,
    pub is_hunzi: bool,
    pub low_confidence: bool,
    pub lcu_degraded_games: usize,
    pub flash_audit: FlashAudit,
}

/// 7-dimensional canonical sub-scores (each centered at 70, bounded [32, 99]):
/// [0]=Damage & Conversion, [1]=Effective Tankiness, [2]=Crowd Control,
/// [3]=Ally Heal+Shield (optional in LCU), [4]=Kill Participation, [5]=Survival & Econ Reset, [6]=Turret Push
const W_CARRY: [f64; 7] = [0.34, 0.04, 0.08, 0.00, 0.24, 0.18, 0.12];
const W_TANK: [f64; 7] = [0.10, 0.34, 0.24, 0.04, 0.20, 0.05, 0.03];
const W_ENGAGE: [f64; 7] = [0.10, 0.20, 0.34, 0.06, 0.24, 0.04, 0.02];
const W_ENCHANTER: [f64; 7] = [0.06, 0.04, 0.16, 0.36, 0.24, 0.12, 0.02];
const W_BRUISER: [f64; 7] = [0.24, 0.24, 0.14, 0.02, 0.20, 0.10, 0.06];

/// Compute trimmed mean across all match participants by dropping the highest and lowest value
/// (when len >= 4), preventing a high-rolling prism augment outlier from distorting the denominator.
pub fn trimmed_mean(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if sorted.is_empty() {
        return 0.0;
    }
    sorted.sort_by(|a, b| a.total_cmp(b));
    if sorted.len() >= 4 {
        let slice = &sorted[1..sorted.len() - 1];
        slice.iter().sum::<f64>() / (slice.len() as f64)
    } else {
        sorted.iter().sum::<f64>() / (sorted.len() as f64)
    }
}

/// Smoothly map a ratio against baseline (1.0 -> 70.0) into [32.0, 99.0] with diminishing returns.
fn ratio_to_score(ratio: f64) -> f64 {
    let r = ratio.max(0.0);
    let raw = 70.0 + 30.0 * (r.max(0.08)).ln();
    raw.clamp(32.0, 99.0)
}

fn blend_weights(blend: RoleBlend) -> [f64; 7] {
    let b = blend.normalized();
    let mut w = [0.0; 7];
    for i in 0..7 {
        w[i] = b.carry * W_CARRY[i]
            + b.tank_frontline * W_TANK[i]
            + b.engage_support * W_ENGAGE[i]
            + b.enchanter_support * W_ENCHANTER[i]
            + b.bruiser * W_BRUISER[i];
    }
    w
}

/// Score one participant inside a full 10-player match context (KIWI / ARAM).
/// Returns None for remakes (<300s).
pub fn score_single_match(
    target: &ParticipantMatchStats,
    all_participants: &[ParticipantMatchStats],
) -> Option<SingleMatchScore> {
    if target.game_duration_sec < 300 || all_participants.is_empty() {
        return None;
    }

    let minutes = (target.game_duration_sec as f64) / 60.0;
    let teammates: Vec<&ParticipantMatchStats> = all_participants
        .iter()
        .filter(|p| p.team_id == target.team_id)
        .collect();

    let team_kills: f64 = teammates.iter().map(|p| p.kills as f64).sum::<f64>().max(1.0);
    let team_turret_dmg: f64 = teammates
        .iter()
        .map(|p| p.damage_to_turrets.max(0.0))
        .sum::<f64>();

    let kp = ((target.kills + target.assists) as f64 / team_kills).clamp(0.0, 1.0);
    let turret_share = if team_turret_dmg > 1.0 {
        (target.damage_to_turrets / team_turret_dmg).clamp(0.0, 1.0)
    } else {
        0.0
    };

    // 1. Full-game trimmed baselines (anti zero-sum squeezing)
    let all_dmg: Vec<f64> = all_participants
        .iter()
        .map(|p| p.damage_to_champions.max(0.0))
        .collect();
    let dmg_trim = trimmed_mean(&all_dmg).max(1500.0 * minutes);

    let all_tank: Vec<f64> = all_participants
        .iter()
        .map(|p| (p.damage_taken + p.damage_self_mitigated).max(0.0))
        .collect();
    let tank_trim = trimmed_mean(&all_tank).max(2000.0 * minutes);

    let all_cc: Vec<f64> = all_participants
        .iter()
        .map(|p| {
            p.time_ccing_others.max(0.0) + 0.5 * p.enemy_champion_immobilizations.unwrap_or(0.0)
        })
        .collect();
    let cc_trim = trimmed_mean(&all_cc).max(12.0);

    // 2. Clamped gold utilization (real q_2400.json proves goldSpent can exceed goldEarned)
    let gold_util = if target.gold_earned > 1.0 {
        (target.gold_spent / target.gold_earned).clamp(0.0, 1.0)
    } else {
        0.85
    };

    // Sub-score 0: Damage + kill/assist conversion (penalizes zero-impact poke padding)
    let dmg_ratio = target.damage_to_champions.max(0.0) / dmg_trim;
    let conversion_mod = (0.85 + 0.30 * kp).clamp(0.85, 1.15);
    let s_dmg = ratio_to_score(dmg_ratio * conversion_mod);

    // Sub-score 1: Effective tankiness (taken + self mitigated)
    let tank_val = (target.damage_taken + target.damage_self_mitigated).max(0.0);
    let s_tank = ratio_to_score(tank_val / tank_trim);

    // Sub-score 2: Crowd control (timeCCingOthers + SGP immobilizations; never totalTimeCrowdControlDealt)
    let cc_val = target.time_ccing_others.max(0.0)
        + 0.5 * target.enemy_champion_immobilizations.unwrap_or(0.0);
    let s_cc = ratio_to_score(cc_val / cc_trim);

    // Sub-score 3: Ally Heal + Shield (only when SGP fields are present; masked out on LCU fallback)
    let has_ally_hs = target.heals_on_teammates.is_some() || target.shielded_on_teammates.is_some();
    let s_ally_hs = if has_ally_hs {
        let hs = target.heals_on_teammates.unwrap_or(0.0).max(0.0)
            + target.shielded_on_teammates.unwrap_or(0.0).max(0.0);
        let hs_baseline = (0.14 * tank_trim).max(2500.0);
        Some(ratio_to_score(hs / hs_baseline))
    } else {
        None
    };

    // Sub-score 4: Kill participation (0.68 -> ~70)
    let s_kp = (70.0 + (kp - 0.68) * 95.0).clamp(32.0, 99.0);

    // Sub-score 5: Survival + ARAM/KIWI economic reset fairness
    let dead_ratio =
        (target.total_time_spent_dead_sec / (target.game_duration_sec as f64)).clamp(0.0, 0.75);
    let kda = ((target.kills + target.assists) as f64) / (target.deaths.max(1) as f64);
    let kda_component = (52.0 + 11.5 * kda.min(8.0).ln_1p()).clamp(40.0, 94.0);
    let dead_penalty = ((dead_ratio - 0.18).max(0.0)) * 55.0;
    let hoard_penalty = if target.deaths <= 3 && gold_util < 0.78 {
        (0.78 - gold_util) * 65.0
    } else {
        0.0
    };
    let s_surv = (kda_component - dead_penalty - hoard_penalty).clamp(32.0, 96.0);

    // Sub-score 6: Turret push contribution
    let s_turret = if team_turret_dmg > 500.0 {
        ratio_to_score(turret_share / 0.20)
    } else {
        70.0
    };

    // 3. Soft-blended weights with masked renormalization when LCU lacks ally heal/shield
    let mut weights = blend_weights(target.role_blend);
    let mut lcu_shield_degraded = false;
    if s_ally_hs.is_none() && weights[3] > 0.01 {
        lcu_shield_degraded = target.data_source == DataSourceKind::LcuDetailFallback;
        weights[3] = 0.0;
    }
    let w_sum: f64 = weights.iter().sum();
    if w_sum > 1e-9 {
        for w in &mut weights {
            *w /= w_sum;
        }
    }

    let subs = [
        s_dmg,
        s_tank,
        s_cc,
        s_ally_hs.unwrap_or(70.0),
        s_kp,
        s_surv,
        s_turret,
    ];

    let perf_score: f64 = weights
        .iter()
        .zip(subs.iter())
        .map(|(w, s)| w * s)
        .sum::<f64>()
        .clamp(25.0, 99.0);

    // Pure core output score (excluding survival/KDA and win/loss) used for Hunzi detection
    let core_indices = [0usize, 1, 2, 3, 6];
    let core_w_sum: f64 = core_indices.iter().map(|&i| weights[i]).sum();
    let core_output_score = if core_w_sum > 1e-9 {
        core_indices
            .iter()
            .map(|&i| (weights[i] / core_w_sum) * subs[i])
            .sum::<f64>()
    } else {
        perf_score
    };

    // Externalized single win/loss adjustment (±3.5)
    let win_adj = if target.win { 3.5 } else { -3.5 };
    let final_score = (perf_score + win_adj).clamp(25.0, 99.5);

    Some(SingleMatchScore {
        performance_score: (perf_score * 10.0).round() / 10.0,
        final_score: (final_score * 10.0).round() / 10.0,
        core_output_score: (core_output_score * 10.0).round() / 10.0,
        kill_participation: kp,
        turret_share,
        gold_utilization: gold_util,
        dominant_role: target.role_blend.dominant_label().to_string(),
        lcu_shield_degraded,
        win: target.win,
    })
}

/// Dispatch to KIWI/ARAM engine (2400/3270/450) vs dedicated Summoner's Rift engine (420/440/classic).
pub fn score_match_for_queue(
    queue_id: i64,
    target: &ParticipantMatchStats,
    all_participants: &[ParticipantMatchStats],
) -> Option<SingleMatchScore> {
    if matches!(queue_id, 2400 | 3270 | 450) {
        score_single_match(target, all_participants)
    } else {
        score_sr_single_match(target, all_participants)
    }
}

fn sr_lane_weights(pos: &str, blend: RoleBlend) -> ([f64; 8], &'static str) {
    // 8 SR dimensions:
    // [0]=Damage & Conversion, [1]=Tankiness, [2]=CC, [3]=Ally Heal+Shield,
    // [4]=Kill Participation, [5]=Survival/KDA (stricter in SR), [6]=CS/min & GPM, [7]=Objectives & Vision
    match pos.trim().to_ascii_uppercase().as_str() {
        "TOP" => ([0.22, 0.18, 0.08, 0.00, 0.14, 0.12, 0.14, 0.12], "上单"),
        "JUNGLE" => ([0.16, 0.12, 0.12, 0.02, 0.22, 0.10, 0.10, 0.16], "打野"),
        "MIDDLE" | "MID" => ([0.28, 0.04, 0.08, 0.02, 0.18, 0.16, 0.16, 0.08], "中单"),
        "BOTTOM" | "BOT" | "ADC" => ([0.30, 0.02, 0.04, 0.00, 0.18, 0.18, 0.20, 0.08], "下路"),
        "UTILITY" | "SUPPORT" => {
            if blend.enchanter_support >= blend.engage_support && blend.enchanter_support >= blend.tank_frontline {
                ([0.05, 0.04, 0.14, 0.26, 0.22, 0.11, 0.00, 0.18], "软辅")
            } else {
                ([0.06, 0.18, 0.24, 0.06, 0.22, 0.06, 0.00, 0.18], "硬辅")
            }
        }
        _ => {
            // Fallback when teamPosition is absent
            let b = blend.normalized();
            if b.enchanter_support > 0.45 {
                ([0.05, 0.04, 0.14, 0.26, 0.22, 0.11, 0.00, 0.18], "软辅")
            } else if b.tank_frontline + b.engage_support > 0.50 {
                ([0.12, 0.22, 0.18, 0.04, 0.20, 0.08, 0.04, 0.12], "前排")
            } else {
                ([0.26, 0.06, 0.08, 0.00, 0.18, 0.15, 0.17, 0.10], "输出位")
            }
        }
    }
}

/// Dedicated Summoner's Rift (Ranked Solo/Flex & Classic) scoring engine:
/// Incorporates CS/min, GPM, Vision/min, Epic Objective & Turret contribution, and stricter SR survival.
pub fn score_sr_single_match(
    target: &ParticipantMatchStats,
    all_participants: &[ParticipantMatchStats],
) -> Option<SingleMatchScore> {
    if target.game_duration_sec < 300 || all_participants.is_empty() {
        return None;
    }

    let minutes = (target.game_duration_sec as f64) / 60.0;
    let teammates: Vec<&ParticipantMatchStats> = all_participants
        .iter()
        .filter(|p| p.team_id == target.team_id)
        .collect();

    let team_kills: f64 = teammates.iter().map(|p| p.kills as f64).sum::<f64>().max(1.0);
    let team_turret_dmg: f64 = teammates
        .iter()
        .map(|p| p.damage_to_turrets.max(0.0))
        .sum::<f64>();
    let team_obj_dmg: f64 = teammates
        .iter()
        .map(|p| (p.damage_to_objectives + p.damage_to_turrets).max(0.0))
        .sum::<f64>();

    let kp = ((target.kills + target.assists) as f64 / team_kills).clamp(0.0, 1.0);
    let turret_share = if team_turret_dmg > 1.0 {
        (target.damage_to_turrets / team_turret_dmg).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let obj_share = if team_obj_dmg > 500.0 {
        ((target.damage_to_objectives + target.damage_to_turrets) / team_obj_dmg).clamp(0.0, 1.0)
    } else {
        0.20
    };

    let all_dmg: Vec<f64> = all_participants.iter().map(|p| p.damage_to_champions.max(0.0)).collect();
    let dmg_trim = trimmed_mean(&all_dmg).max(450.0 * minutes);

    let all_tank: Vec<f64> = all_participants
        .iter()
        .map(|p| (p.damage_taken + p.damage_self_mitigated).max(0.0))
        .collect();
    let tank_trim = trimmed_mean(&all_tank).max(750.0 * minutes);

    let all_cc: Vec<f64> = all_participants
        .iter()
        .map(|p| p.time_ccing_others.max(0.0) + 0.5 * p.enemy_champion_immobilizations.unwrap_or(0.0))
        .collect();
    let cc_trim = trimmed_mean(&all_cc).max(10.0);

    let gold_util = if target.gold_earned > 1.0 {
        (target.gold_spent / target.gold_earned).clamp(0.0, 1.0)
    } else {
        0.85
    };

    let s_dmg = ratio_to_score((target.damage_to_champions.max(0.0) / dmg_trim) * (0.88 + 0.26 * kp).clamp(0.88, 1.14));
    let s_tank = ratio_to_score((target.damage_taken + target.damage_self_mitigated).max(0.0) / tank_trim);
    let cc_val = target.time_ccing_others.max(0.0) + 0.5 * target.enemy_champion_immobilizations.unwrap_or(0.0);
    let s_cc = ratio_to_score(cc_val / cc_trim);

    let has_ally_hs = target.heals_on_teammates.is_some() || target.shielded_on_teammates.is_some();
    let s_ally_hs = if has_ally_hs {
        let hs = target.heals_on_teammates.unwrap_or(0.0).max(0.0)
            + target.shielded_on_teammates.unwrap_or(0.0).max(0.0);
        let hs_baseline = (0.12 * tank_trim).max(1800.0);
        Some(ratio_to_score(hs / hs_baseline))
    } else {
        None
    };

    // SR kill participation centers around 0.55 (laning phase splits kills)
    let s_kp = (70.0 + (kp - 0.55) * 90.0).clamp(32.0, 99.0);

    // SR survival penalizes feeding more strictly than ARAM
    let kda = ((target.kills + target.assists) as f64) / (target.deaths.max(1) as f64);
    let deaths_per_10m = (target.deaths as f64) / (minutes / 10.0).max(0.5);
    let kda_base = (52.0 + 13.0 * kda.min(8.0).ln_1p()).clamp(38.0, 95.0);
    let death_pen = ((deaths_per_10m - 2.2).max(0.0)) * 5.5;
    let s_surv = (kda_base - death_pen).clamp(32.0, 96.0);

    // Farming & Economy (CS/min vs 6.5 baseline + GPM vs 390 baseline)
    let cs_per_min = (target.cs as f64) / minutes.max(1.0);
    let gpm = target.gold_earned.max(0.0) / minutes.max(1.0);
    let cs_score = ratio_to_score(cs_per_min / 6.5);
    let gpm_score = ratio_to_score(gpm / 390.0);
    let s_farm = 0.60 * cs_score + 0.40 * gpm_score;

    // Objectives & Vision (support relies heavily on Vision/min vs 1.5; laners/junglers blend objectives + vision vs 0.85)
    let pos_upper = target.team_position.trim().to_ascii_uppercase();
    let vision_per_min = target.vision_score.max(0.0) / minutes.max(1.0);
    let s_obj_vision = if pos_upper == "UTILITY" || pos_upper == "SUPPORT" {
        0.75 * ratio_to_score(vision_per_min / 1.45) + 0.25 * ratio_to_score(obj_share / 0.12)
    } else if pos_upper == "JUNGLE" {
        0.65 * ratio_to_score(obj_share / 0.32) + 0.35 * ratio_to_score(vision_per_min / 0.90)
    } else {
        0.55 * ratio_to_score(obj_share / 0.22) + 0.45 * ratio_to_score(vision_per_min / 0.80)
    };

    let (mut weights, lane_label) = sr_lane_weights(&target.team_position, target.role_blend);
    let mut lcu_shield_degraded = false;
    if s_ally_hs.is_none() && weights[3] > 0.01 {
        lcu_shield_degraded = target.data_source == DataSourceKind::LcuDetailFallback;
        weights[3] = 0.0;
    }
    let w_sum: f64 = weights.iter().sum();
    if w_sum > 1e-9 {
        for w in &mut weights {
            *w /= w_sum;
        }
    }

    let subs = [
        s_dmg,
        s_tank,
        s_cc,
        s_ally_hs.unwrap_or(70.0),
        s_kp,
        s_surv,
        s_farm,
        s_obj_vision,
    ];
    let perf_score: f64 = weights
        .iter()
        .zip(subs.iter())
        .map(|(w, s)| w * s)
        .sum::<f64>()
        .clamp(25.0, 99.0);

    let core_indices = [0usize, 1, 2, 3, 6, 7];
    let core_w_sum: f64 = core_indices.iter().map(|&i| weights[i]).sum();
    let core_output_score = if core_w_sum > 1e-9 {
        core_indices
            .iter()
            .map(|&i| (weights[i] / core_w_sum) * subs[i])
            .sum::<f64>()
    } else {
        perf_score
    };

    let win_adj = if target.win { 3.5 } else { -3.5 };
    let final_score = (perf_score + win_adj).clamp(25.0, 99.5);

    Some(SingleMatchScore {
        performance_score: (perf_score * 10.0).round() / 10.0,
        final_score: (final_score * 10.0).round() / 10.0,
        core_output_score: (core_output_score * 10.0).round() / 10.0,
        kill_participation: kp,
        turret_share,
        gold_utilization: gold_util,
        dominant_role: lane_label.to_string(),
        lcu_shield_degraded,
        win: target.win,
    })
}

/// Evaluate Flash D/F position stability across recent matches (Flash spellId == 4).
/// Requires minority slot >= 2 games AND >= 15% of flash games to prevent 1/19 misclick false alarms.
pub fn audit_flash_positions(spells: &[(u32, u32)]) -> FlashAudit {
    const FLASH_ID: u32 = 4;
    let mut d = 0u32;
    let mut f = 0u32;
    for &(s1, s2) in spells {
        if s1 == FLASH_ID {
            d += 1;
        } else if s2 == FLASH_ID {
            f += 1;
        }
    }
    let total = d + f;
    let minority = d.min(f);
    let suspicious = total >= 4 && minority >= 2 && (minority as f64) / (total as f64) >= 0.15;
    FlashAudit {
        flash_games: total,
        flash_on_d: d,
        flash_on_f: f,
        suspicious,
    }
}

/// Aggregate up to 20 recent same-mode matches (ordered newest -> oldest) with gentle recency decay,
/// Bayesian shrinkage, and zero-deadzone 3-layer classification (NGA Score).
pub fn aggregate_player_score(
    matches: &[SingleMatchScore],
    flash_spells: &[(u32, u32)],
) -> AggregatedPlayerEval {
    let window = &matches[..matches.len().min(20)];
    let n = window.len();
    let flash_audit = audit_flash_positions(flash_spells);
    let lcu_degraded_games = window.iter().filter(|m| m.lcu_shield_degraded).count();

    if n < 5 {
        return AggregatedPlayerEval {
            sample_count: n,
            shrunk_score: None,
            raw_weighted_score: None,
            shrunk_win_rate: None,
            main_tier: MainTier::InsufficientSample,
            win_contrast_suffix: None,
            is_hunzi: false,
            low_confidence: true,
            lcu_degraded_games,
            flash_audit,
        };
    }

    let mut w_sum = 0.0;
    let mut score_sum = 0.0;
    let mut win_sum = 0.0;
    let mut kp_sum = 0.0;
    let mut core_sum = 0.0;
    let mut turret_sum = 0.0;

    for (idx, m) in window.iter().enumerate() {
        let w = 0.97_f64.powi(idx as i32);
        w_sum += w;
        score_sum += w * m.final_score;
        win_sum += w * if m.win { 1.0 } else { 0.0 };
        kp_sum += w * m.kill_participation;
        core_sum += w * m.core_output_score;
        turret_sum += w * m.turret_share;
    }

    let raw_score = score_sum / w_sum;
    let shrunk_score = (score_sum + 3.0 * 70.0) / (w_sum + 3.0);
    let shrunk_wr = (win_sum + 4.0 * 0.50) / (w_sum + 4.0);
    let avg_kp = kp_sum / w_sum;
    let avg_core = core_sum / w_sum;
    let avg_turret = turret_sum / w_sum;

    // Layer 1: Zero-deadzone main tier purely by shrunk_score
    let main_tier = if shrunk_score >= 79.0 {
        MainTier::TopHorse
    } else if shrunk_score >= 64.0 {
        MainTier::MidHorse
    } else {
        MainTier::LowHorse
    };

    // Layer 2: Win-rate contrast suffix
    let win_contrast_suffix = match main_tier {
        MainTier::TopHorse if shrunk_wr < 0.48 => Some("尽力局".to_string()),
        MainTier::MidHorse if shrunk_wr < 0.42 => Some("逆风苦撑".to_string()),
        MainTier::LowHorse if shrunk_wr >= 0.56 => Some("顺风躺赢".to_string()),
        _ => None,
    };

    // Layer 3: Hunzi badge (strict n >= 8 guard + low KP + low pure core output + low turret push)
    let is_hunzi = n >= 8 && avg_kp < 0.55 && avg_core < 58.0 && avg_turret < 0.10;

    AggregatedPlayerEval {
        sample_count: n,
        shrunk_score: Some((shrunk_score * 10.0).round() / 10.0),
        raw_weighted_score: Some((raw_score * 10.0).round() / 10.0),
        shrunk_win_rate: Some((shrunk_wr * 1000.0).round() / 1000.0),
        main_tier,
        win_contrast_suffix,
        is_hunzi,
        low_confidence: n < 10,
        lcu_degraded_games,
        flash_audit,
    }
}

/// Calibrated party-carry check comparing player against mean of OTHER party members (excluding self)
/// with party-size-calibrated lead thresholds.
pub fn is_party_boss(
    self_shrunk_score: f64,
    other_party_scores: &[f64],
    shared_matches: usize,
) -> bool {
    let party_size = other_party_scores.len() + 1;
    if party_size < 2 || shared_matches < 3 || self_shrunk_score < 79.0 {
        return false;
    }
    let others_max = other_party_scores
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    if self_shrunk_score <= others_max {
        return false;
    }
    let others_mean =
        other_party_scores.iter().sum::<f64>() / (other_party_scores.len() as f64);
    let required_lead = match party_size {
        2 => 9.0,
        3 => 9.5,
        _ => 10.5,
    };
    (self_shrunk_score - others_mean) >= required_lead
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn mk_player(
        puuid: &str,
        team_id: u32,
        win: bool,
        k: u32,
        d: u32,
        a: u32,
        dmg: f64,
        taken: f64,
        mit: f64,
        cc: f64,
        imm: Option<f64>,
        heal_ally: Option<f64>,
        shield_ally: Option<f64>,
        role: RoleBlend,
        src: DataSourceKind,
    ) -> ParticipantMatchStats {
        ParticipantMatchStats {
            puuid: puuid.to_string(),
            team_id,
            win,
            game_duration_sec: 1394,
            kills: k,
            deaths: d,
            assists: a,
            damage_to_champions: dmg,
            damage_taken: taken,
            damage_self_mitigated: mit,
            damage_to_turrets: 1200.0,
            time_ccing_others: cc,
            enemy_champion_immobilizations: imm,
            heals_on_teammates: heal_ally,
            shielded_on_teammates: shield_ally,
            gold_earned: 22431.0,
            gold_spent: 22900.0,
            total_time_spent_dead_sec: (d as f64) * 18.0,
            spell1_id: 32,
            spell2_id: 4,
            role_blend: role,
            data_source: src,
            cs: 160,
            vision_score: 22.0,
            damage_to_objectives: 6500.0,
            team_position: String::new(),
        }
    }

    #[test]
    fn support_low_damage_still_scores_high_and_gold_util_clamps() {
        let carry_role = RoleBlend { carry: 1.0, tank_frontline: 0.0, engage_support: 0.0, enchanter_support: 0.0, bruiser: 0.0 };
        let sup_role = RoleBlend { carry: 0.0, tank_frontline: 0.0, engage_support: 0.2, enchanter_support: 0.8, bruiser: 0.0 };
        let tank_role = RoleBlend { carry: 0.0, tank_frontline: 0.8, engage_support: 0.2, enchanter_support: 0.0, bruiser: 0.0 };

        let morgana = mk_player("morg", 100, true, 7, 10, 58, 22000.0, 45000.0, 28000.0, 58.0, Some(33.0), Some(1200.0), Some(14000.0), sup_role, DataSourceKind::SgpFull);
        let match_players = vec![
            morgana.clone(),
            mk_player("cait", 100, true, 27, 14, 20, 52000.0, 38000.0, 15000.0, 20.0, Some(10.0), Some(0.0), Some(0.0), carry_role, DataSourceKind::SgpFull),
            mk_player("olaf", 100, true, 23, 15, 35, 70000.0, 96000.0, 136000.0, 19.0, Some(0.0), Some(0.0), Some(0.0), tank_role, DataSourceKind::SgpFull),
            mk_player("ksante", 100, true, 7, 14, 32, 25000.0, 82000.0, 127000.0, 22.0, Some(53.0), Some(0.0), Some(1100.0), tank_role, DataSourceKind::SgpFull),
            mk_player("aurora", 100, true, 23, 15, 44, 92000.0, 60000.0, 17000.0, 14.0, Some(0.0), Some(0.0), Some(0.0), carry_role, DataSourceKind::SgpFull),
            mk_player("e1", 200, false, 20, 18, 35, 65000.0, 55000.0, 25000.0, 20.0, Some(5.0), Some(0.0), Some(0.0), carry_role, DataSourceKind::SgpFull),
            mk_player("e2", 200, false, 15, 17, 40, 45000.0, 52000.0, 22000.0, 30.0, Some(18.0), Some(500.0), Some(4000.0), sup_role, DataSourceKind::SgpFull),
            mk_player("e3", 200, false, 18, 17, 30, 50000.0, 72000.0, 55000.0, 26.0, Some(14.0), Some(0.0), Some(0.0), tank_role, DataSourceKind::SgpFull),
            mk_player("e4", 200, false, 14, 18, 28, 42000.0, 60000.0, 40000.0, 22.0, Some(10.0), Some(0.0), Some(0.0), carry_role, DataSourceKind::SgpFull),
            mk_player("e5", 200, false, 14, 17, 32, 48000.0, 50000.0, 20000.0, 18.0, Some(6.0), Some(0.0), Some(0.0), carry_role, DataSourceKind::SgpFull),
        ];

        let sgp_eval = score_single_match(&morgana, &match_players).expect("valid match");
        assert!(sgp_eval.final_score >= 78.0, "High-impact low-damage support should score >= 78, got {}", sgp_eval.final_score);
        assert!((sgp_eval.gold_utilization - 1.0).abs() < 1e-6, "goldSpent > goldEarned must clamp to 1.0");
        assert!(!sgp_eval.lcu_shield_degraded);

        let mut morg_lcu = morgana.clone();
        morg_lcu.heals_on_teammates = None;
        morg_lcu.shielded_on_teammates = None;
        morg_lcu.enemy_champion_immobilizations = None;
        morg_lcu.data_source = DataSourceKind::LcuDetailFallback;
        let lcu_eval = score_single_match(&morg_lcu, &match_players).expect("valid lcu match");
        assert!(lcu_eval.lcu_shield_degraded);
        assert!(lcu_eval.final_score >= 74.0, "LCU masked renormalization must keep support fair, got {}", lcu_eval.final_score);
    }

    #[test]
    fn remake_is_filtered_and_zero_deadzone_tiers_work() {
        let m = SingleMatchScore {
            performance_score: 84.0,
            final_score: 80.5,
            core_output_score: 82.0,
            kill_participation: 0.76,
            turret_share: 0.22,
            gold_utilization: 0.94,
            dominant_role: "输出位".to_string(),
            lcu_shield_degraded: false,
            win: false,
        };
        let small = aggregate_player_score(&vec![m.clone(); 4], &[]);
        assert_eq!(small.main_tier, MainTier::InsufficientSample);
        assert!(small.shrunk_score.is_none());

        let mut ten = vec![m; 10];
        for item in &mut ten {
            item.final_score = 84.0;
            item.win = false;
        }
        let eval = aggregate_player_score(&ten, &[]);
        assert_eq!(eval.main_tier, MainTier::TopHorse);
        assert_eq!(eval.win_contrast_suffix.as_deref(), Some("尽力局"));
        assert!(!eval.is_hunzi);
    }

    #[test]
    fn flash_misclick_1_of_19_is_not_suspicious_but_3_of_10_is() {
        let mut misclick = vec![(32, 4); 19];
        misclick.push((4, 32));
        let a1 = audit_flash_positions(&misclick);
        assert!(!a1.suspicious, "1/20 single misclick should not trigger flash-swap alert");

        let mut swapped = vec![(32, 4); 7];
        swapped.extend(vec![(4, 32); 3]);
        let a2 = audit_flash_positions(&swapped);
        assert!(a2.suspicious, "3/10 D/F split should trigger flash-swap alert");
    }

    #[test]
    fn party_boss_calibrates_by_party_size() {
        assert!(is_party_boss(86.0, &[76.0], 4));
        assert!(!is_party_boss(86.0, &[78.0], 4));
        assert!(!is_party_boss(88.0, &[78.0, 78.0, 78.0], 4));
        assert!(is_party_boss(89.0, &[78.0, 78.0, 78.0], 4));
    }

    #[test]
    fn aggregate_truncates_consistently_to_latest_20_matches() {
        let m = SingleMatchScore {
            performance_score: 75.0,
            final_score: 75.0,
            core_output_score: 75.0,
            kill_participation: 0.70,
            turret_share: 0.20,
            gold_utilization: 0.90,
            dominant_role: "输出位".to_string(),
            lcu_shield_degraded: true,
            win: true,
        };
        let eval = aggregate_player_score(&vec![m; 25], &[]);
        assert_eq!(eval.sample_count, 20);
        assert_eq!(eval.lcu_degraded_games, 20);
        assert!(!eval.low_confidence);
    }

    #[test]
    fn sr_engine_rewards_high_vision_support_without_cs() {
        let sup_role = RoleBlend { carry: 0.0, tank_frontline: 0.0, engage_support: 0.15, enchanter_support: 0.85, bruiser: 0.0 };
        let carry_role = RoleBlend { carry: 1.0, tank_frontline: 0.0, engage_support: 0.0, enchanter_support: 0.0, bruiser: 0.0 };

        let mut lulu = mk_player("lulu", 100, true, 1, 2, 22, 9500.0, 12000.0, 9000.0, 26.0, Some(12.0), Some(3800.0), Some(11000.0), sup_role, DataSourceKind::SgpFull);
        lulu.game_duration_sec = 1800; // 30m
        lulu.cs = 18; // Support has near-zero CS
        lulu.vision_score = 72.0; // 2.4 vision/min
        lulu.team_position = "UTILITY".to_string();

        let mut adc = mk_player("adc", 100, true, 12, 3, 10, 38000.0, 15000.0, 7000.0, 8.0, Some(2.0), Some(0.0), Some(0.0), carry_role, DataSourceKind::SgpFull);
        adc.game_duration_sec = 1800;
        adc.cs = 255; // 8.5 cs/min
        adc.vision_score = 26.0;
        adc.damage_to_objectives = 14000.0;
        adc.team_position = "BOTTOM".to_string();

        let mut e1 = adc.clone();
        e1.puuid = "e1".to_string();
        e1.team_id = 200;
        e1.win = false;
        e1.kills = 4;
        e1.deaths = 7;
        e1.assists = 4;
        e1.cs = 175;
        let players = vec![lulu.clone(), adc.clone(), e1.clone(), e1.clone()];

        let sup_score = score_match_for_queue(420, &lulu, &players).unwrap();
        let adc_score = score_match_for_queue(420, &adc, &players).unwrap();
        assert_eq!(sup_score.dominant_role, "软辅");
        assert_eq!(adc_score.dominant_role, "下路");
        assert!(sup_score.final_score >= 80.0, "High-vision/shield SR support should score >= 80, got {}", sup_score.final_score);
        assert!(adc_score.final_score >= 82.0, "High-CS/dmg SR ADC should score >= 82, got {}", adc_score.final_score);
    }
}
