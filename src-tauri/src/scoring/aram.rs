//! Independent ARAM / Hex-ARAM (KIWI 2400/3270 & Classic ARAM 450) Scoring Engine v3.
//!
//! Completely decoupled from Summoner's Rift:
//! - Ignores CS and Vision; focuses on ARAM/KIWI teamfight conversion, per-death efficiency,
//!   tactical reset discipline, objective push, and ally protection.
//! - Uses `AramQueueProfile` to differentiate KIWI (20% trimmed mean against prismatic augment outliers,
//!   70% item weight cap, 0.28 dead-time floor) vs Classic ARAM 450 (10% trimmed mean, 60% item cap, 0.24 floor).
//! - Rebuilds 5 ARAM-exclusive soft archetypes (Carry / Assassin / Bruiser / Frontline / Enchanter)
//!   with role-expectation baseline calibration to eliminate tank/enchanter minority inflation.
//! - Protects high-impact tactical resets and restricts anti-hoarding strictly to passive gold hoarders.
//! - Outputs pure performance score on OP.GG 0.0–10.0 scale (center 7.00) plus light ±0.15 display win tilt.

use crate::scoring::{
    compute_match_grade, trimmed_mean_k, DataSourceKind, ParticipantMatchStats, SingleMatchScore,
    ENCHANTER_ITEM_BASES, MAGE_OFFENSE_DEF_BASES,
};
use crate::sources::ddragon::DDragonCatalog;

const GOLDEN_SPATULA_BASE: u32 = 4403;
const AP_BRUISER_HYBRID_BASES: &[u32] = &[6657, 3027, 4633];
const PURE_TANK_ENGAGE_BASES: &[u32] = &[3084, 3050, 2524, 3083, 2502, 2504, 3068, 3075, 3110, 3143];

#[derive(Debug, Clone, Copy)]
pub struct AramQueueProfile {
    pub trim_k: usize,
    pub k_scale: f64,
    pub max_item_weight: f64,
    pub dead_floor: f64,
    pub carry_turret_w: f64,
}

impl AramQueueProfile {
    pub fn for_queue(queue_id: i64) -> Self {
        if queue_id == 450 {
            Self {
                trim_k: 1,
                k_scale: 1.10,
                max_item_weight: 0.60,
                dead_floor: 0.24,
                carry_turret_w: 0.09,
            }
        } else {
            // KIWI / Hex-ARAM (2400 / 3270)
            Self {
                trim_k: 2,
                k_scale: 1.00,
                max_item_weight: 0.70,
                dead_floor: 0.28,
                carry_turret_w: 0.07,
            }
        }
    }
}

/// 5 ARAM-exclusive soft archetypes summing to 1.0:
/// [0]=输出位 (Carry), [1]=刺客收割 (Assassin), [2]=战士半肉 (Bruiser),
/// [3]=前排开团 (Frontline Tank/Engage), [4]=软辅功能 (Enchanter)
#[derive(Debug, Clone, Copy)]
struct AramBlend([f64; 5]);

impl AramBlend {
    fn normalized(mut self) -> Self {
        let sum: f64 = self.0.iter().map(|v| v.max(0.0)).sum();
        if sum <= 1e-9 {
            return Self([0.2, 0.2, 0.2, 0.2, 0.2]);
        }
        for v in &mut self.0 {
            *v = v.max(0.0) / sum;
        }
        self
    }

    fn dominant_label(self) -> &'static str {
        const LABELS: [&str; 5] = ["输出位", "刺客收割", "战士半肉", "前排开团", "软辅功能"];
        self.0
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| LABELS[i])
            .unwrap_or("综合位")
    }
}

fn aram_prior_from_tags(tags: &[String]) -> AramBlend {
    if tags.is_empty() {
        return AramBlend([0.40, 0.15, 0.20, 0.15, 0.10]);
    }
    let weights: &[f64] = if tags.len() == 1 { &[1.0] } else { &[0.68, 0.32] };
    let has_tank = tags.iter().any(|t| t == "Tank");
    let has_assn = tags.iter().any(|t| t == "Assassin");
    let mut acc = [0.0; 5];

    for (tag, &w) in tags.iter().zip(weights.iter()) {
        let v = match tag.as_str() {
            "Marksman" => [0.92, 0.04, 0.04, 0.00, 0.00],
            "Mage" => [0.82, 0.06, 0.02, 0.02, 0.08],
            "Assassin" => [0.12, 0.78, 0.10, 0.00, 0.00],
            "Fighter" => {
                if has_assn {
                    [0.10, 0.45, 0.38, 0.07, 0.00]
                } else {
                    [0.10, 0.15, 0.58, 0.17, 0.00]
                }
            }
            "Tank" => [0.02, 0.00, 0.12, 0.86, 0.00],
            "Support" => {
                if has_tank {
                    [0.02, 0.00, 0.04, 0.86, 0.08]
                } else if has_assn {
                    [0.12, 0.76, 0.06, 0.06, 0.00]
                } else {
                    [0.14, 0.00, 0.00, 0.08, 0.78]
                }
            }
            _ => [0.35, 0.15, 0.20, 0.20, 0.10],
        };
        for i in 0..5 {
            acc[i] += w * v[i];
        }
    }
    AramBlend(acc).normalized()
}

/// Infer ARAM soft archetype from champion prior + repaired item profile + scale-invariant telemetry check.
fn infer_aram_blend(
    p: &ParticipantMatchStats,
    catalog: &DDragonCatalog,
    profile: AramQueueProfile,
    m_tank: f64,
) -> AramBlend {
    let prior = catalog
        .champions
        .get(&p.champion_id)
        .map(|c| aram_prior_from_tags(&c.tags))
        .unwrap_or(AramBlend([0.40, 0.15, 0.20, 0.15, 0.10]));

    // Offensive affinity split between Carry (0) and Assassin (1) so AP Malphite turns Carry
    // while AP Katarina / On-hit Yi stay Assassin.
    let off_sum = prior.0[0] + prior.0[1];
    let assn_affinity = if off_sum <= 0.15 {
        0.05
    } else {
        (prior.0[1] / off_sum).clamp(0.0, 0.85)
    };

    let mut item_vec = [0.0; 5];
    let mut completed = 0usize;

    for &raw_id in &p.items[0..6] {
        if raw_id == 0 {
            continue;
        }
        let base = raw_id % 10_000;
        if base == GOLDEN_SPATULA_BASE {
            continue;
        }
        if ENCHANTER_ITEM_BASES.contains(&base) {
            completed += 1;
            item_vec[4] += 1.25;
            continue;
        }
        if MAGE_OFFENSE_DEF_BASES.contains(&base) {
            completed += 1;
            item_vec[0] += 0.92 * (1.0 - assn_affinity);
            item_vec[1] += 0.92 * assn_affinity;
            item_vec[2] += 0.08;
            continue;
        }
        if AP_BRUISER_HYBRID_BASES.contains(&base) {
            completed += 1;
            item_vec[0] += 0.65 * (1.0 - assn_affinity);
            item_vec[1] += 0.65 * assn_affinity;
            item_vec[2] += 0.35;
            continue;
        }
        if PURE_TANK_ENGAGE_BASES.contains(&base) {
            completed += 1;
            item_vec[3] += 0.90;
            item_vec[2] += 0.10;
            continue;
        }

        let Some(item) = catalog.items.get(&raw_id).or_else(|| catalog.items.get(&base)) else {
            continue;
        };
        if item.gold_total < 1800 || item.tags.iter().any(|t| t == "Boots") {
            continue;
        }
        completed += 1;

        let is_off_ad = item.ad >= 30.0 || item.crit > 0.0 || item.attack_speed >= 0.20;
        let is_off_ap = item.ap >= 50.0;
        let is_def = item.armor >= 30.0 || item.mr >= 30.0 || item.hp >= 350.0;

        if item.heal_shield_power > 0.0 {
            item_vec[4] += 1.25;
        } else if is_def && (item.ad >= 25.0 || item.ap >= 45.0) {
            item_vec[2] += 0.82;
            item_vec[3] += 0.18;
        } else if is_def {
            item_vec[3] += 0.90;
            item_vec[2] += 0.10;
        } else if is_off_ad || is_off_ap {
            item_vec[0] += 1.10 * (1.0 - assn_affinity);
            item_vec[1] += 1.10 * assn_affinity;
        } else {
            item_vec[2] += 0.50;
            item_vec[3] += 0.50;
        }
    }

    let mut blend = if completed == 0 {
        prior
    } else {
        let ib = AramBlend(item_vec).normalized();
        let iw = (0.28 + 0.12 * completed as f64).min(profile.max_item_weight);
        let pw = 1.0 - iw;
        let mut mixed = [0.0; 5];
        for (i, slot) in mixed.iter_mut().enumerate() {
            *slot = pw * prior.0[i] + iw * ib.0[i];
        }
        AramBlend(mixed).normalized()
    };

    // Scale-invariant telemetry sanity check (immune to Winner's Curse)
    if p.data_source == DataSourceKind::SgpFull {
        let hs = p.heals_on_teammates.unwrap_or(0.0).max(0.0)
            + p.shielded_on_teammates.unwrap_or(0.0).max(0.0);
        let hs_ratio = hs / m_tank.max(1.0);
        if blend.0[4] > 0.15 && hs_ratio < 0.04 {
            let strip = blend.0[4] * 0.75;
            blend.0[4] -= strip;
            // Redirect stripped fake-enchanter weight to Carry or Frontline based on remaining profile
            if blend.0[3] >= blend.0[0] {
                blend.0[3] += strip;
            } else {
                blend.0[0] += strip;
            }
        } else if hs_ratio >= 0.16 {
            let boost = ((hs_ratio - 0.16) * 1.2).min(0.25);
            blend.0[4] += boost;
        }
    }

    // High damage mitigation ratio (>56%) identifies true resist/tank builds or tank augments
    let taken = p.damage_taken.max(0.0);
    let mit = p.damage_self_mitigated.max(0.0);
    if taken > 5000.0 {
        let mit_share = mit / (taken + mit).max(1.0);
        if mit_share > 0.56 {
            let boost = ((mit_share - 0.56) * 1.1).min(0.18);
            blend.0[3] += boost;
        }
    }

    blend.normalized()
}

/// Smooth bounded log-ratio mapping centered at ratio=1.0 -> 70.0.
fn phi_aram(ratio: f64, k: f64, floor_r: f64, span: f64) -> f64 {
    let r = ratio.max(floor_r);
    let delta = (k * r.ln()).clamp(-span, span);
    (70.0 + delta).clamp(28.0, 98.5)
}

/// Role-expectation calibration table derived from 487 real KIWI matches (4,870 player-games):
/// Columns: [Carry, Assassin, Bruiser, Frontline, Enchanter]
const MU_DMG: [f64; 5] = [1.05, 0.98, 0.96, 0.80, 0.48];
const MU_TANK: [f64; 5] = [0.78, 1.02, 1.46, 2.22, 0.76];
const MU_CC: [f64; 5] = [0.85, 0.48, 1.05, 1.80, 1.35];
const MU_KP: [f64; 5] = [0.66, 0.62, 0.65, 0.70, 0.83];
const MU_KDA: [f64; 5] = [2.35, 1.95, 1.95, 2.15, 3.55];
const MU_TUR: [f64; 5] = [0.22, 0.15, 0.18, 0.12, 0.12];

/// 7 ARAM sub-score weights per archetype:
/// [0]=Damage, [1]=Tankiness, [2]=CC, [3]=AllyHS, [4]=KP, [5]=Surv/Discipline, [6]=Push
fn aram_role_weights(profile: AramQueueProfile) -> [[f64; 7]; 5] {
    let ct = profile.carry_turret_w;
    let cd = 0.36 - (ct - 0.07);
    [
        [cd, 0.04, 0.05, 0.00, 0.20, 0.28, ct],       // 输出位
        [0.33, 0.06, 0.03, 0.00, 0.22, 0.33, 0.03],   // 刺客收割
        [0.25, 0.25, 0.09, 0.00, 0.18, 0.19, 0.04],   // 战士半肉
        [0.10, 0.34, 0.21, 0.02, 0.19, 0.12, 0.02],   // 前排开团
        [0.06, 0.04, 0.14, 0.34, 0.22, 0.18, 0.02],   // 软辅功能
    ]
}

fn dot5(a: [f64; 5], b: [f64; 5]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3] + a[4] * b[4]
}

/// Score all participants of a KIWI (2400/3270) or Classic ARAM (450) match using ARAM Engine v3.
pub fn score_aram_match(
    queue_id: i64,
    all_participants: &[ParticipantMatchStats],
    catalog: &DDragonCatalog,
) -> Vec<Option<SingleMatchScore>> {
    if all_participants.is_empty() || all_participants[0].game_duration_sec < 300 {
        return vec![None; all_participants.len()];
    }

    let profile = AramQueueProfile::for_queue(queue_id);
    let n = all_participants.len();
    let minutes = (all_participants[0].game_duration_sec as f64 / 60.0).max(5.0);
    let dur_sec = (all_participants[0].game_duration_sec as f64).max(300.0);

    // Match-wide robust 20% (KIWI) or 10% (Classic ARAM) trimmed baselines
    let m_dmg = trimmed_mean_k(
        &all_participants.iter().map(|p| p.damage_to_champions.max(0.0)).collect::<Vec<_>>(),
        profile.trim_k,
    )
    .max(1200.0 * minutes);
    let m_dpd = trimmed_mean_k(
        &all_participants
            .iter()
            .map(|p| p.damage_to_champions.max(0.0) / (p.deaths.max(1) as f64))
            .collect::<Vec<_>>(),
        profile.trim_k,
    )
    .max(1200.0);

    let eff_tank_of = |p: &ParticipantMatchStats| {
        (p.damage_taken.max(0.0) + 1.15 * p.damage_self_mitigated.max(0.0)).max(0.0)
    };
    let m_tank = trimmed_mean_k(
        &all_participants.iter().map(eff_tank_of).collect::<Vec<_>>(),
        profile.trim_k,
    )
    .max(1800.0 * minutes);
    let m_tpd = trimmed_mean_k(
        &all_participants
            .iter()
            .map(|p| eff_tank_of(p) / (p.deaths.max(1) as f64))
            .collect::<Vec<_>>(),
        profile.trim_k,
    )
    .max(1800.0);

    let cc_of = |p: &ParticipantMatchStats| {
        p.time_ccing_others.max(0.0) + 0.5 * p.enemy_champion_immobilizations.unwrap_or(0.0)
    };
    let m_cc = trimmed_mean_k(
        &all_participants.iter().map(cc_of).collect::<Vec<_>>(),
        profile.trim_k,
    )
    .max(10.0);

    let m_dead = trimmed_mean_k(
        &all_participants
            .iter()
            .map(|p| (p.total_time_spent_dead_sec.max(0.0) / dur_sec).clamp(0.0, 1.0))
            .collect::<Vec<_>>(),
        profile.trim_k,
    );
    let avg_deaths_match = (all_participants.iter().map(|p| p.deaths as f64).sum::<f64>()
        / (n as f64))
        .max(2.0);
    let all_kills: f64 = all_participants.iter().map(|p| p.kills as f64).sum::<f64>().max(2.0);

    let mut team_kills = [0.0f64; 2];
    let mut team_turret = [0.0f64; 2];
    for p in all_participants {
        let ti = if p.team_id == 100 { 0 } else { 1 };
        team_kills[ti] += p.kills as f64;
        team_turret[ti] += p.damage_to_turrets.max(0.0);
    }

    let role_w_table = aram_role_weights(profile);
    let kq = profile.k_scale;
    let mut out = Vec::with_capacity(n);

    for p in all_participants {
        let ti = if p.team_id == 100 { 0 } else { 1 };
        let tk = team_kills[ti].max(1.0);
        let blend = infer_aram_blend(p, catalog, profile, m_tank);
        let b = blend.0;

        let mu_dmg = dot5(b, MU_DMG);
        let mu_tank = dot5(b, MU_TANK);
        let mu_cc = dot5(b, MU_CC);
        let mu_kp = dot5(b, MU_KP);
        let mu_kda = dot5(b, MU_KDA);
        let mu_tur = dot5(b, MU_TUR);

        let kp = ((p.kills + p.assists) as f64 / tk).clamp(0.0, 1.0);
        let ks = (p.kills as f64 / tk).clamp(0.0, 1.0);
        // Single-target finisher KP compensation for carries/assassins
        let kp_eff = (kp + (b[0] + 1.3 * b[1]) * (ks - 0.22).max(0.0) * 0.40).clamp(0.0, 1.0);

        let turret_share = if team_turret[ti] > 1.0 {
            (p.damage_to_turrets.max(0.0) / team_turret[ti]).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let gold_util = if p.gold_earned > 1.0 {
            (p.gold_spent / p.gold_earned).clamp(0.0, 1.0)
        } else {
            0.90
        };
        let unspent_gold = (p.gold_earned - p.gold_spent).max(0.0);

        // 1. Effective Damage & Conversion (68% total + 32% per-death + KP conversion)
        let dmg = p.damage_to_champions.max(0.0);
        let dpd = dmg / (p.deaths.max(1) as f64);
        let e_dmg = (dmg / m_dmg).powf(0.68)
            * (dpd / m_dpd).powf(0.32)
            * (0.86 + 0.16 * (kp_eff / mu_kp)).clamp(0.86, 1.12);
        let s_dmg = phi_aram(e_dmg / mu_dmg, 28.0 * kq, 0.18, 30.0);

        // 2. Effective Tankiness (55% total + 45% per-death; 1.15x mitigation weight)
        let t_val = eff_tank_of(p);
        let tpd = t_val / (p.deaths.max(1) as f64);
        let e_tank = (t_val / m_tank).powf(0.55) * (tpd / m_tpd).powf(0.45);
        let s_tank = phi_aram(e_tank / mu_tank, 25.0 * kq, 0.20, 30.0);

        // 3. Crowd Control
        let s_cc = phi_aram((cc_of(p) / m_cc) / mu_cc, 18.0 * kq, 0.22, 28.0);

        // 4. Ally Heal + Shield (SGP only; masked renormalization on LCU fallback)
        let has_ally_hs = p.heals_on_teammates.is_some() || p.shielded_on_teammates.is_some();
        let s_hs = if has_ally_hs {
            let hs = p.heals_on_teammates.unwrap_or(0.0).max(0.0)
                + p.shielded_on_teammates.unwrap_or(0.0).max(0.0);
            let b_hs = (0.275 * m_tank).max(3600.0);
            Some(phi_aram(hs / b_hs, 25.0 * kq, 0.18, 30.0))
        } else {
            None
        };

        // 5. Kill Participation & Fight Activity
        let r_act = (((p.kills + p.assists) as f64) / ((all_kills * 0.5 * mu_kp).max(1.0)))
            .clamp(0.35, 2.2);
        let s_kp = (70.0 + 82.0 * (kp_eff - mu_kp) + 8.5 * r_act.ln()).clamp(36.0, 97.0);

        // 7. Objective Push (softened floor [54, 92] so melee/enchanter aren't nuked for low turret hit)
        let s_push = if team_turret[ti] >= 1500.0 {
            phi_aram(turret_share / mu_tur, 14.0, 0.30, 20.0).clamp(54.0, 92.0)
        } else {
            70.0
        };

        // Blend archetype weights + LCU masked renormalization
        let mut weights = [0.0; 7];
        for j in 0..7 {
            for r in 0..5 {
                weights[j] += b[r] * role_w_table[r][j];
            }
        }
        let mut lcu_shield_degraded = false;
        if s_hs.is_none() {
            if weights[3] > 0.05 {
                lcu_shield_degraded = p.data_source == DataSourceKind::LcuDetailFallback;
            }
            weights[3] = 0.0;
        }
        let w_sum: f64 = weights.iter().sum();
        if w_sum > 1e-9 {
            for w in &mut weights {
                *w /= w_sum;
            }
        }

        // Core output score (excluding survival/KDA) used for tactical-reset exemption & hunzi guard
        let core_subs = [s_dmg, s_tank, s_cc, s_hs.unwrap_or(70.0), s_push];
        let core_ws = [weights[0], weights[1], weights[2], weights[3], weights[6]];
        let core_w_sum: f64 = core_ws.iter().sum();
        let core_100 = if core_w_sum > 1e-9 {
            core_ws
                .iter()
                .zip(core_subs.iter())
                .map(|(w, s)| (w / core_w_sum) * s)
                .sum::<f64>()
        } else {
            70.0
        };

        // 6. Combat Efficiency, Tactical Reset Exemption & Precise Anti-Hoarding (S_surv)
        let k_eff = (p.kills as f64 + 0.60 * p.assists as f64) / ((p.deaths as f64) + 0.5);
        let s_kda = phi_aram(k_eff / mu_kda, 25.0 * kq, 0.20, 30.0);

        let dead_ratio = (p.total_time_spent_dead_sec.max(0.0) / dur_sec).clamp(0.0, 1.0);
        let delta_dead = (dead_ratio - profile.dead_floor.max(m_dead + 0.03)).max(0.0);
        let reset_mult = if core_100 >= 71.0 && kp_eff >= mu_kp - 0.02 {
            0.30 // High-output tactical reset / engage exemption
        } else if core_100 >= 66.0 && kp_eff >= mu_kp - 0.06 {
            0.65
        } else {
            1.00
        };
        let dead_pen = (50.0 * delta_dead * reset_mult).min(24.0);

        // Precise anti-hoarding: ONLY penalize passive KDA hoarders (never winning pushers!)
        let deaths_per_min = (p.deaths as f64) / minutes;
        let hoard_pen = if deaths_per_min < 0.32
            && gold_util < 0.76
            && unspent_gold >= 3200.0
            && (core_100 < 68.0 || kp_eff < mu_kp - 0.05)
        {
            (45.0 * (0.76 - gold_util) + (unspent_gold - 3200.0) / 800.0).clamp(0.0, 14.0)
        } else {
            0.0
        };
        let s_surv = (s_kda - dead_pen - hoard_pen).clamp(34.0, 97.0);

        let subs = [
            s_dmg,
            s_tank,
            s_cc,
            s_hs.unwrap_or(70.0),
            s_kp,
            s_surv,
            s_push,
        ];
        let perf_raw: f64 = weights.iter().zip(subs.iter()).map(|(w, s)| w * s).sum();
        // Recenter & expand dispersion to target μ=7.00, σ≈1.00 (aligned with WITHIN_SIGMA & 5-tier cutpoints)
        let perf_100 = (70.0 + 1.28 * (perf_raw - 70.20)).clamp(28.0, 98.5);

        // Pure performance score on OP.GG 0.0–10.0 scale (used for aggregation & MVP/SVP)
        let perf_10 = ((perf_100 / 10.0) * 100.0).round() / 100.0;
        let core_10 = ((core_100 / 10.0) * 100.0).round() / 100.0;
        // Light ±0.15 display win tilt ONLY on single-match display score
        let win_tilt = if p.win { 0.15 } else { -0.15 };
        let final_10 = (((perf_100 / 10.0) + win_tilt).clamp(2.5, 10.0) * 10.0).round() / 10.0;

        out.push(Some(SingleMatchScore {
            performance_score: perf_10,
            final_score: final_10,
            core_output_score: core_10,
            kill_participation: kp,
            lane_kp_ratio: (kp / mu_kp).clamp(0.0, 3.0),
            turret_share,
            epic_share: 0.0,
            cs_per_min: (p.cs as f64) / minutes,
            vision_per_min: 0.0,
            deaths_per_10m: (p.deaths as f64) / (minutes / 10.0).max(0.5),
            deaths_ratio_to_match: (p.deaths as f64) / avg_deaths_match,
            gold_utilization: gold_util,
            dominant_role: blend.dominant_label().to_string(),
            match_grade: compute_match_grade(final_10).to_string(),
            is_mvp: false,
            is_svp: false,
            lcu_shield_degraded,
            win: p.win,
        }));
    }

    out
}
