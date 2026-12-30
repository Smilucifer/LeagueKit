//! A descriptive index of recent KIWI opponents, independent of the player's own performance.
//! Both report consumers use this module. All network access is isolated in refresh.
use super::{
    now_ms, numeric_to_tier_label, ranked_tier_to_numeric, MatchStorage, NormalizedMatch,
    RankedCacheEntry, RANKED_CACHE_TTL_MS,
};
use crate::scoring::REMAKE_DURATION_SEC;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

mod refresh;
pub use refresh::RankHydrator;

const WINDOW: usize = 20;
const TEAMMATE_HISTORY: usize = 60;
const MIN_GAMES: usize = 5;
const MIN_OPPONENTS: usize = 6;
const MIN_COVERED: usize = 3;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HaidouMmrEstimate {
    pub available: bool,
    pub estimated_score: Option<i32>,
    pub tier_label: Option<String>,
    pub tier_step_index: Option<usize>,
    pub valid_kiwi_games: usize,
    pub covered_games: usize,
    pub total_opponents: usize,
    pub ranked_anchors: usize,
    pub coverage_pct: f64,
    pub pending_lookups: usize,
    pub reason: String,
    pub solo_anchors: usize,
    pub flex_anchors: usize,
    pub prev_season_anchors: usize,
    pub party_game_pct: f64,
    pub sample_quality: String,
    pub lower_quartile: Option<i32>,
    pub upper_quartile: Option<i32>,
    pub oldest_rank_ms: Option<i64>,
    pub newest_rank_ms: Option<i64>,
}

pub fn fresh_ranks(st: &MatchStorage, now: i64) -> HashMap<String, RankedCacheEntry> {
    st.list_fresh_ranked_entries(now - RANKED_CACHE_TTL_MS, now)
}

fn load_games(
    st: &MatchStorage,
    puuid: &str,
    range: (i64, i64),
) -> Result<Vec<NormalizedMatch>, String> {
    st.list_player_matches_in_range(
        puuid,
        &[2400, 3270],
        range.0,
        range.1,
        REMAKE_DURATION_SEC,
        TEAMMATE_HISTORY,
    )
}

pub fn from_storage(
    st: &MatchStorage,
    puuid: &str,
    range: (i64, i64),
) -> Result<Option<HaidouMmrEstimate>, String> {
    let games = load_games(st, puuid, range)?;
    if games.is_empty() {
        return Ok(None);
    }
    let now = now_ms() as i64;
    Ok(Some(estimate(&games, puuid, &fresh_ranks(st, now), now)))
}

#[derive(Default)]
struct Window<'a> {
    opponents: Vec<Vec<&'a str>>,
    with_frequent_teammate: usize,
}

fn window<'a>(games: &'a [NormalizedMatch], puuid: &str) -> Window<'a> {
    let mut eligible: Vec<_> = games
        .iter()
        .filter(|m| matches!(m.queue_id, 2400 | 3270) && m.game_duration_sec >= REMAKE_DURATION_SEC)
        .filter_map(|m| {
            let me = m
                .participants
                .iter()
                .find(|p| p.puuid == puuid && p.team_id > 0)?;
            Some((m, me.team_id))
        })
        .collect();
    eligible.sort_unstable_by(|(x, _), (y, _)| {
        y.game_creation_ms
            .cmp(&x.game_creation_ms)
            .then_with(|| y.match_key().cmp(&x.match_key()))
    });
    let mut seen = HashSet::new();
    eligible.retain(|(m, _)| seen.insert(m.match_key()));
    eligible.truncate(TEAMMATE_HISTORY);

    let mut teammates = HashMap::new();
    for (m, team) in &eligible {
        for p in &m.participants {
            if p.team_id == *team && p.puuid != puuid && !p.puuid.is_empty() {
                *teammates.entry(p.puuid.as_str()).or_insert(0) += 1;
            }
        }
    }

    let mut out = Window::default();
    let mut counted = HashSet::new();
    for (m, team) in eligible.into_iter().take(WINDOW) {
        let mut frequent = false;
        let mut opponents = Vec::new();
        for p in &m.participants {
            let id = p.puuid.as_str();
            if id == puuid || id.trim().is_empty() || p.team_id == 0 {
                continue;
            }
            if p.team_id == team {
                frequent |= teammates.get(id).copied().unwrap_or(0) >= 3;
            } else if counted.insert(id) {
                // A repeat opponent contributes exactly once, at the newest encounter.
                opponents.push(id);
            }
        }
        out.with_frequent_teammate += usize::from(frequent);
        out.opponents.push(opponents);
    }
    out
}

fn reliability(entry: &RankedCacheEntry) -> f64 {
    let n = f64::from(entry.games);
    let sample = if n == 0.0 {
        0.55
    } else {
        0.30 + 0.70 * n / (n + 20.0)
    };
    match entry.source_kind.as_str() {
        "solo_current" => sample,
        "solo_prev" => 0.50,
        "flex_current" => 0.52 * sample,
        "flex_prev" => 0.30,
        "highest_prev" => 0.35,
        _ => 0.45,
    }
}

fn score(entry: &RankedCacheEntry) -> Option<f64> {
    let value = entry.numeric_score.filter(|n| n.is_finite())?;
    // Existing caches may have been encoded with overlapping top-tier LP ranges.
    if matches!(entry.tier.as_str(), "MASTER" | "GRANDMASTER" | "CHALLENGER") {
        return ranked_tier_to_numeric(&entry.tier, "", entry.lp);
    }
    Some(value.clamp(400., 4100.))
}

const HUBER_DELTA: f64 = 400.; // One full tier.

// The Huber loss derivative is monotone and linear between these breakpoints.
// Positive weights guarantee opposite signs at the two outermost points.
fn center(samples: &[(f64, f64)]) -> i32 {
    let mut knots: Vec<_> = samples
        .iter()
        .flat_map(|&(x, _)| [x - HUBER_DELTA, x + HUBER_DELTA])
        .collect();
    knots.sort_unstable_by(f64::total_cmp);
    knots.dedup();

    let slope = |at: f64| {
        // Compensated summation preserves tiny weight differences when the
        // two saturated tails nearly cancel, without declaring a tie by tolerance.
        let (mut sum, mut correction) = (0_f64, 0.);
        for &(x, w) in samples {
            // Compare the knots directly. For fractional scores, subtracting
            // x again at x + delta can round just below delta.
            let term = if at >= x + HUBER_DELTA {
                w
            } else if at <= x - HUBER_DELTA {
                -w
            } else {
                w * ((at - x) / HUBER_DELTA)
            };
            let next = sum + term;
            correction += if sum.abs() >= term.abs() {
                (sum - next) + term
            } else {
                (term - next) + sum
            };
            sum = next;
        }
        sum + correction
    };
    let i = knots.partition_point(|&x| slope(x) < 0.);
    let right = knots[i];
    let high = slope(right);
    if high == 0. {
        let last = knots.partition_point(|&x| slope(x) <= 0.) - 1;
        return ((right + knots[last]) / 2.).round() as i32;
    }
    let left = knots[i - 1];
    let low = slope(left);
    (left + (right - left) * (-low / (high - low))).round() as i32
}

pub fn estimate(
    games: &[NormalizedMatch],
    puuid: &str,
    ranks: &HashMap<String, RankedCacheEntry>,
    now: i64,
) -> HaidouMmrEstimate {
    let window = window(games, puuid);
    let count = window.opponents.len();
    let mut out = HaidouMmrEstimate {
        valid_kiwi_games: count,
        party_game_pct: (1000. * window.with_frequent_teammate as f64 / count.max(1) as f64)
            .round()
            / 10.,
        total_opponents: window.opponents.iter().map(Vec::len).sum(),
        sample_quality: "insufficient".into(),
        ..Default::default()
    };
    let mut stable_solo = 0;
    let mut samples = Vec::new();
    for (idx, ids) in window.opponents.iter().enumerate() {
        let first = samples.len();
        for id in ids {
            let Some(entry) = ranks
                .get(*id)
                .filter(|e| (now - RANKED_CACHE_TTL_MS..=now).contains(&e.fetched_at_ms))
            else {
                out.pending_lookups += 1;
                continue;
            };
            out.pending_lookups += usize::from(entry.needs_refresh());
            let Some(x) = score(entry) else { continue };
            let ts = entry.fetched_at_ms;
            out.oldest_rank_ms = Some(out.oldest_rank_ms.unwrap_or(ts).min(ts));
            out.newest_rank_ms = Some(out.newest_rank_ms.unwrap_or(ts).max(ts));
            match entry.source_kind.as_str() {
                "solo_current" => {
                    out.solo_anchors += 1;
                    stable_solo += usize::from(entry.games >= 20);
                }
                "flex_current" => out.flex_anchors += 1,
                "flex_prev" | "solo_prev" | "highest_prev" => out.prev_season_anchors += 1,
                _ => {}
            }
            samples.push((x, reliability(entry)));
        }
        let valid = samples.len() - first;
        if valid > 0 {
            out.covered_games += 1;
            let weight = 0.95_f64.powi(idx as i32) / (valid as f64).sqrt();
            for (_, w) in &mut samples[first..] {
                *w *= weight;
            }
        }
    }
    out.ranked_anchors = samples.len();
    out.coverage_pct =
        (1000. * out.ranked_anchors as f64 / out.total_opponents.max(1) as f64).round() / 10.;
    if count < MIN_GAMES || samples.len() < MIN_OPPONENTS || out.covered_games < MIN_COVERED {
        out.reason = format!(
            "需至少 {MIN_GAMES} 场海斗、{MIN_OPPONENTS} 名有段位对手，覆盖 {MIN_COVERED} 场"
        );
        return out;
    }
    let result = center(&samples);
    out.available = true;
    out.estimated_score = Some(result);
    out.tier_label = Some(numeric_to_tier_label(f64::from(result)));
    out.tier_step_index = Some(((result - 400) / 400).clamp(0, 7) as usize);
    // Descriptive, unweighted opponent quartiles, never a confidence interval.
    samples.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let q = samples.len() / 4;
    out.lower_quartile = Some(samples[q].0.round() as i32);
    out.upper_quartile = Some(samples[samples.len() - 1 - q].0.round() as i32);
    // A gap wider than both Huber bands inside the middle half separates
    // substantial clusters. A single outlier cannot create this gap.
    let split = samples[q..samples.len() - q]
        .windows(2)
        .any(|pair| pair[1].0 - pair[0].0 > 2. * HUBER_DELTA);
    out.sample_quality = if stable_solo >= 24
        && out.covered_games >= 12
        && out.coverage_pct >= 40.
        && out.party_game_pct < 50.
        && !split
    {
        "high"
    } else if stable_solo >= 6
        && out.covered_games >= 6
        && out.coverage_pct >= 20.
        && out.party_game_pct < 80.
    {
        "medium"
    } else {
        "low"
    }
    .into();
    out
}

#[cfg(test)]
mod tests {
    use super::super::regression::synthetic;
    use super::*;

    #[test]
    fn center_uses_the_midpoint_of_the_entire_flat_minimum() {
        // The minimum spans [1800, 2400], even though the weighted mean is 2050.
        assert_eq!(
            center(&[(1000., 1.), (1400., 1.), (2800., 1.), (3000., 1.)]),
            2100
        );
        assert_eq!(center(&[(1700.03, 1.), (3000., 1.)]), 2350);
        let heavier = 1. + f64::EPSILON;
        assert_eq!(center(&[(1200., 1.), (2800., heavier)]), 2400);
        assert_eq!(center(&[(1200., heavier), (2800., 1.)]), 1600);
    }

    #[test]
    fn center_limits_the_effect_of_a_single_outlier() {
        for outlier in [2800., 4100.] {
            assert_eq!(center(&[(1800., 2.), (2000., 2.), (outlier, 1.)]), 2000);
        }
    }

    fn solo_rank(id: &str, score: f64, games: u32) -> RankedCacheEntry {
        RankedCacheEntry {
            puuid: id.into(),
            tier: if score == 1200. { "SILVER" } else { "DIAMOND" }.into(),
            division: "IV".into(),
            lp: 0,
            numeric_score: Some(score),
            games,
            source_kind: "solo_current".into(),
            parser_version: crate::storage::RANK_PARSER_VERSION,
            fetched_at_ms: 1000,
        }
    }

    #[test]
    fn provisional_rank_counts_as_both_an_anchor_and_a_pending_lookup() {
        let games = synthetic(5);
        let id = &games[0].participants[5].puuid;
        let mut rank = solo_rank(id, 1200., 0);
        rank.source_kind = "highest_prev".into();
        rank.parser_version = 0;
        let ranks = HashMap::from([(id.clone(), rank)]);
        let result = estimate(&games, "target", &ranks, 1000);
        assert_eq!(result.prev_season_anchors, 1);
        assert_eq!(result.pending_lookups, result.total_opponents);
    }

    fn paired_estimate(n: usize, silver_games: u32, upper: f64) -> HaidouMmrEstimate {
        let games = synthetic(n);
        let mut ranks = HashMap::new();
        for game in &games {
            for (p, (score, played)) in game.participants[5..7]
                .iter()
                .zip([(1200., silver_games), (upper, 100)])
            {
                ranks.insert(p.puuid.clone(), solo_rank(&p.puuid, score, played));
            }
        }
        estimate(&games, "target", &ranks, 1000)
    }

    #[test]
    fn paired_solo_ranks_resolve_small_reliability_differences() {
        for (games, expected) in [(99, 2400), (90, 2405), (100, 2000)] {
            let result = paired_estimate(5, games, 2800.);
            assert_eq!(result.estimated_score, Some(expected), "{games} vs 100");
        }
    }

    #[test]
    fn widely_separated_clusters_limit_quality_despite_good_coverage() {
        let split = paired_estimate(12, 99, 2800.);
        assert_eq!(split.sample_quality, "medium");
        assert_eq!(
            (split.lower_quartile, split.upper_quartile),
            (Some(1200), Some(2800))
        );
        assert_eq!(paired_estimate(12, 99, 1200.).sample_quality, "high");
    }
}
