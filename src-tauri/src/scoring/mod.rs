//! LeagueKit Scoring Engine v3 (OP.GG 0.0–10.0 Scale, Center 7.00)
//!
//! Architecture:
//! 1. Two 100% physically independent match scoring engines:
//!    - `scoring::sr` for Summoner's Rift Ranked (420 / 440 & Classic SR)
//!    - `scoring::aram` for Hex-ARAM / KIWI (2400 / 3270) & Classic ARAM (450)
//! 2. Unified OP.GG 0.0–10.0 calibrated output scale (center 7.00) so cross-mode skill tiers are consistent.
//! 3. Pure performance score (`±0` win/loss contamination) drives 30-match aggregation & MVP/SVP;
//!    light `±0.15` display win tilt applies only to single-match `final_score`.
//! 4. 30-match aggregation uses gentle decay (0.98^i), Huber M-estimator (δ=1.40), Kish effective sample
//!    size, Empirical Bayes shrinkage (k=7.0), 5-tier score-driven skill tags (S·大腿 / A·上等马 / B·中等马 /
//!    C·下等马 / D·混子), orthogonal win-rate contrast / momentum / party-role suffixes, and 4-level confidence.

pub mod aram;
pub mod sr;
pub mod tags;

pub use tags::{compute_player_fun_tags, FunTagTone, PlayerFunTag};

use crate::sources::ddragon::DDragonCatalog;
use serde::{Deserialize, Serialize};

pub const AGGREGATION_WINDOW: usize = 30;
/// Single source of truth for remake/early-surrender duration cutoff (seconds).
pub const REMAKE_DURATION_SEC: u32 = 300;
/// Shared completed enchanter support base item IDs (used by independent SR & ARAM engines).
pub(crate) const ENCHANTER_ITEM_BASES: &[u32] = &[
    6617, 6620, 4005, 2065, 3107, 3504, 6616, 6621, 3222, 3011, 2526, 2530, 4011, 4016,
];
/// Shared mage utility / defensive AP item base IDs (kept offensive, never misclassified as bruiser/enchanter).
pub(crate) const MAGE_OFFENSE_DEF_BASES: &[u32] = &[
    3157, 3102, 3116, 3165, 6653, 3152, 4629, 4637, 8010, 8002, 2503, 3118,
];
const DECAY_LAMBDA: f64 = 0.98;
const HUBER_DELTA: f64 = 1.40;
const EB_PRIOR_MEAN: f64 = 7.00;
const EB_PRIOR_K: f64 = 7.0;
const EB_WR_K: f64 = 12.0;
const WITHIN_SIGMA: f64 = 1.00;
const SVP_MIN_PERF_SCORE: f64 = 6.80;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DataSourceKind {
    SgpFull,
    LcuDetailFallback,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScoringMode {
    AramLike,
    SummonersRift,
}

impl ScoringMode {
    pub fn from_queue_filter(filter: &str) -> Self {
        match filter {
            "kiwi" | "aram" => Self::AramLike,
            _ => Self::SummonersRift,
        }
    }

    pub fn from_queue_id(queue_id: i64) -> Self {
        if matches!(queue_id, 2400 | 3270 | 450) {
            Self::AramLike
        } else {
            Self::SummonersRift
        }
    }
}

/// Single participant stats normalized from SGP or LCU full match detail.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParticipantMatchStats {
    pub puuid: String,
    pub champion_id: i64,
    pub champ_level: u32,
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
    pub items: [u32; 7],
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
    /// Pure performance score on OP.GG 0.0–10.0 scale (center 7.00, 2 decimals).
    /// Used for 30-match aggregation and MVP/SVP ranking with zero win/loss contamination.
    pub performance_score: f64,
    /// Display score on OP.GG 0.0–10.0 scale (1 decimal) with light ±0.15 win/loss tilt.
    pub final_score: f64,
    /// Core output score excluding KDA/survival on 0.0–10.0 scale (internal aggregation feature).
    #[serde(skip_serializing, default)]
    pub core_output_score: f64,
    pub kill_participation: f64,
    /// Player KP divided by their lane/role expected KP center (internal aggregation feature).
    #[serde(skip_serializing, default)]
    pub lane_kp_ratio: f64,
    #[serde(skip_serializing, default)]
    pub turret_share: f64,
    #[serde(skip_serializing, default)]
    pub epic_share: f64,
    #[serde(skip_serializing, default)]
    pub cs_per_min: f64,
    #[serde(skip_serializing, default)]
    pub vision_per_min: f64,
    #[serde(skip_serializing, default)]
    pub deaths_per_10m: f64,
    #[serde(skip_serializing, default)]
    pub deaths_ratio_to_match: f64,
    #[serde(skip_serializing, default)]
    pub gold_utilization: f64,
    pub dominant_role: String,
    /// Single-match letter grade: S+ / S / A / B / C / D.
    pub match_grade: String,
    pub is_mvp: bool,
    pub is_svp: bool,
    #[serde(skip_serializing, default)]
    pub lcu_shield_degraded: bool,
    pub win: bool,
}

/// 5-tier score-driven main skill tag (plus InsufficientSample when n < 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MainTier {
    InsufficientSample,
    /// S · 大腿 (>= 7.50)
    TierS,
    /// A · 上等马 (7.25 – 7.49)
    TierA,
    /// B · 中等马 (6.75 – 7.24)
    TierB,
    /// C · 下等马 (6.50 – 6.74)
    TierC,
    /// D · 混子 (< 6.50)
    TierD,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConfidenceLevel {
    /// n < 5
    Insufficient,
    /// 5 <= n < 10
    Low,
    /// 10 <= n < 20
    Normal,
    /// n >= 20
    High,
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
    /// Empirical Bayes shrunk pure-performance score on 0.0–10.0 scale (2 decimals).
    pub shrunk_score: Option<f64>,
    /// Huber-robust weighted mean before EB shrinkage on 0.0–10.0 scale (2 decimals).
    pub raw_weighted_score: Option<f64>,
    /// 90% confidence interval half-width on 0.0–10.0 scale (e.g. 0.28 -> ±0.28).
    pub score_ci_half: Option<f64>,
    /// Empirical Bayes shrunk win rate (internal contrast feature).
    #[serde(skip_serializing, default)]
    pub shrunk_win_rate: Option<f64>,
    pub main_tier: MainTier,
    pub confidence: ConfidenceLevel,
    pub win_contrast_suffix: Option<String>,
    pub momentum_tag: Option<String>,
    pub party_role_tag: Option<String>,
    /// Mode-aware passive-OB warning (distinct from TierD; avoids false positives on split-pushers/supports).
    pub is_hunzi: bool,
    pub hunzi_reason: Option<String>,
    #[serde(skip_serializing, default)]
    pub low_confidence: bool,
    pub lcu_degraded_games: usize,
    pub flash_audit: FlashAudit,
}

/// Compute trimmed mean dropping `trim_k` lowest and `trim_k` highest finite values.
pub fn trimmed_mean_k(values: &[f64], trim_k: usize) -> f64 {
    let mut sorted: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if sorted.is_empty() {
        return 0.0;
    }
    sorted.sort_by(|a, b| a.total_cmp(b));
    let k = if sorted.len() > 2 * trim_k + 1 {
        trim_k
    } else if sorted.len() >= 4 {
        1
    } else {
        0
    };
    let slice = &sorted[k..sorted.len() - k];
    slice.iter().sum::<f64>() / (slice.len() as f64)
}

/// Standard 10% trimmed mean (drops 1 highest and 1 lowest when len >= 4).
pub fn trimmed_mean(values: &[f64]) -> f64 {
    trimmed_mean_k(values, 1)
}

/// Single-match letter grade on OP.GG 0.0–10.0 scale.
pub fn compute_match_grade(score_10: f64) -> &'static str {
    if score_10 >= 8.8 {
        "S+"
    } else if score_10 >= 8.1 {
        "S"
    } else if score_10 >= 7.4 {
        "A"
    } else if score_10 >= 6.6 {
        "B"
    } else if score_10 >= 5.9 {
        "C"
    } else {
        "D"
    }
}

/// Dispatch all match participants to the appropriate independent engine (ARAM/KIWI vs SR Ranked),
/// then mark deterministic MVP (winning #1) and SVP (losing #1 with perf >= 6.80).
pub fn score_match_participants(
    queue_id: i64,
    participants: &[ParticipantMatchStats],
    catalog: &DDragonCatalog,
) -> Vec<Option<SingleMatchScore>> {
    if participants.is_empty() || participants[0].game_duration_sec < 300 {
        return vec![None; participants.len()];
    }

    let mut scores = match ScoringMode::from_queue_id(queue_id) {
        ScoringMode::AramLike => aram::score_aram_match(queue_id, participants, catalog),
        ScoringMode::SummonersRift => sr::score_sr_match(participants, catalog),
    };

    // Only award MVP / SVP on standard full 10-player matches
    if participants.len() == 10 {
        assign_mvp_svp(participants, &mut scores);
    }

    scores
}

fn assign_mvp_svp(participants: &[ParticipantMatchStats], scores: &mut [Option<SingleMatchScore>]) {
    let better = |a_idx: usize, b_idx: usize| -> std::cmp::Ordering {
        let sa = scores[a_idx].as_ref().unwrap();
        let sb = scores[b_idx].as_ref().unwrap();
        let pa = &participants[a_idx];
        let pb = &participants[b_idx];
        sa.performance_score
            .total_cmp(&sb.performance_score)
            .then_with(|| sa.core_output_score.total_cmp(&sb.core_output_score))
            .then_with(|| sa.kill_participation.total_cmp(&sb.kill_participation))
            .then_with(|| pb.deaths.cmp(&pa.deaths))
            .then_with(|| pa.damage_to_champions.total_cmp(&pb.damage_to_champions))
    };

    let best_win = (0..participants.len())
        .filter(|&i| participants[i].win && scores[i].is_some())
        .max_by(|&a, &b| better(a, b));
    let best_loss = (0..participants.len())
        .filter(|&i| !participants[i].win && scores[i].is_some())
        .max_by(|&a, &b| better(a, b));

    if let Some(wi) = best_win {
        if let Some(ref mut s) = scores[wi] {
            s.is_mvp = true;
        }
    }
    if let Some(li) = best_loss {
        if let Some(ref mut s) = scores[li] {
            if s.performance_score >= SVP_MIN_PERF_SCORE {
                s.is_svp = true;
            }
        }
    }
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

/// Aggregate up to 30 recent same-mode matches (ordered newest -> oldest) using pure performance scores,
/// gentle decay (0.98^i), Huber M-estimator, Kish effective sample size, Empirical Bayes shrinkage (k=7.0),
/// and 5-tier score-driven skill classification.
pub fn aggregate_player_score(
    mode: ScoringMode,
    matches: &[SingleMatchScore],
    flash_spells: &[(u32, u32)],
    max_recurring_teammate_games: usize,
) -> AggregatedPlayerEval {
    let window = &matches[..matches.len().min(AGGREGATION_WINDOW)];
    let n = window.len();
    // Align flash audit to the same 30-match window
    let flash_window = &flash_spells[..flash_spells.len().min(AGGREGATION_WINDOW)];
    let flash_audit = audit_flash_positions(flash_window);
    let lcu_degraded_games = window.iter().filter(|m| m.lcu_shield_degraded).count();

    let confidence = if n < 5 {
        ConfidenceLevel::Insufficient
    } else if n < 10 {
        ConfidenceLevel::Low
    } else if n < 20 {
        ConfidenceLevel::Normal
    } else {
        ConfidenceLevel::High
    };

    if n < 5 {
        return AggregatedPlayerEval {
            sample_count: n,
            shrunk_score: None,
            raw_weighted_score: None,
            score_ci_half: None,
            shrunk_win_rate: None,
            main_tier: MainTier::InsufficientSample,
            confidence,
            win_contrast_suffix: None,
            momentum_tag: None,
            party_role_tag: None,
            is_hunzi: false,
            hunzi_reason: None,
            low_confidence: true,
            lcu_degraded_games,
            flash_audit,
        };
    }

    // 1. Gentle exponential recency weights (λ = 0.98)
    let decay_w: Vec<f64> = (0..n).map(|i| DECAY_LAMBDA.powi(i as i32)).collect();
    let w_sum: f64 = decay_w.iter().sum();

    // 2. Weighted Huber M-estimator (5 IRLS iterations, δ = 1.40) on PURE performance_score
    let scores: Vec<f64> = window.iter().map(|m| m.performance_score).collect();
    let mut mu = scores
        .iter()
        .zip(decay_w.iter())
        .map(|(&s, &w)| s * w)
        .sum::<f64>()
        / w_sum.max(1e-9);
    let mut eff_w = decay_w.clone();

    for _ in 0..5 {
        let mut num = 0.0;
        let mut den = 0.0;
        for i in 0..n {
            let resid = (scores[i] - mu).abs().max(1e-6);
            let psi = (HUBER_DELTA / resid).min(1.0);
            let u = decay_w[i] * psi;
            eff_w[i] = u;
            num += u * scores[i];
            den += u;
        }
        if den > 1e-9 {
            mu = num / den;
        }
    }

    // 3. Kish effective sample size (prevents decay weights from distorting EB prior strength)
    let sum_u: f64 = eff_w.iter().sum();
    let sum_u2: f64 = eff_w.iter().map(|u| u * u).sum();
    let n_eff = if sum_u2 > 1e-9 {
        (sum_u * sum_u) / sum_u2
    } else {
        n as f64
    };

    // 4. Empirical Bayes shrinkage (k = 7.0, prior = 7.00) & 90% CI half-width
    let shrunk_score = (n_eff * mu + EB_PRIOR_K * EB_PRIOR_MEAN) / (n_eff + EB_PRIOR_K);
    let score_ci_half = 1.645 * WITHIN_SIGMA / (n_eff + EB_PRIOR_K).sqrt();

    // Weighted summary stats (using Kish-normalized win count so k_wr = 12 stays exact)
    let raw_wr = window
        .iter()
        .zip(decay_w.iter())
        .map(|(m, &w)| if m.win { w } else { 0.0 })
        .sum::<f64>()
        / w_sum.max(1e-9);
    let decay_u2: f64 = decay_w.iter().map(|w| w * w).sum();
    let n_eff_wr = (w_sum * w_sum) / decay_u2.max(1e-9);
    let shrunk_wr = (n_eff_wr * raw_wr + EB_WR_K * 0.50) / (n_eff_wr + EB_WR_K);

    let w_avg = |f: fn(&SingleMatchScore) -> f64| -> f64 {
        window
            .iter()
            .zip(decay_w.iter())
            .map(|(m, &w)| w * f(m))
            .sum::<f64>()
            / w_sum.max(1e-9)
    };
    let avg_kp = w_avg(|m| m.kill_participation);
    let avg_lane_kp_ratio = w_avg(|m| m.lane_kp_ratio);
    let avg_core = w_avg(|m| m.core_output_score);
    let avg_turret = w_avg(|m| m.turret_share);
    let avg_epic = w_avg(|m| m.epic_share);
    let avg_cs = w_avg(|m| m.cs_per_min);
    let avg_vis = w_avg(|m| m.vision_per_min);
    let avg_d10 = w_avg(|m| m.deaths_per_10m);
    let avg_dratio = w_avg(|m| m.deaths_ratio_to_match);

    // 5. Score-driven 5-tier main skill tag (0.0–10.0 scale, zero deadzones)
    let shrunk_rounded = (shrunk_score * 100.0).round() / 100.0;
    let main_tier = if shrunk_rounded >= 7.50 {
        MainTier::TierS
    } else if shrunk_rounded >= 7.25 {
        MainTier::TierA
    } else if shrunk_rounded >= 6.75 {
        MainTier::TierB
    } else if shrunk_rounded >= 6.50 {
        MainTier::TierC
    } else {
        MainTier::TierD
    };

    // 6. Orthogonal win-rate contrast suffix (only n >= 10)
    let win_contrast_suffix = if n >= 10 {
        match main_tier {
            MainTier::TierS | MainTier::TierA if shrunk_wr < 0.45 => Some("尽力局".to_string()),
            MainTier::TierB if shrunk_rounded >= 7.00 && shrunk_wr < 0.41 => {
                Some("逆风苦撑".to_string())
            }
            MainTier::TierC | MainTier::TierD if shrunk_wr >= 0.57 => Some("顺风躺赢".to_string()),
            _ => None,
        }
    } else {
        None
    };

    // 7. Recent momentum tag comparing latest 5 matches vs remaining window (only n >= 10)
    let momentum_tag = if n >= 10 {
        let recent_5: f64 = scores[..5].iter().sum::<f64>() / 5.0;
        let rest_n = (n - 5) as f64;
        let rest_avg: f64 = scores[5..].iter().sum::<f64>() / rest_n;
        let se = WITHIN_SIGMA * (1.0 / 5.0 + 1.0 / rest_n).sqrt();
        let t_stat = (recent_5 - rest_avg) / se.max(1e-6);
        if t_stat >= 1.4 && recent_5 >= 7.50 {
            Some("状态飙升".to_string())
        } else if t_stat <= -1.4 && recent_5 <= 6.40 {
            Some("近期低迷".to_string())
        } else {
            None
        }
    } else {
        None
    };

    // 8. Solo-carry role tag (complements party_boss when no fixed premade exists)
    let party_role_tag = if n >= 10
        && max_recurring_teammate_games < 2
        && matches!(main_tier, MainTier::TierS | MainTier::TierA)
    {
        Some("独狼凯瑞".to_string())
    } else {
        None
    };

    // 9. Mode-aware passive-OB warning (exempts split-pushers, high-vision supports, objective junglers)
    let (is_hunzi, hunzi_reason) = if n >= 10 {
        match mode {
            ScoringMode::AramLike => {
                if avg_core < 6.00 && avg_kp < 0.58 && avg_turret < 0.12 && avg_dratio < 0.85 {
                    (
                        true,
                        Some(format!(
                            "近 {n} 场核心产出 {:.2} 且参团仅 {:.0}%、低死挂机 OB",
                            avg_core,
                            avg_kp * 100.0
                        )),
                    )
                } else {
                    (false, None)
                }
            }
            ScoringMode::SummonersRift => {
                let exempt_split = avg_turret >= 0.22 || avg_cs >= 7.2;
                let exempt_vis = avg_vis >= 1.40;
                let exempt_obj = avg_epic >= 0.28;
                if !exempt_split
                    && !exempt_vis
                    && !exempt_obj
                    && avg_core < 6.00
                    && avg_lane_kp_ratio < 0.72
                    && avg_d10 < 1.8
                {
                    (
                        true,
                        Some(format!(
                            "近 {n} 场核心产出 {:.2}、参团显著低于分路均线且无单带/控图/视野贡献",
                            avg_core
                        )),
                    )
                } else {
                    (false, None)
                }
            }
        }
    } else {
        (false, None)
    };

    AggregatedPlayerEval {
        sample_count: n,
        shrunk_score: Some(shrunk_rounded),
        raw_weighted_score: Some((mu * 100.0).round() / 100.0),
        score_ci_half: Some((score_ci_half * 100.0).round() / 100.0),
        shrunk_win_rate: Some((shrunk_wr * 1000.0).round() / 1000.0),
        main_tier,
        confidence,
        win_contrast_suffix,
        momentum_tag,
        party_role_tag,
        is_hunzi,
        hunzi_reason,
        low_confidence: n < 10,
        lcu_degraded_games,
        flash_audit,
    }
}

/// Calibrated party-carry check on OP.GG 0.0–10.0 scale comparing player against mean of OTHER
/// party members (excluding self) with party-size-calibrated lead thresholds (~1.04σ–1.30σ).
pub fn is_party_boss(
    self_shrunk_score: f64,
    other_party_scores: &[f64],
    shared_matches: usize,
) -> bool {
    let party_size = other_party_scores.len() + 1;
    if party_size < 2 || shared_matches < 3 || self_shrunk_score < 7.25 {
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
        2 => 0.40,
        3 => 0.45,
        _ => 0.50,
    };
    (self_shrunk_score - others_mean) >= required_lead
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::ddragon::{ChampionMeta, ItemMeta};

    fn mk_champ(id: i64, tags: &[&str]) -> ChampionMeta {
        ChampionMeta {
            id,
            key: format!("Champ{id}"),
            name: format!("英雄{id}"),
            title: String::new(),
            tags: tags.iter().map(|s| s.to_string()).collect(),
            icon_url: String::new(),
            ..Default::default()
        }
    }

    fn mk_item(id: u32, gold: u32, ap: f64, ad: f64, hp: f64, armor: f64, hs: f64) -> ItemMeta {
        ItemMeta {
            id,
            name: format!("Item{id}"),
            gold_total: gold,
            heal_shield_power: hs,
            ad,
            ap,
            armor,
            hp,
            ..Default::default()
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn mk_part(
        puuid: &str,
        champ: i64,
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
        items: [u32; 7],
        src: DataSourceKind,
    ) -> ParticipantMatchStats {
        ParticipantMatchStats {
            puuid: puuid.to_string(),
            champion_id: champ,
            champ_level: 16,
            team_id,
            win,
            game_duration_sec: 1380,
            kills: k,
            deaths: d,
            assists: a,
            damage_to_champions: dmg,
            damage_taken: taken,
            damage_self_mitigated: mit,
            damage_to_turrets: 1800.0,
            time_ccing_others: cc,
            enemy_champion_immobilizations: imm,
            heals_on_teammates: heal_ally,
            shielded_on_teammates: shield_ally,
            gold_earned: 18_500.0,
            gold_spent: 18_000.0,
            total_time_spent_dead_sec: (d as f64) * 20.0,
            spell1_id: 32,
            spell2_id: 4,
            items,
            data_source: src,
            cs: 160,
            vision_score: 22.0,
            damage_to_objectives: 6500.0,
            team_position: String::new(),
        }
    }

    #[test]
    fn aram_engine_outputs_10pt_scale_and_marks_mvp_svp_fairly() {
        let mut cat = DDragonCatalog::default();
        cat.champions.insert(25, mk_champ(25, &["Support", "Mage"]));
        cat.champions.insert(51, mk_champ(51, &["Marksman"]));
        cat.champions.insert(111, mk_champ(111, &["Tank", "Support"]));
        cat.items.insert(3504, mk_item(3504, 2300, 50.0, 0.0, 0.0, 0.0, 0.10));
        cat.items.insert(3084, mk_item(3084, 3000, 0.0, 0.0, 900.0, 0.0, 0.0));

        let mut players = vec![
            mk_part("morg", 25, 100, true, 5, 7, 42, 22_000.0, 32_000.0, 18_000.0, 52.0, Some(28.0), Some(3000.0), Some(15_000.0), [3504, 6617, 0, 0, 0, 0, 0], DataSourceKind::SgpFull),
            mk_part("cait", 51, 100, true, 24, 6, 18, 72_000.0, 26_000.0, 9_000.0, 18.0, Some(8.0), Some(0.0), Some(0.0), [3031, 0, 0, 0, 0, 0, 0], DataSourceKind::SgpFull),
            mk_part("naut", 111, 100, true, 4, 11, 34, 24_000.0, 68_000.0, 82_000.0, 48.0, Some(30.0), Some(0.0), Some(0.0), [3084, 3075, 0, 0, 0, 0, 0], DataSourceKind::SgpFull),
            mk_part("a4", 51, 100, true, 12, 10, 20, 44_000.0, 34_000.0, 12_000.0, 14.0, Some(4.0), Some(0.0), Some(0.0), [0; 7], DataSourceKind::SgpFull),
            mk_part("a5", 51, 100, true, 10, 11, 22, 41_000.0, 33_000.0, 11_000.0, 12.0, Some(4.0), Some(0.0), Some(0.0), [0; 7], DataSourceKind::SgpFull),
            mk_part("e1", 51, 200, false, 22, 7, 16, 68_000.0, 30_000.0, 12_000.0, 16.0, Some(6.0), Some(0.0), Some(0.0), [0; 7], DataSourceKind::SgpFull),
            mk_part("e2", 111, 200, false, 3, 14, 20, 20_000.0, 65_000.0, 70_000.0, 34.0, Some(18.0), Some(0.0), Some(0.0), [3084, 0, 0, 0, 0, 0, 0], DataSourceKind::SgpFull),
            mk_part("e3", 51, 200, false, 9, 13, 18, 38_000.0, 34_000.0, 10_000.0, 10.0, Some(3.0), Some(0.0), Some(0.0), [0; 7], DataSourceKind::SgpFull),
            mk_part("e4", 51, 200, false, 6, 13, 18, 32_000.0, 34_000.0, 10_000.0, 10.0, Some(3.0), Some(0.0), Some(0.0), [0; 7], DataSourceKind::SgpFull),
            mk_part("e5", 51, 200, false, 5, 13, 15, 29_000.0, 35_000.0, 10_000.0, 8.0, Some(2.0), Some(0.0), Some(0.0), [0; 7], DataSourceKind::SgpFull),
        ];

        let scores = score_match_participants(2400, &players, &cat);
        let cait = scores[1].as_ref().unwrap();
        let morg = scores[0].as_ref().unwrap();
        let e1 = scores[5].as_ref().unwrap();
        assert!(cait.final_score >= 7.8 && cait.final_score <= 10.0, "cait={}", cait.final_score);
        assert!(morg.final_score >= 7.2 && morg.final_score <= 10.0, "morg={}", morg.final_score);
        assert_eq!(scores.iter().filter(|s| s.as_ref().is_some_and(|x| x.is_mvp)).count(), 1);
        assert!(e1.is_svp, "High-performing losing carry should earn SVP, perf={}", e1.performance_score);

        // LCU fallback parity for enchanter support
        players[0].heals_on_teammates = None;
        players[0].shielded_on_teammates = None;
        players[0].enemy_champion_immobilizations = None;
        players[0].data_source = DataSourceKind::LcuDetailFallback;
        let lcu_scores = score_match_participants(2400, &players, &cat);
        let morg_lcu = lcu_scores[0].as_ref().unwrap();
        assert!(morg_lcu.lcu_shield_degraded);
        assert!((morg_lcu.performance_score - morg.performance_score).abs() < 1.2);
    }

    #[test]
    fn sr_engine_separates_mage_support_from_enchanter_and_rewards_split_push() {
        let mut cat = DDragonCatalog::default();
        cat.champions.insert(101, mk_champ(101, &["Mage", "Support"])); // Xerath
        cat.champions.insert(117, mk_champ(117, &["Support", "Mage"])); // Lulu
        cat.champions.insert(420, mk_champ(420, &["Fighter", "Tank"])); // Illaoi
        cat.champions.insert(222, mk_champ(222, &["Marksman"]));
        cat.champions.insert(64, mk_champ(64, &["Fighter", "Assassin"]));
        cat.items.insert(6653, mk_item(6653, 3000, 70.0, 0.0, 300.0, 0.0, 0.0));
        cat.items.insert(3504, mk_item(3504, 2300, 50.0, 0.0, 0.0, 0.0, 0.10));

        let mk_sr = |puuid: &str, champ: i64, team: u32, win: bool, pos: &str, k: u32, d: u32, a: u32, dmg: f64, cs: u32, vis: f64, gold: f64, tur: f64, obj: f64, hs: f64, items: [u32; 7]| {
            let mut p = mk_part(puuid, champ, team, win, k, d, a, dmg, 18_000.0, 12_000.0, 24.0, Some(10.0), Some(hs * 0.3), Some(hs * 0.7), items, DataSourceKind::SgpFull);
            p.game_duration_sec = 1800; // 30m
            p.team_position = pos.to_string();
            p.cs = cs;
            p.vision_score = vis;
            p.gold_earned = gold;
            p.gold_spent = gold * 0.95;
            p.damage_to_turrets = tur;
            p.damage_to_objectives = obj;
            p
        };

        let players = vec![
            mk_sr("top_w", 420, 100, true, "TOP", 8, 1, 2, 29_000.0, 280, 20.0, 16_500.0, 11_000.0, 14_000.0, 0.0, [0; 7]),
            mk_sr("jg_w", 64, 100, true, "JUNGLE", 7, 3, 11, 21_000.0, 195, 28.0, 13_500.0, 1_500.0, 26_000.0, 0.0, [0; 7]),
            mk_sr("mid_w", 101, 100, true, "MIDDLE", 6, 3, 10, 26_000.0, 225, 22.0, 13_200.0, 3_500.0, 6_000.0, 0.0, [6653, 0, 0, 0, 0, 0, 0]),
            mk_sr("bot_w", 222, 100, true, "BOTTOM", 9, 2, 9, 32_000.0, 245, 20.0, 14_800.0, 6_000.0, 12_000.0, 0.0, [0; 7]),
            mk_sr("sup_w", 101, 100, true, "UTILITY", 5, 1, 19, 27_000.0, 32, 68.0, 10_200.0, 1_200.0, 3_000.0, 0.0, [6653, 0, 0, 0, 0, 0, 0]),
            mk_sr("top_l", 420, 200, false, "TOP", 1, 7, 3, 16_000.0, 190, 14.0, 10_200.0, 1_500.0, 2_000.0, 0.0, [0; 7]),
            mk_sr("jg_l", 64, 200, false, "JUNGLE", 3, 7, 6, 15_000.0, 165, 22.0, 10_500.0, 500.0, 12_000.0, 0.0, [0; 7]),
            mk_sr("mid_l", 101, 200, false, "MIDDLE", 4, 6, 5, 20_000.0, 200, 18.0, 11_000.0, 1_000.0, 2_000.0, 0.0, [6653, 0, 0, 0, 0, 0, 0]),
            mk_sr("bot_l", 222, 200, false, "BOTTOM", 3, 7, 5, 20_000.0, 210, 16.0, 11_200.0, 1_200.0, 3_000.0, 0.0, [0; 7]),
            mk_sr("sup_l", 117, 200, false, "UTILITY", 1, 4, 11, 8_000.0, 20, 62.0, 8_200.0, 300.0, 1_200.0, 12_000.0, [3504, 0, 0, 0, 0, 0, 0]),
        ];

        let scores = score_match_participants(420, &players, &cat);
        let xerath_sup = scores[4].as_ref().unwrap();
        let lulu_sup = scores[9].as_ref().unwrap();
        let illaoi_top = scores[0].as_ref().unwrap();
        assert_eq!(xerath_sup.dominant_role, "法游辅");
        assert_eq!(lulu_sup.dominant_role, "软辅");
        assert!(xerath_sup.final_score >= 7.8, "Mage support 5/1/19 should score >= 7.8, got {}", xerath_sup.final_score);
        assert!(illaoi_top.final_score >= 8.0, "Split-push 8/1/2 Illaoi should score >= 8.0, got {}", illaoi_top.final_score);
    }

    #[test]
    fn aggregate_30_matches_uses_pure_perf_huber_and_5_tiers() {
        let mk_score = |perf: f64, win: bool| SingleMatchScore {
            performance_score: perf,
            final_score: perf + if win { 0.15 } else { -0.15 },
            core_output_score: perf,
            kill_participation: 0.72,
            lane_kp_ratio: 1.05,
            turret_share: 0.20,
            epic_share: 0.20,
            cs_per_min: 7.0,
            vision_per_min: 0.9,
            deaths_per_10m: 2.0,
            deaths_ratio_to_match: 0.95,
            gold_utilization: 0.94,
            dominant_role: "输出位".to_string(),
            match_grade: compute_match_grade(perf).to_string(),
            is_mvp: false,
            is_svp: false,
            lcu_shield_degraded: false,
            win,
        };

        // < 5 games -> InsufficientSample
        let small = aggregate_player_score(ScoringMode::AramLike, &vec![mk_score(8.2, true); 4], &[], 0);
        assert_eq!(small.main_tier, MainTier::InsufficientSample);
        assert_eq!(small.confidence, ConfidenceLevel::Insufficient);
        assert!(small.shrunk_score.is_none());

        // 25 strong losing games -> TierS + 尽力局 + 独狼凯瑞 (pure perf unaffected by loss!)
        let eval_s = aggregate_player_score(ScoringMode::AramLike, &vec![mk_score(8.0, false); 25], &[], 0);
        assert_eq!(eval_s.sample_count, 25);
        assert_eq!(eval_s.main_tier, MainTier::TierS);
        assert_eq!(eval_s.confidence, ConfidenceLevel::High);
        assert_eq!(eval_s.win_contrast_suffix.as_deref(), Some("尽力局"));
        assert_eq!(eval_s.party_role_tag.as_deref(), Some("独狼凯瑞"));

        // 35 matches truncate to 30
        let eval_35 = aggregate_player_score(ScoringMode::AramLike, &vec![mk_score(6.0, true); 35], &[], 3);
        assert_eq!(eval_35.sample_count, 30);
        assert_eq!(eval_35.main_tier, MainTier::TierD);
        assert_eq!(eval_35.win_contrast_suffix.as_deref(), Some("顺风躺赢"));
    }

    #[test]
    fn flash_audit_and_party_boss_work_on_10pt_scale() {
        let mut misclick = vec![(32, 4); 19];
        misclick.push((4, 32));
        assert!(!audit_flash_positions(&misclick).suspicious);

        let mut swapped = vec![(32, 4); 7];
        swapped.extend(vec![(4, 32); 3]);
        assert!(audit_flash_positions(&swapped).suspicious);

        assert!(is_party_boss(7.80, &[7.30], 4));
        assert!(!is_party_boss(7.80, &[7.50], 4));
        assert!(is_party_boss(7.90, &[7.30, 7.35, 7.35], 4));
    }

    #[test]
    #[ignore = "read-only local leaguekit.db calibration probe; run with --ignored --nocapture"]
    fn real_db_v3_calibration_probe() {
        use crate::storage::NormalizedMatch;
        use rusqlite::{Connection, OpenFlags};
        use std::collections::HashMap;

        let db_path = dirs::config_dir()
            .unwrap()
            .join("LeagueKit")
            .join("leaguekit.db");
        let conn = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("open leaguekit.db read-only");
        let dd_dir = dirs::config_dir()
            .unwrap()
            .join("LeagueKit")
            .join("cache")
            .join("ddragon")
            .join("16.23.1");
        let mut cat = DDragonCatalog::default();
        if let Ok(raw) = std::fs::read_to_string(dd_dir.join("champion.json")) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(obj) = v.get("data").and_then(|d| d.as_object()) {
                    for c in obj.values() {
                        let id = c.get("key").and_then(|x| x.as_str()).and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
                        let tags: Vec<String> = c.get("tags").and_then(|t| t.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                        if id > 0 {
                            cat.champions.insert(id, mk_champ(id, &tags.iter().map(|s| s.as_str()).collect::<Vec<_>>()));
                        }
                    }
                }
            }
        }
        if let Ok(raw) = std::fs::read_to_string(dd_dir.join("item.json")) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(obj) = v.get("data").and_then(|d| d.as_object()) {
                    for (k, it) in obj {
                        let id = k.parse::<u32>().unwrap_or(0);
                        if id == 0 { continue; }
                        let gold = it.get("gold").and_then(|g| g.get("total")).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                        let st = it.get("stats");
                        let get_f = |name: &str| st.and_then(|s| s.get(name)).and_then(|x| x.as_f64()).unwrap_or(0.0);
                        let tags: Vec<String> = it.get("tags").and_then(|t| t.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                        let hs = if it.get("description").and_then(|d| d.as_str()).unwrap_or("").contains("治疗和护盾强度") { 0.1 } else { 0.0 };
                        let mut meta = mk_item(id, gold, get_f("FlatMagicDamageMod"), get_f("FlatPhysicalDamageMod"), get_f("FlatHPPoolMod"), get_f("FlatArmorMod"), hs);
                        meta.mr = get_f("FlatSpellBlockMod");
                        meta.attack_speed = get_f("PercentAttackSpeedMod");
                        meta.crit = get_f("FlatCritChanceMod");
                        meta.tags = tags;
                        cat.items.insert(id, meta);
                    }
                }
            }
        }

        let mut stmt = conn
            .prepare("SELECT match_json FROM matches WHERE game_duration_sec >= 300 ORDER BY game_creation_ms DESC")
            .unwrap();
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .filter_map(|r| r.ok())
            .filter_map(|j| serde_json::from_str::<NormalizedMatch>(&j).ok())
            .collect::<Vec<_>>();

        for (label, qfilter) in [("KIWI(2400)", 2400i64), ("SR(420)", 420i64)] {
            let mut all_perf = Vec::new();
            let mut by_role: HashMap<String, Vec<f64>> = HashMap::new();
            let mut by_player: HashMap<String, Vec<SingleMatchScore>> = HashMap::new();
            for m in rows.iter().filter(|m| m.queue_id == qfilter) {
                let stats: Vec<ParticipantMatchStats> = m
                    .participants
                    .iter()
                    .map(|p| ParticipantMatchStats {
                        puuid: p.puuid.clone(),
                        champion_id: p.champion_id,
                        champ_level: p.champ_level,
                        team_id: p.team_id,
                        win: p.win,
                        game_duration_sec: m.game_duration_sec,
                        kills: p.kills,
                        deaths: p.deaths,
                        assists: p.assists,
                        damage_to_champions: p.damage_to_champions,
                        damage_taken: p.damage_taken,
                        damage_self_mitigated: p.damage_self_mitigated,
                        damage_to_turrets: p.damage_to_turrets,
                        time_ccing_others: p.time_ccing_others,
                        enemy_champion_immobilizations: p.enemy_champion_immobilizations,
                        heals_on_teammates: p.heals_on_teammates,
                        shielded_on_teammates: p.shielded_on_teammates,
                        gold_earned: p.gold_earned,
                        gold_spent: p.gold_spent,
                        total_time_spent_dead_sec: p.total_time_spent_dead_sec,
                        spell1_id: p.spell1_id,
                        spell2_id: p.spell2_id,
                        items: p.items,
                        data_source: m.data_source,
                        cs: p.cs,
                        vision_score: p.vision_score,
                        damage_to_objectives: p.damage_to_objectives,
                        team_position: p.team_position.clone(),
                    })
                    .collect();
                let scs = score_match_participants(m.queue_id, &stats, &cat);
                for (p, sc_opt) in m.participants.iter().zip(scs) {
                    if let Some(sc) = sc_opt {
                        assert!(sc.performance_score.is_finite() && sc.final_score.is_finite());
                        all_perf.push(sc.performance_score);
                        by_role.entry(sc.dominant_role.clone()).or_default().push(sc.performance_score);
                        by_player.entry(p.puuid.clone()).or_default().push(sc);
                    }
                }
            }
            let mean = all_perf.iter().sum::<f64>() / all_perf.len().max(1) as f64;
            let var = all_perf.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / all_perf.len().max(1) as f64;
            let std = var.sqrt();
            println!("=== {label}: n={}, mean={mean:.3}, std={std:.3} ===", all_perf.len());
            let mut rmeans: Vec<(String, usize, f64)> = by_role
                .into_iter()
                .map(|(k, v)| (k, v.len(), v.iter().sum::<f64>() / v.len() as f64))
                .collect();
            rmeans.sort_by(|a, b| b.2.total_cmp(&a.2));
            for (r, cnt, rm) in &rmeans {
                println!("  role {r}: n={cnt}, mean={rm:.3}");
            }
            let mode = ScoringMode::from_queue_id(qfilter);
            let mut tier_cnt: HashMap<String, usize> = HashMap::new();
            let mut p_total = 0usize;
            for scs in by_player.values() {
                if scs.len() >= 5 {
                    p_total += 1;
                    let ev = aggregate_player_score(mode, scs, &[], 0);
                    *tier_cnt.entry(format!("{:?}", ev.main_tier)).or_default() += 1;
                }
            }
            println!("  players(n>=5)={p_total}, tiers={tier_cnt:?}");
        }
    }
}
