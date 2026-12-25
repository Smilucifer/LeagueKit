//! M1 Dual-Channel Match History Engine (Tencent/Riot SGP Primary + LCU Fallback)
//! with SQLite incremental caching, Scoring Engine v3 integration, per-tag SGP pagination cursors,
//! and rate-limited Haidou MMR anchor estimation.

use crate::lcu::analytics::{
    compute_personal_augment_map, compute_single_match_insights, compute_weakness_profile,
    MatchInsightItem, WeaknessProfile,
};
use crate::lcu::{auth_header, now_ms, LcuCredentials, SummonerBrief};
use crate::scoring::{
    aggregate_player_score, compute_player_fun_tags, score_match_participants,
    AggregatedPlayerEval, DataSourceKind, ParticipantMatchStats, PlayerFunTag, ScoringMode,
    SingleMatchScore, AGGREGATION_WINDOW,
};
use crate::sources::ddragon::DDragonCatalog;
use crate::sources::hex101::HexDataSnapshot;
use crate::storage::{
    AnnualParticipantExtras, MatchStorage, NormalizedMatch, NormalizedParticipant,
    RankedCacheEntry, ANNUAL_EXTRAS_SCHEMA_VER,
};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

/// Per-(puuid, sgp_tag) continuous pagination cursor so multi-queue fetches never skip matches
/// or repeatedly hit exhausted queues.
#[derive(Debug, Clone, Default)]
pub struct SgpTagCursor {
    pub next_offset: usize,
    pub exhausted: bool,
}

const RANKED_CACHE_TTL_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const MAX_UNCACHED_RANKED_LOOKUPS_PER_SYNC: usize = 28;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoredParticipant {
    #[serde(flatten)]
    pub participant: NormalizedParticipant,
    pub score: Option<SingleMatchScore>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueRankBrief {
    pub tier: String,
    pub tier_zh: String,
    pub division: String,
    pub lp: i32,
    pub wins: u32,
    pub losses: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerRankedSummary {
    pub solo: Option<QueueRankBrief>,
    pub flex: Option<QueueRankBrief>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoredMatchItem {
    pub game_id: i64,
    pub platform_match_id: String,
    pub queue_id: i64,
    pub game_creation_ms: i64,
    pub game_duration_sec: u32,
    pub game_mode: String,
    pub is_remake: bool,
    pub data_source: DataSourceKind,
    pub me: ScoredParticipant,
    pub participants: Vec<ScoredParticipant>,
    #[serde(default)]
    pub insights: Vec<MatchInsightItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HaidouMmrEstimate {
    pub available: bool,
    pub estimated_score: Option<i32>,
    pub confidence_half_width: Option<i32>,
    pub tier_label: Option<String>,
    pub valid_kiwi_games: usize,
    pub total_coplayers: usize,
    pub ranked_anchors: usize,
    pub coverage_pct: f64,
    pub pending_lookups: usize,
    pub reason: String,
    pub lobby_baseline_score: Option<i32>,
    pub performance_delta: i32,
    pub solo_anchors: usize,
    pub prev_season_anchors: usize,
    pub party_game_pct: f64,
    pub confidence_level: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChampionUsageStat {
    pub champion_id: i64,
    pub games: usize,
    pub wins: usize,
    pub losses: usize,
    pub avg_kills: f64,
    pub avg_deaths: f64,
    pub avg_assists: f64,
    pub avg_score: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentTeammateStat {
    pub puuid: String,
    pub game_name: String,
    pub tag_line: String,
    pub games: usize,
    pub wins: usize,
    pub losses: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentProfileStats {
    pub sample_games: usize,
    pub wins: usize,
    pub losses: usize,
    pub avg_kills: f64,
    pub avg_deaths: f64,
    pub avg_assists: f64,
    pub kda_ratio: f64,
    pub avg_kp_pct: f64,
    pub avg_dmg_share_pct: f64,
    pub avg_tank_share_pct: f64,
    pub avg_gold_share_pct: f64,
    pub avg_cs_per_min: f64,
    pub avg_vision_per_min: f64,
    pub blue_wins: usize,
    pub blue_losses: usize,
    pub red_wins: usize,
    pub red_losses: usize,
    pub top_champions: Vec<ChampionUsageStat>,
    pub recent_teammates: Vec<RecentTeammateStat>,
    pub fun_tags: Vec<PlayerFunTag>,
    #[serde(default)]
    pub weakness_profile: Option<WeaknessProfile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerMatchOverview {
    pub puuid: String,
    pub queue_filter: String,
    pub channel_used: String,
    pub channel_notice: Option<String>,
    pub synced_new_matches: usize,
    pub total_stored_in_queue: usize,
    pub can_load_more: bool,
    pub recent_wins: usize,
    pub recent_losses: usize,
    pub profile_stats: RecentProfileStats,
    pub evaluation: AggregatedPlayerEval,
    pub ranked_summary: Option<PlayerRankedSummary>,
    pub haidou_mmr: Option<HaidouMmrEstimate>,
    pub player_note: Option<String>,
    pub matches: Vec<ScoredMatchItem>,
}

pub fn queue_ids_for_filter(filter: &str) -> Vec<i64> {
    match filter {
        "kiwi" => vec![2400, 3270],
        "ranked" => vec![420, 440],
        "aram" => vec![450],
        _ => Vec::new(),
    }
}

pub fn sgp_tags_for_filter(filter: &str) -> Vec<(Option<i64>, Option<&'static str>)> {
    match filter {
        "kiwi" => vec![(Some(2400), Some("q_2400")), (Some(3270), Some("q_3270"))],
        "ranked" => vec![(Some(420), Some("q_420")), (Some(440), Some("q_440"))],
        "aram" => vec![(Some(450), Some("q_450"))],
        _ => vec![(None, None)],
    }
}

/// Resolve SGP Match History base URL from LCU region + crash-reporting environment (e.g. TENCENT + HN1).
pub const TENCENT_SGP_SHARDS: &[(&str, &str)] = &[
    ("HN1", "https://hn1-k8s-sgp.lol.qq.com:21019"),
    ("HN10", "https://hn10-k8s-sgp.lol.qq.com:21019"),
    ("TJ100", "https://tj100-sgp.lol.qq.com:21019"),
    ("TJ101", "https://tj101-sgp.lol.qq.com:21019"),
    ("NJ100", "https://nj100-sgp.lol.qq.com:21019"),
    ("GZ100", "https://gz100-sgp.lol.qq.com:21019"),
    ("CQ100", "https://cq100-sgp.lol.qq.com:21019"),
    ("BGP2", "https://bgp2-k8s-sgp.lol.qq.com:21019"),
];

pub fn resolve_sgp_match_history_host(
    region: &str,
    environment: Option<&str>,
) -> Option<&'static str> {
    let reg = region.trim().to_ascii_uppercase();
    let env = environment.unwrap_or("").trim().to_ascii_uppercase();
    if reg == "TENCENT" && !env.is_empty() {
        if let Some((_, host)) = TENCENT_SGP_SHARDS.iter().find(|(id, _)| *id == env.as_str()) {
            return Some(*host);
        }
        return match env.as_str() {
            "PBE" => Some("https://pbe-sgp.lol.qq.com:21019"),
            "PREPBE" => Some("https://prepbe-sgp.lol.qq.com:21019"),
            _ => None,
        };
    }

    match reg.as_str() {
        "TW2" | "SG2" | "PH2" | "VN2" | "OC1" => Some("https://apse1-red.pp.sgp.pvp.net"),
        "EUW" | "EUW1" | "EUN1" | "RU" | "TR1" => Some("https://euc1-red.pp.sgp.pvp.net"),
        "JP" | "JP1" | "KR" => Some("https://apne1-red.pp.sgp.pvp.net"),
        "NA1" | "BR1" | "LA1" | "LA2" | "PBE" | "PBE1" => Some("https://usw2-red.pp.sgp.pvp.net"),
        _ => None,
    }
}

pub fn is_tencent_sgp_host(host: &str) -> bool {
    TENCENT_SGP_SHARDS.iter().any(|(_, h)| *h == host)
}

/// Resolve Tencent SGP `(host, shard_id)` from a `platform_match_id` like `"HN10_9130345612"`.
pub fn resolve_tencent_shard_from_match_key(match_key: &str) -> Option<(&'static str, &'static str)> {
    let prefix = match_key.trim().split('_').next()?.trim();
    if prefix.is_empty() {
        return None;
    }
    let upper = prefix.to_ascii_uppercase();
    TENCENT_SGP_SHARDS
        .iter()
        .find(|(id, _)| *id == upper.as_str())
        .map(|(id, host)| (*host, *id))
}

/// Resolve the SGP host for a specific `match_key` (e.g. cross-shard DETAILS query on Tencent).
pub fn resolve_sgp_host_from_match_key(match_key: &str, default_host: &'static str) -> &'static str {
    if is_tencent_sgp_host(default_host) {
        if let Some((host, _)) = resolve_tencent_shard_from_match_key(match_key) {
            return host;
        }
    }
    default_host
}

const MAX_PLAYER_SGP_SHARD_CACHE: usize = 512;
const MAX_SHARD_PROBE_MISS_CACHE: usize = 256;
const SHARD_PROBE_MISS_TTL: Duration = Duration::from_secs(180);

fn player_sgp_shard_cache() -> &'static std::sync::RwLock<HashMap<String, (&'static str, &'static str)>>
{
    static CACHE: OnceLock<std::sync::RwLock<HashMap<String, (&'static str, &'static str)>>> =
        OnceLock::new();
    CACHE.get_or_init(|| std::sync::RwLock::new(HashMap::new()))
}

fn shard_probe_miss_cache() -> &'static std::sync::RwLock<HashMap<(String, String), Instant>> {
    static CACHE: OnceLock<std::sync::RwLock<HashMap<(String, String), Instant>>> = OnceLock::new();
    CACHE.get_or_init(|| std::sync::RwLock::new(HashMap::new()))
}

pub(crate) fn is_shard_probe_miss_cached(puuid: &str, scope_key: &str) -> bool {
    let Ok(map) = shard_probe_miss_cache().read() else {
        return false;
    };
    map.get(&(puuid.to_string(), scope_key.to_string()))
        .is_some_and(|at| at.elapsed() < SHARD_PROBE_MISS_TTL)
}

fn remember_shard_probe_miss(puuid: &str, scope_key: &str) {
    if let Ok(mut map) = shard_probe_miss_cache().write() {
        if map.len() >= MAX_SHARD_PROBE_MISS_CACHE {
            map.retain(|_, at| at.elapsed() < SHARD_PROBE_MISS_TTL);
            if map.len() >= MAX_SHARD_PROBE_MISS_CACHE {
                map.clear();
            }
        }
        map.insert((puuid.to_string(), scope_key.to_string()), Instant::now());
    }
}

fn clear_shard_probe_misses_for_player(puuid: &str) {
    if let Ok(mut map) = shard_probe_miss_cache().write() {
        map.retain(|(p, _), _| p != puuid);
    }
}

pub(crate) fn cached_player_sgp_host(puuid: &str) -> Option<(&'static str, &'static str)> {
    player_sgp_shard_cache()
        .read()
        .ok()
        .and_then(|m| m.get(puuid).copied())
}

pub(crate) fn remember_player_sgp_host(puuid: &str, host: &'static str, shard: &'static str) {
    if let Ok(mut map) = player_sgp_shard_cache().write() {
        if map.len() >= MAX_PLAYER_SGP_SHARD_CACHE && !map.contains_key(puuid) {
            map.clear();
        }
        map.insert(puuid.to_string(), (host, shard));
    }
    clear_shard_probe_misses_for_player(puuid);
}

/// Resolve a previously discovered Tencent shard host for `puuid` from in-memory cache or local SQLite.
pub(crate) fn resolve_known_player_sgp_host(
    storage: &MatchStorage,
    puuid: &str,
    default_host: &'static str,
) -> &'static str {
    if !is_tencent_sgp_host(default_host) {
        return default_host;
    }
    if let Some((host, _)) = cached_player_sgp_host(puuid) {
        return host;
    }
    if let Some(match_key) = storage.latest_player_platform_match_id(puuid) {
        if let Some((host, shard)) = resolve_tencent_shard_from_match_key(&match_key) {
            remember_player_sgp_host(puuid, host, shard);
            return host;
        }
    }
    default_host
}

/// Async wrapper that checks the in-memory shard cache first and only offloads the SQLite fallback
/// to Tokio's blocking pool on a cache miss.
pub(crate) async fn resolve_known_player_sgp_host_async(
    storage: &std::sync::Arc<MatchStorage>,
    puuid: &str,
    default_host: &'static str,
) -> &'static str {
    if !is_tencent_sgp_host(default_host) {
        return default_host;
    }
    if let Some((host, _)) = cached_player_sgp_host(puuid) {
        return host;
    }
    let st = std::sync::Arc::clone(storage);
    let pid = puuid.to_string();
    tokio::task::spawn_blocking(move || resolve_known_player_sgp_host(&st, &pid, default_host))
        .await
        .unwrap_or(default_host)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct TencentShardProbeResult {
    pub hit: Option<(&'static str, &'static str)>,
    pub rate_limited: bool,
    pub cancelled: bool,
}

enum SingleShardProbeOutcome {
    Hit(&'static str, &'static str, i64),
    RateLimited,
    Miss,
}

/// Concurrently probe the remaining live Tencent SGP shards with a tiny `count=1` summary query.
/// - Evaluates all specific queue tags (`Some(tag)`) together and picks the shard with the newest
///   `gameCreation` meeting `min_creation_ms` (preventing stale data in one queue tag from masking
///   newer games in a sibling queue tag such as `q_2400` vs `q_3270`).
/// - Falls back to unfiltered (`None`) only if all specific queue tags miss.
/// - Respects `cancel_flag`, surfaces 429 rate-limit signals, and stores a scoped short-TTL negative
///   cache entry when all shards cleanly report empty.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn probe_tencent_sgp_shard(
    sgp_http: &Client,
    sgp_token: &str,
    puuid: &str,
    exclude_host: &str,
    preferred_tags: &[Option<&str>],
    min_creation_ms: Option<i64>,
    scope_key: &str,
    cancel_flag: Option<&AtomicBool>,
) -> TencentShardProbeResult {
    if cancel_flag.is_some_and(|f| f.load(Ordering::Relaxed)) {
        return TencentShardProbeResult {
            cancelled: true,
            ..Default::default()
        };
    }
    if !scope_key.is_empty() && is_shard_probe_miss_cached(puuid, scope_key) {
        return TencentShardProbeResult::default();
    }
    let candidates: Vec<(&'static str, &'static str)> = TENCENT_SGP_SHARDS
        .iter()
        .copied()
        .filter(|(_, host)| *host != exclude_host)
        .collect();
    if candidates.is_empty() {
        return TencentShardProbeResult::default();
    }

    let specific_tags: Vec<Option<&str>> = preferred_tags
        .iter()
        .copied()
        .filter(|t| t.is_some())
        .collect();
    let has_fallback_unfiltered = preferred_tags.iter().any(|t| t.is_none());

    let mut rate_limited_hits = 0usize;
    let mut best: Option<(&'static str, &'static str, i64)> = None;

    // Stage 1: compare across all specific queue tags; Stage 2: unfiltered fallback if Stage 1 misses
    let mut stages: Vec<Vec<Option<&str>>> = Vec::new();
    if !specific_tags.is_empty() {
        stages.push(specific_tags);
    }
    if has_fallback_unfiltered {
        stages.push(vec![None]);
    }

    for stage_tags in stages {
        for tag_opt in stage_tags {
            if cancel_flag.is_some_and(|f| f.load(Ordering::Relaxed)) {
                return TencentShardProbeResult {
                    hit: None,
                    rate_limited: rate_limited_hits > 0,
                    cancelled: true,
                };
            }

            let mut join_set = tokio::task::JoinSet::new();
            for (shard_id, host) in candidates.iter().copied() {
                let client = sgp_http.clone();
                let auth = format!("Bearer {sgp_token}");
                let mut url = format!(
                    "{host}/match-history-query/v1/products/lol/player/{puuid}/SUMMARY?startIndex=0&count=1"
                );
                if let Some(tag) = tag_opt {
                    url.push_str("&tag=");
                    url.push_str(tag);
                }
                join_set.spawn(async move {
                    let resp = match client
                        .get(&url)
                        .header("Authorization", auth)
                        .timeout(Duration::from_secs(4))
                        .send()
                        .await
                    {
                        Ok(r) => r,
                        Err(_) => return SingleShardProbeOutcome::Miss,
                    };
                    if resp.status().as_u16() == 429 {
                        return SingleShardProbeOutcome::RateLimited;
                    }
                    if !resp.status().is_success() {
                        return SingleShardProbeOutcome::Miss;
                    }
                    let Ok(root) = resp.json::<Value>().await else {
                        return SingleShardProbeOutcome::Miss;
                    };
                    let Some(first) = root
                        .get("games")
                        .and_then(|g| g.as_array())
                        .and_then(|a| a.first())
                    else {
                        return SingleShardProbeOutcome::Miss;
                    };
                    let newest_ms = first
                        .get("json")
                        .and_then(|j| j.get("gameCreation"))
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0);
                    if let Some(min_ms) = min_creation_ms {
                        if newest_ms < min_ms {
                            return SingleShardProbeOutcome::Miss;
                        }
                    }
                    SingleShardProbeOutcome::Hit(host, shard_id, newest_ms)
                });
            }

            loop {
                let next_res = if let Some(flag) = cancel_flag {
                    tokio::select! {
                        res = join_set.join_next() => res,
                        _ = tokio::time::sleep(Duration::from_millis(120)) => {
                            if flag.load(Ordering::Relaxed) {
                                join_set.abort_all();
                                return TencentShardProbeResult {
                                    hit: None,
                                    rate_limited: rate_limited_hits > 0,
                                    cancelled: true,
                                };
                            }
                            continue;
                        }
                    }
                } else {
                    join_set.join_next().await
                };

                let Some(res) = next_res else {
                    break;
                };
                match res {
                    Ok(SingleShardProbeOutcome::Hit(host, shard_id, newest_ms))
                        if best.map(|(_, _, prev)| newest_ms > prev).unwrap_or(true) =>
                    {
                        best = Some((host, shard_id, newest_ms));
                    }
                    Ok(SingleShardProbeOutcome::RateLimited) => {
                        rate_limited_hits += 1;
                    }
                    _ => {}
                }
            }
        }

        if let Some((host, shard_id, _)) = best {
            if rate_limited_hits > 0 {
                tracing::warn!(
                    "Cross-shard SGP probe for {puuid} hit {shard_id} while {rate_limited_hits} shard(s) returned 429"
                );
            }
            remember_player_sgp_host(puuid, host, shard_id);
            return TencentShardProbeResult {
                hit: Some((host, shard_id)),
                rate_limited: rate_limited_hits > 0,
                cancelled: false,
            };
        }
    }

    if rate_limited_hits > 0 {
        tracing::warn!(
            "Cross-shard SGP probe for {puuid} saw {rate_limited_hits} HTTP 429 response(s); skipping negative cache"
        );
    } else if !scope_key.is_empty() {
        remember_shard_probe_miss(puuid, scope_key);
    }

    TencentShardProbeResult {
        hit: None,
        rate_limited: rate_limited_hits > 0,
        cancelled: false,
    }
}

#[derive(Deserialize)]
struct RawCrashEnv {
    environment: Option<String>,
}

#[derive(Deserialize)]
struct RawRegionLocale {
    region: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawEntitlements {
    access_token: Option<String>,
}

pub(crate) async fn fetch_sgp_context(
    lcu_http: &Client,
    creds: &LcuCredentials,
) -> Option<(&'static str, String, String)> {
    let base = format!("https://127.0.0.1:{}", creds.port);
    let auth = auth_header(&creds.token);

    let (ent_res, reg_res, env_res) = tokio::join!(
        lcu_http
            .get(format!("{base}/entitlements/v1/token"))
            .header("Authorization", &auth)
            .send(),
        lcu_http
            .get(format!("{base}/riotclient/region-locale"))
            .header("Authorization", &auth)
            .send(),
        lcu_http
            .get(format!("{base}/riotclient/v1/crash-reporting/environment"))
            .header("Authorization", &auth)
            .send(),
    );

    let token = ent_res
        .ok()
        .filter(|r| r.status().is_success())?
        .json::<RawEntitlements>()
        .await
        .ok()?
        .access_token
        .filter(|t| !t.is_empty())?;

    let region = reg_res
        .ok()
        .filter(|r| r.status().is_success())?
        .json::<RawRegionLocale>()
        .await
        .ok()?
        .region
        .unwrap_or_default();

    let environment = match env_res {
        Ok(r) if r.status().is_success() => r
            .json::<RawCrashEnv>()
            .await
            .ok()
            .and_then(|e| e.environment),
        _ => None,
    };

    let host = resolve_sgp_match_history_host(&region, environment.as_deref())?;
    let platform_id = environment
        .filter(|e| !e.trim().is_empty())
        .unwrap_or(region);
    Some((host, token, platform_id.to_ascii_uppercase()))
}

fn val_i64(v: &Value, key: &str) -> i64 {
    v.get(key).and_then(|x| x.as_i64()).unwrap_or(0)
}

fn val_u32(v: &Value, key: &str) -> u32 {
    v.get(key)
        .and_then(|x| {
            x.as_u64().or_else(|| {
                x.as_f64()
                    .filter(|f| f.is_finite() && *f >= 0.0)
                    .map(|f| f.round() as u64)
            })
        })
        .map(|n| n.min(u32::MAX as u64) as u32)
        .unwrap_or(0)
}

fn val_f64(v: &Value, key: &str) -> f64 {
    v.get(key)
        .and_then(|x| x.as_f64().or_else(|| x.as_i64().map(|i| i as f64)))
        .unwrap_or(0.0)
}

fn val_opt_f64(v: &Value, key: &str) -> Option<f64> {
    v.get(key)
        .and_then(|x| x.as_f64().or_else(|| x.as_i64().map(|i| i as f64)))
}

fn val_str(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

/// Parse Tencent/Riot SGP /match-history-query/v1/products/lol/player/{puuid}/SUMMARY payload.
pub fn parse_sgp_match_history(root: &Value) -> Vec<NormalizedMatch> {
    let Some(games) = root.get("games").and_then(|g| g.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(games.len());
    for g in games {
        let Some(json) = g.get("json") else {
            continue;
        };
        let game_id = val_i64(json, "gameId");
        if game_id <= 0 {
            continue;
        }
        let platform_match_id = g
            .get("metadata")
            .map(|m| val_str(m, "match_id"))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                let pid = val_str(json, "platformId");
                if pid.is_empty() { String::new() } else { format!("{pid}_{game_id}") }
            });
        let queue_id = val_i64(json, "queueId");
        let game_creation_ms = val_i64(json, "gameCreation");
        let game_duration_sec = val_u32(json, "gameDuration");
        let game_mode = val_str(json, "gameMode");

        let Some(raw_parts) = json.get("participants").and_then(|p| p.as_array()) else {
            continue;
        };
        let mut participants = Vec::with_capacity(raw_parts.len());
        for p in raw_parts {
            let puuid = val_str(p, "puuid");
            let mut game_name = val_str(p, "riotIdGameName");
            if game_name.is_empty() {
                game_name = val_str(p, "summonerName");
            }
            if game_name.is_empty() {
                game_name = "未知玩家".to_string();
            }
            let tag_line = val_str(p, "riotIdTagline");
            let items = [
                val_u32(p, "item0"),
                val_u32(p, "item1"),
                val_u32(p, "item2"),
                val_u32(p, "item3"),
                val_u32(p, "item4"),
                val_u32(p, "item5"),
                val_u32(p, "item6"),
            ];
            let mut augments = Vec::new();
            for aug_key in [
                "playerAugment1",
                "playerAugment2",
                "playerAugment3",
                "playerAugment4",
                "playerAugment5",
                "playerAugment6",
            ] {
                let id = val_u32(p, aug_key);
                if id > 0 {
                    augments.push(id);
                }
            }
            let immob = p
                .get("challenges")
                .and_then(|c| val_opt_f64(c, "enemyChampionImmobilizations"));
            let heals_ally = val_opt_f64(p, "totalHealsOnTeammates");
            let shield_ally = val_opt_f64(p, "totalDamageShieldedOnTeammates");

            participants.push(NormalizedParticipant {
                puuid,
                game_name,
                tag_line,
                champion_id: val_i64(p, "championId"),
                team_id: val_u32(p, "teamId"),
                win: p.get("win").and_then(|b| b.as_bool()).unwrap_or(false),
                kills: val_u32(p, "kills"),
                deaths: val_u32(p, "deaths"),
                assists: val_u32(p, "assists"),
                champ_level: val_u32(p, "champLevel"),
                damage_to_champions: val_f64(p, "totalDamageDealtToChampions"),
                damage_taken: val_f64(p, "totalDamageTaken"),
                damage_self_mitigated: val_f64(p, "damageSelfMitigated"),
                damage_to_turrets: val_f64(p, "damageDealtToTurrets"),
                time_ccing_others: val_f64(p, "timeCCingOthers"),
                enemy_champion_immobilizations: immob,
                heals_on_teammates: heals_ally,
                shielded_on_teammates: shield_ally,
                gold_earned: val_f64(p, "goldEarned"),
                gold_spent: val_f64(p, "goldSpent"),
                total_time_spent_dead_sec: val_f64(p, "totalTimeSpentDead"),
                spell1_id: {
                    let s = val_u32(p, "spell1Id");
                    if s > 0 { s } else { val_u32(p, "summoner1Id") }
                },
                spell2_id: {
                    let s = val_u32(p, "spell2Id");
                    if s > 0 { s } else { val_u32(p, "summoner2Id") }
                },
                items,
                augments,
                cs: val_u32(p, "totalMinionsKilled") + val_u32(p, "neutralMinionsKilled"),
                vision_score: val_f64(p, "visionScore"),
                damage_to_objectives: val_f64(p, "damageDealtToObjectives"),
                team_position: val_str(p, "teamPosition"),
                penta_kills: val_u32(p, "pentaKills"),
                quadra_kills: val_u32(p, "quadraKills"),
                first_blood_kill: p
                    .get("firstBloodKill")
                    .and_then(|b| b.as_bool())
                    .unwrap_or(false),
                double_kills: val_u32(p, "doubleKills"),
                triple_kills: val_u32(p, "tripleKills"),
                total_heal: val_f64(p, "totalHeal"),
                magic_damage_to_champions: val_f64(p, "magicDamageDealtToChampions"),
                physical_damage_to_champions: val_f64(p, "physicalDamageDealtToChampions"),
                true_damage_to_champions: val_f64(p, "trueDamageDealtToChampions"),
                solo_kills: p.get("challenges").map(|c| val_u32(c, "soloKills")).unwrap_or(0),
                knock_enemy_into_team_and_kill: p
                    .get("challenges")
                    .map(|c| val_u32(c, "knockEnemyIntoTeamAndKill"))
                    .unwrap_or(0),
                kills_near_enemy_turret: p
                    .get("challenges")
                    .map(|c| val_u32(c, "killsNearEnemyTurret"))
                    .unwrap_or(0),
                kills_under_own_turret: p
                    .get("challenges")
                    .map(|c| val_u32(c, "killsUnderOwnTurret"))
                    .unwrap_or(0),
                annual_extras: {
                    let ch = p.get("challenges");
                    let ch_u32 = |key: &str| ch.map(|c| val_u32(c, key)).unwrap_or(0);
                    AnnualParticipantExtras {
                        schema_ver: ANNUAL_EXTRAS_SCHEMA_VER,
                        largest_critical_strike: val_u32(p, "largestCriticalStrike"),
                        longest_time_spent_living: val_u32(p, "longestTimeSpentLiving"),
                        largest_killing_spree: val_u32(p, "largestKillingSpree"),
                        spell1_casts: val_u32(p, "spell1Casts"),
                        spell2_casts: val_u32(p, "spell2Casts"),
                        spell3_casts: val_u32(p, "spell3Casts"),
                        spell4_casts: val_u32(p, "spell4Casts"),
                        summoner1_casts: val_u32(p, "summoner1Casts"),
                        summoner2_casts: val_u32(p, "summoner2Casts"),
                        snowballs_hit: ch_u32("snowballsHit"),
                        skillshots_dodged: ch_u32("skillshotsDodged"),
                        skillshots_hit: ch_u32("skillshotsHit"),
                        survived_single_digit_hp: ch_u32("survivedSingleDigitHpCount"),
                        survived_three_immobilizes: ch_u32("survivedThreeImmobilizesInFight"),
                        outnumbered_kills: ch_u32("outnumberedKills"),
                        multikills_after_aggressive_flash: ch_u32(
                            "multikillsAfterAggressiveFlash",
                        ),
                        flawless_aces: ch_u32("flawlessAces"),
                    }
                },
            });
        }

        if !participants.is_empty() {
            out.push(NormalizedMatch {
                game_id,
                platform_match_id,
                queue_id,
                game_creation_ms,
                game_duration_sec,
                game_mode,
                data_source: DataSourceKind::SgpFull,
                participants,
            });
        }
    }
    out
}

/// Parse LCU /lol-match-history/v1/games/{gameId} detail payload.
/// Strictly uses each participant's stats.win (never teams[].win, which has a dual-true bug in ARAM/KIWI).
pub fn parse_lcu_game_detail(root: &Value) -> Option<NormalizedMatch> {
    let game_id = val_i64(root, "gameId");
    if game_id <= 0 {
        return None;
    }
    let queue_id = val_i64(root, "queueId");
    let game_creation_ms = val_i64(root, "gameCreation");
    let game_duration_sec = val_u32(root, "gameDuration");
    let game_mode = val_str(root, "gameMode");

    let mut id_map: HashMap<i64, (String, String, String)> = HashMap::new();
    if let Some(identities) = root.get("participantIdentities").and_then(|v| v.as_array()) {
        for item in identities {
            let pid = val_i64(item, "participantId");
            if let Some(player) = item.get("player") {
                let puuid = val_str(player, "puuid");
                let mut gname = val_str(player, "gameName");
                if gname.is_empty() {
                    gname = val_str(player, "summonerName");
                }
                if gname.is_empty() {
                    gname = "未知玩家".to_string();
                }
                let tag = val_str(player, "tagLine");
                id_map.insert(pid, (puuid, gname, tag));
            }
        }
    }

    let raw_parts = root.get("participants").and_then(|p| p.as_array())?;
    let mut participants = Vec::with_capacity(raw_parts.len());
    for p in raw_parts {
        let pid = val_i64(p, "participantId");
        let (puuid, game_name, tag_line) = id_map
            .get(&pid)
            .cloned()
            .unwrap_or_else(|| (String::new(), "未知玩家".to_string(), String::new()));
        let stats = p.get("stats").unwrap_or(&Value::Null);

        let items = [
            val_u32(stats, "item0"),
            val_u32(stats, "item1"),
            val_u32(stats, "item2"),
            val_u32(stats, "item3"),
            val_u32(stats, "item4"),
            val_u32(stats, "item5"),
            val_u32(stats, "item6"),
        ];
        let mut augments = Vec::new();
        for aug_key in [
            "playerAugment1",
            "playerAugment2",
            "playerAugment3",
            "playerAugment4",
            "playerAugment5",
            "playerAugment6",
        ] {
            let id = val_u32(stats, aug_key);
            if id > 0 {
                augments.push(id);
            }
        }

        participants.push(NormalizedParticipant {
            puuid,
            game_name,
            tag_line,
            champion_id: val_i64(p, "championId"),
            team_id: val_u32(p, "teamId"),
            // Always derive win from participant stats.win, never teams[].win
            win: stats.get("win").and_then(|b| b.as_bool()).unwrap_or(false),
            kills: val_u32(stats, "kills"),
            deaths: val_u32(stats, "deaths"),
            assists: val_u32(stats, "assists"),
            champ_level: val_u32(stats, "champLevel"),
            damage_to_champions: val_f64(stats, "totalDamageDealtToChampions"),
            damage_taken: val_f64(stats, "totalDamageTaken"),
            damage_self_mitigated: val_f64(stats, "damageSelfMitigated"),
            damage_to_turrets: val_f64(stats, "damageDealtToTurrets"),
            time_ccing_others: val_f64(stats, "timeCCingOthers"),
            // LCU lacks teammate heal/shield & immobilizations -> None triggers masked renormalization
            enemy_champion_immobilizations: None,
            heals_on_teammates: None,
            shielded_on_teammates: None,
            gold_earned: val_f64(stats, "goldEarned"),
            gold_spent: val_f64(stats, "goldSpent"),
            total_time_spent_dead_sec: val_f64(stats, "totalTimeSpentDead"),
            spell1_id: val_u32(p, "spell1Id"),
            spell2_id: val_u32(p, "spell2Id"),
            items,
            augments,
            cs: val_u32(stats, "totalMinionsKilled") + val_u32(stats, "neutralMinionsKilled"),
            vision_score: val_f64(stats, "visionScore"),
            damage_to_objectives: val_f64(stats, "damageDealtToObjectives"),
            team_position: {
                let tl = p.get("timeline");
                let role = tl
                    .and_then(|t| t.get("role").and_then(|r| r.as_str()))
                    .unwrap_or("")
                    .trim()
                    .to_ascii_uppercase();
                let lane = tl
                    .and_then(|t| t.get("lane").and_then(|l| l.as_str()))
                    .unwrap_or("")
                    .trim()
                    .to_ascii_uppercase();
                if role == "DUO_SUPPORT" || role == "SUPPORT" {
                    "UTILITY".to_string()
                } else if role == "DUO_CARRY" {
                    "BOTTOM".to_string()
                } else if lane == "NONE" || lane == "INVALID" {
                    String::new()
                } else {
                    lane
                }
            },
            penta_kills: val_u32(stats, "pentaKills"),
            quadra_kills: val_u32(stats, "quadraKills"),
            first_blood_kill: stats
                .get("firstBloodKill")
                .and_then(|b| b.as_bool())
                .unwrap_or(false),
            double_kills: val_u32(stats, "doubleKills"),
            triple_kills: val_u32(stats, "tripleKills"),
            total_heal: val_f64(stats, "totalHeal"),
            magic_damage_to_champions: val_f64(stats, "magicDamageDealtToChampions"),
            physical_damage_to_champions: val_f64(stats, "physicalDamageDealtToChampions"),
            true_damage_to_champions: val_f64(stats, "trueDamageDealtToChampions"),
            solo_kills: 0,
            knock_enemy_into_team_and_kill: 0,
            kills_near_enemy_turret: 0,
            kills_under_own_turret: 0,
            annual_extras: AnnualParticipantExtras::default(),
        });
    }

    if participants.is_empty() {
        return None;
    }

    Some(NormalizedMatch {
        game_id,
        platform_match_id: String::new(),
        queue_id,
        game_creation_ms,
        game_duration_sec,
        game_mode,
        data_source: DataSourceKind::LcuDetailFallback,
        participants,
    })
}

struct SgpFetchOptions {
    start_index: usize,
    max_pages: usize,
    stop_on_known_page: bool,
    page_size: Option<usize>,
}

#[allow(clippy::too_many_arguments)]
async fn fetch_via_sgp(
    sgp_http: &Client,
    sgp_cursors: &RwLock<HashMap<(String, String), SgpTagCursor>>,
    sgp_host: &str,
    bearer_token: &str,
    storage: &std::sync::Arc<MatchStorage>,
    puuid: &str,
    queue_filter: &str,
    opts: SgpFetchOptions,
) -> Result<(Vec<NormalizedMatch>, bool), String> {
    let SgpFetchOptions {
        start_index,
        max_pages,
        stop_on_known_page,
        page_size,
    } = opts;

    let mut collected = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut any_can_load_more = false;
    let is_load_more = start_index > 0;

    let sgp_page_size: usize = page_size.unwrap_or(40).clamp(10, 40);
    for (_qid_opt, tag) in sgp_tags_for_filter(queue_filter) {
        let tag_key = tag.unwrap_or("all").to_string();
        let cursor_key = (puuid.to_string(), tag_key);
        let prev_cursor = {
            let map = sgp_cursors.read().await;
            map.get(&cursor_key).cloned().unwrap_or_default()
        };

        // When paginating deeper, skip tags already known to be exhausted
        if is_load_more && prev_cursor.exhausted {
            continue;
        }

        let tag_base_offset = if is_load_more {
            prev_cursor.next_offset
        } else {
            0
        };

        let mut last_offset_reached = tag_base_offset;
        let mut tag_exhausted = prev_cursor.exhausted && !is_load_more;

        for page in 0..max_pages.max(1) {
            let offset = tag_base_offset + page * sgp_page_size;
            let mut url = format!(
                "{sgp_host}/match-history-query/v1/products/lol/player/{puuid}/SUMMARY?startIndex={offset}&count={sgp_page_size}"
            );
            if let Some(t) = tag {
                url.push_str("&tag=");
                url.push_str(t);
            }

            let resp = sgp_http
                .get(&url)
                .header("Authorization", format!("Bearer {bearer_token}"))
                .send()
                .await
                .map_err(|e| format!("SGP request error: {e}"))?;

            if !resp.status().is_success() {
                if !collected.is_empty() {
                    break;
                }
                return Err(format!("SGP HTTP {}", resp.status()));
            }

            let raw_bytes = resp
                .bytes()
                .await
                .map_err(|e| format!("SGP body read error: {e}"))?;
            let check_known_flag = stop_on_known_page && page > 0;
            let st_parse = std::sync::Arc::clone(storage);
            let (page_games, all_known) = tokio::task::spawn_blocking(move || {
                let _prio = crate::ocr::BgThreadPriorityGuard::enter();
                let val: Value = serde_json::from_slice(&raw_bytes)
                    .map_err(|e| format!("SGP JSON parse error: {e}"))?;
                let games = parse_sgp_match_history(&val);
                let all_known = if check_known_flag && !games.is_empty() {
                    let page_ids: Vec<i64> = games.iter().map(|m| m.game_id).collect();
                    st_parse.are_all_known_sgp(&page_ids)
                } else {
                    false
                };
                Ok::<_, String>((games, all_known))
            })
            .await
            .map_err(|e| format!("SGP parse task failed: {e}"))??;

            let page_len = page_games.len();
            last_offset_reached = offset + page_len;

            for m in page_games {
                if seen_ids.insert(m.game_id) {
                    collected.push(m);
                }
            }

            if page_len < sgp_page_size {
                tag_exhausted = true;
                break;
            }
            if all_known {
                break;
            }
            tokio::time::sleep(Duration::from_millis(80)).await;
        }

        // Persist monotonic cursor progress per (puuid, tag)
        let next_offset = prev_cursor.next_offset.max(last_offset_reached);
        {
            let mut map = sgp_cursors.write().await;
            map.insert(
                cursor_key,
                SgpTagCursor {
                    next_offset,
                    exhausted: tag_exhausted,
                },
            );
        }
        if !tag_exhausted {
            any_can_load_more = true;
        }
    }

    Ok((collected, any_can_load_more))
}

async fn fetch_via_lcu_fallback(
    lcu_http: &Client,
    creds: &LcuCredentials,
    storage: &std::sync::Arc<MatchStorage>,
    puuid: &str,
) -> Result<Vec<NormalizedMatch>, String> {
    let base = format!("https://127.0.0.1:{}", creds.port);
    let auth = auth_header(&creds.token);

    let list_url = format!(
        "{base}/lol-match-history/v1/products/lol/{puuid}/matches?begIndex=0&endIndex=19"
    );
    let resp = lcu_http
        .get(&list_url)
        .header("Authorization", &auth)
        .send()
        .await
        .map_err(|e| format!("LCU match list error: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("LCU match list HTTP {}", resp.status()));
    }
    let list_bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("LCU match list body error: {e}"))?;
    let st_list = std::sync::Arc::clone(storage);
    let game_ids: Vec<i64> = tokio::task::spawn_blocking(move || {
        let _prio = crate::ocr::BgThreadPriorityGuard::enter();
        let root: Value = serde_json::from_slice(&list_bytes)
            .map_err(|e| format!("LCU match list JSON error: {e}"))?;
        let ids = root
            .get("games")
            .and_then(|g| g.get("games"))
            .and_then(|a| a.as_array())
            .map(|arr| {
                arr.iter()
                    .map(|item| val_i64(item, "gameId"))
                    .filter(|&id| id > 0 && st_list.existing_source(id).is_none())
                    .collect()
            })
            .unwrap_or_default();
        Ok::<_, String>(ids)
    })
    .await
    .map_err(|e| format!("LCU list parse task failed: {e}"))??;

    // Fetch missing game details in bounded batches of 3 to avoid LCU 429 rate-limiting
    let mut fetched = Vec::new();
    for chunk in game_ids.chunks(3) {
        let mut futs = Vec::with_capacity(chunk.len());
        for &gid in chunk {
            let url = format!("{base}/lol-match-history/v1/games/{gid}");
            let auth_c = auth.clone();
            futs.push(async move {
                let r = lcu_http
                    .get(&url)
                    .header("Authorization", &auth_c)
                    .send()
                    .await
                    .ok()?;
                if !r.status().is_success() {
                    return None;
                }
                let body = r.bytes().await.ok()?;
                tokio::task::spawn_blocking(move || {
                    let _prio = crate::ocr::BgThreadPriorityGuard::enter();
                    let val: Value = serde_json::from_slice(&body).ok()?;
                    parse_lcu_game_detail(&val)
                })
                .await
                .ok()
                .flatten()
            });
        }
        let batch = futures_util::future::join_all(futs).await;
        for m in batch.into_iter().flatten() {
            fetched.push(m);
        }
    }

    Ok(fetched)
}

pub fn build_participant_scoring_inputs(m: &NormalizedMatch) -> Vec<ParticipantMatchStats> {
    m.participants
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
        .collect()
}

fn score_match(
    m: &NormalizedMatch,
    target_puuid: &str,
    catalog: &DDragonCatalog,
) -> Option<ScoredMatchItem> {
    let stats_list = build_participant_scoring_inputs(m);

    let scores = score_match_participants(m.queue_id, &stats_list, catalog);
    let mut scored_participants = Vec::with_capacity(m.participants.len());
    let mut me: Option<ScoredParticipant> = None;

    for (p, sc) in m.participants.iter().zip(scores) {
        let sp = ScoredParticipant {
            participant: p.clone(),
            score: sc,
        };
        if p.puuid == target_puuid {
            me = Some(sp.clone());
        }
        scored_participants.push(sp);
    }

    let me = me?;
    Some(ScoredMatchItem {
        game_id: m.game_id,
        platform_match_id: m.platform_match_id.clone(),
        queue_id: m.queue_id,
        game_creation_ms: m.game_creation_ms,
        game_duration_sec: m.game_duration_sec,
        game_mode: m.game_mode.clone(),
        is_remake: m.game_duration_sec < 300,
        data_source: m.data_source,
        me,
        participants: scored_participants,
        insights: Vec::new(),
    })
}

pub fn ranked_tier_to_numeric(tier: &str, division: &str, lp: i32) -> Option<f64> {
    let base: f64 = match tier.to_ascii_uppercase().as_str() {
        "IRON" => 400.0,
        "BRONZE" => 800.0,
        "SILVER" => 1200.0,
        "GOLD" => 1600.0,
        "PLATINUM" => 2000.0,
        "EMERALD" => 2400.0,
        "DIAMOND" => 2800.0,
        "MASTER" => return Some(3200.0 + (lp.clamp(0, 600) as f64) * 0.5),
        "GRANDMASTER" => return Some(3450.0 + (lp.clamp(0, 800) as f64) * 0.4),
        "CHALLENGER" => return Some(3700.0 + (lp.clamp(0, 1200) as f64) * 0.35),
        _ => return None,
    };
    let div_offset: f64 = match division.to_ascii_uppercase().as_str() {
        "IV" => 0.0,
        "III" => 100.0,
        "II" => 200.0,
        "I" => 300.0,
        _ => 150.0,
    };
    Some(base + div_offset + (lp.clamp(0, 100) as f64))
}

pub fn numeric_to_tier_label(score: f64) -> String {
    if score >= 3650.0 {
        return "最强王者".to_string();
    }
    if score >= 3400.0 {
        return "傲世宗师".to_string();
    }
    if score >= 3200.0 {
        return "超凡大师".to_string();
    }
    let tiers = [
        (2800.0, "璀璨钻石"),
        (2400.0, "流光翡翠"),
        (2000.0, "华贵铂金"),
        (1600.0, "荣耀黄金"),
        (1200.0, "不屈白银"),
        (800.0, "英勇黄铜"),
        (400.0, "坚韧黑铁"),
    ];
    for (floor, name) in tiers {
        if score >= floor {
            let offset = score - floor;
            let div = if offset >= 300.0 {
                "I"
            } else if offset >= 200.0 {
                "II"
            } else if offset >= 100.0 {
                "III"
            } else {
                "IV"
            };
            return format!("{name} {div}");
        }
    }
    "坚韧黑铁 IV".to_string()
}

async fn fetch_friend_puuids(lcu_http: &Client, creds: &LcuCredentials) -> HashSet<String> {
    let url = format!("https://127.0.0.1:{}/lol-chat/v1/friends", creds.port);
    let auth = auth_header(&creds.token);
    let Ok(resp) = lcu_http.get(&url).header("Authorization", &auth).send().await else {
        return HashSet::new();
    };
    if !resp.status().is_success() {
        return HashSet::new();
    }
    let Ok(val) = resp.json::<Value>().await else {
        return HashSet::new();
    };
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|f| f.get("puuid").and_then(|p| p.as_str()).map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

fn tier_to_zh(tier: &str) -> String {
    match tier.to_ascii_uppercase().as_str() {
        "CHALLENGER" => "最强王者",
        "GRANDMASTER" => "傲世宗师",
        "MASTER" => "超凡大师",
        "DIAMOND" => "璀璨钻石",
        "EMERALD" => "流光翡翠",
        "PLATINUM" => "华贵铂金",
        "GOLD" => "荣耀黄金",
        "SILVER" => "不屈白银",
        "BRONZE" => "英勇黄铜",
        "IRON" => "坚韧黑铁",
        _ => "未定级",
    }
    .to_string()
}

async fn fetch_player_ranked_summary(
    lcu_http: &Client,
    creds: &LcuCredentials,
    puuid: &str,
) -> Option<PlayerRankedSummary> {
    let url = format!(
        "https://127.0.0.1:{}/lol-ranked/v1/ranked-stats/{puuid}",
        creds.port
    );
    let auth = auth_header(&creds.token);
    let resp = lcu_http
        .get(&url)
        .header("Authorization", &auth)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let root: Value = resp.json().await.ok()?;
    let queues = root.get("queues").and_then(|q| q.as_array())?;
    let mut summary = PlayerRankedSummary::default();
    for q in queues {
        let qtype = val_str(q, "queueType");
        let tier = val_str(q, "tier");
        if tier.is_empty() || tier.eq_ignore_ascii_case("NONE") || tier.eq_ignore_ascii_case("UNRANKED") {
            continue;
        }
        let division = val_str(q, "division");
        let lp = val_i64(q, "leaguePoints") as i32;
        let wins = val_u32(q, "wins");
        let losses = val_u32(q, "losses");
        let div_clean = if matches!(tier.to_ascii_uppercase().as_str(), "MASTER" | "GRANDMASTER" | "CHALLENGER") {
            String::new()
        } else {
            division
        };
        let brief = QueueRankBrief {
            tier_zh: tier_to_zh(&tier),
            tier,
            division: div_clean,
            lp,
            wins,
            losses,
        };
        if qtype == "RANKED_SOLO_5x5" {
            summary.solo = Some(brief);
        } else if qtype == "RANKED_FLEX_SR" {
            summary.flex = Some(brief);
        }
    }
    Some(summary)
}

/// Pure parser for `/lol-ranked/v1/ranked-stats/{puuid}` JSON into a `RankedCacheEntry`.
/// Priority cascade (zero extra API calls):
/// 1. Current-split Solo/Duo (`solo_current`) with actual SoloQ game count for placement-weight damping
/// 2. Previous-season Solo/Duo or highestPreviousSeasonEndTier (`solo_prev`, -60 seasonal drift)
/// 3. Current-split Flex (`flex_current`, additive -120 offset instead of distorted *0.96 scaling)
/// 4. Previous-season Flex (`flex_prev`, additive -180 offset)
pub fn parse_ranked_stats_to_cache(puuid: &str, root: &Value, now: i64) -> RankedCacheEntry {
    let queues = root.get("queues").and_then(|q| q.as_array());

    let mut solo_curr: Option<(String, String, i32, f64, u32)> = None;
    let mut solo_prev: Option<(String, String, f64)> = None;
    let mut flex_curr: Option<(String, String, i32, f64, u32)> = None;
    let mut flex_prev: Option<(String, String, f64)> = None;

    if let Some(arr) = queues {
        for q in arr {
            let qtype = val_str(q, "queueType");
            let tier = val_str(q, "tier");
            let division = val_str(q, "division");
            let lp = val_i64(q, "leaguePoints") as i32;
            let games = val_u32(q, "wins").saturating_add(val_u32(q, "losses"));
            let prev_tier = val_str(q, "previousSeasonEndTier");
            let prev_div = val_str(q, "previousSeasonEndDivision");

            if qtype == "RANKED_SOLO_5x5" {
                if let Some(num) = ranked_tier_to_numeric(&tier, &division, lp) {
                    solo_curr = Some((tier, division, lp, num, games));
                }
                if let Some(pnum) = ranked_tier_to_numeric(&prev_tier, &prev_div, 25) {
                    solo_prev = Some((prev_tier, prev_div, (pnum - 60.0).max(400.0)));
                }
            } else if qtype == "RANKED_FLEX_SR" {
                if let Some(num) = ranked_tier_to_numeric(&tier, &division, lp) {
                    flex_curr = Some((tier, division, lp, (num - 120.0).max(400.0), games));
                }
                if let Some(pnum) = ranked_tier_to_numeric(&prev_tier, &prev_div, 25) {
                    flex_prev = Some((prev_tier, prev_div, (pnum - 180.0).max(400.0)));
                }
            }
        }
    }

    if solo_prev.is_none() {
        let hp_tier = val_str(root, "highestPreviousSeasonEndTier");
        let hp_div = val_str(root, "highestPreviousSeasonEndDivision");
        if let Some(pnum) = ranked_tier_to_numeric(&hp_tier, &hp_div, 25) {
            solo_prev = Some((hp_tier, hp_div, (pnum - 80.0).max(400.0)));
        }
    }

    if let Some((tier, division, lp, num, games)) = solo_curr {
        RankedCacheEntry {
            puuid: puuid.to_string(),
            tier,
            division,
            lp,
            numeric_score: Some(num),
            fetched_at_ms: now,
            games,
            source_kind: "solo_current".to_string(),
        }
    } else if let Some((tier, division, num)) = solo_prev {
        RankedCacheEntry {
            puuid: puuid.to_string(),
            tier,
            division,
            lp: 0,
            numeric_score: Some(num),
            fetched_at_ms: now,
            games: 0,
            source_kind: "solo_prev".to_string(),
        }
    } else if let Some((tier, division, lp, num, games)) = flex_curr {
        RankedCacheEntry {
            puuid: puuid.to_string(),
            tier,
            division,
            lp,
            numeric_score: Some(num),
            fetched_at_ms: now,
            games,
            source_kind: "flex_current".to_string(),
        }
    } else if let Some((tier, division, num)) = flex_prev {
        RankedCacheEntry {
            puuid: puuid.to_string(),
            tier,
            division,
            lp: 0,
            numeric_score: Some(num),
            fetched_at_ms: now,
            games: 0,
            source_kind: "flex_prev".to_string(),
        }
    } else {
        RankedCacheEntry {
            puuid: puuid.to_string(),
            tier: "UNRANKED".to_string(),
            division: String::new(),
            lp: 0,
            numeric_score: None,
            fetched_at_ms: now,
            games: 0,
            source_kind: "unranked".to_string(),
        }
    }
}

async fn fetch_and_cache_ranked_tier(
    lcu_http: &Client,
    creds: &LcuCredentials,
    storage: &MatchStorage,
    puuid: &str,
) -> Option<RankedCacheEntry> {
    let now = now_ms() as i64;
    let url = format!(
        "https://127.0.0.1:{}/lol-ranked/v1/ranked-stats/{puuid}",
        creds.port
    );
    let auth = auth_header(&creds.token);
    let resp = lcu_http
        .get(&url)
        .header("Authorization", &auth)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let root: Value = resp.json().await.ok()?;
    let entry = parse_ranked_stats_to_cache(puuid, &root, now);
    let _ = storage.upsert_ranked_cache(&entry);
    Some(entry)
}

/// Anchor weight balancing source reliability & SoloQ sample size:
/// - 5-game placement Bronze ARAM-main gets ~0.44 weight vs ~0.88 for a 100-game SoloQ main
/// - Previous-season SoloQ gets 0.50 weight (recovers ~40-60% of ARAM-only unranked lobbies)
/// - Flex gets reduced weight + additive offset
fn anchor_reliability_weight(entry: &RankedCacheEntry) -> f64 {
    let sample_factor = |games: u32| -> f64 {
        if games == 0 {
            0.55 // legacy cache without games count
        } else {
            let g = games as f64;
            0.30 + 0.70 * (g / (g + 20.0))
        }
    };
    match entry.source_kind.as_str() {
        "solo_current" => sample_factor(entry.games),
        "solo_prev" => 0.50,
        "flex_current" => 0.52 * sample_factor(entry.games),
        "flex_prev" => 0.30,
        "legacy" => 0.60,
        _ => 0.45,
    }
}

/// Weighted quantile (e.g. q = 0.55 counters asymmetric downward SoloQ placement bias in ARAM lobbies
/// while staying immune to extreme high/low outliers).
fn weighted_quantile(samples: &[(f64, f64)], q: f64) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total_w: f64 = sorted.iter().map(|(_, w)| *w).sum();
    if total_w <= 1e-9 {
        return sorted[sorted.len() / 2].0;
    }
    let target = total_w * q.clamp(0.05, 0.95);
    let mut acc = 0.0;
    for &(val, w) in &sorted {
        acc += w;
        if acc >= target {
            return val;
        }
    }
    sorted.last().map(|x| x.0).unwrap_or(0.0)
}

/// Robust per-game lobby score: asymmetric Huber M-estimator initialized at weighted 55th percentile.
/// Downweights low-tail placement outliers more aggressively than upper-half anchors because
/// dedicated ARAM players routinely sit under-ranked in SoloQ, whereas players rarely fluke high SoloQ tiers.
fn robust_game_lobby_score(samples: &[(f64, f64)]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    if samples.len() == 1 {
        return samples[0].0;
    }
    let mut loc = weighted_quantile(samples, 0.55);
    for _ in 0..6 {
        let mut num = 0.0;
        let mut den = 0.0;
        for &(x, base_w) in samples {
            let r = x - loc;
            // Tighter delta (260) on downward outliers (e.g. 5-game Bronze in Emerald lobby),
            // wider delta (420) on upward anchors
            let delta = if r < 0.0 { 260.0 } else { 420.0 };
            let huber = if r.abs() <= delta {
                1.0
            } else {
                delta / r.abs()
            };
            let w = base_w * huber;
            num += w * x;
            den += w;
        }
        if den <= 1e-9 {
            break;
        }
        loc = num / den;
    }
    loc
}

/// Pure statistical core of Haidou Hidden MMR v2:
/// - Per-game lobby estimation (eliminates flat co-player pooling bias!)
/// - Recency decay (0.95^game_idx) + per-game anchor reliability weight
/// - Empirical-Bayes shrunk winrate + pure-performance Elo offset (bounded ±180)
/// - Honest between-game weighted CI & confidence tier
#[allow(clippy::too_many_arguments)]
pub fn compute_haidou_mmr_core(
    target_puuid: &str,
    valid_games: &[&NormalizedMatch],
    excluded_premades: &HashSet<String>,
    anchor_map: &HashMap<String, RankedCacheEntry>,
    pending_lookups: usize,
    total_coplayers: usize,
    recent_kiwi_wins: usize,
    recent_kiwi_games: usize,
    recent_kiwi_perf_score: Option<f64>,
) -> HaidouMmrEstimate {
    if valid_games.len() < 5 {
        return HaidouMmrEstimate {
            available: false,
            estimated_score: None,
            confidence_half_width: None,
            tier_label: None,
            valid_kiwi_games: valid_games.len(),
            total_coplayers,
            ranked_anchors: 0,
            coverage_pct: 0.0,
            pending_lookups,
            reason: format!(
                "有效海斗样本 {}/5 场，不足 5 场不反推隐藏分",
                valid_games.len()
            ),
            lobby_baseline_score: None,
            performance_delta: 0,
            solo_anchors: 0,
            prev_season_anchors: 0,
            party_game_pct: 0.0,
            confidence_level: "insufficient".to_string(),
        };
    }

    let mut unique_ranked_puuids: HashSet<&str> = HashSet::new();
    let mut solo_anchors = 0usize;
    let mut prev_season_anchors = 0usize;
    let mut party_games = 0usize;

    // Per-game lobby scores: (game_lobby_score, game_weight)
    let mut game_estimates: Vec<(f64, f64)> = Vec::new();

    for (g_idx, m) in valid_games.iter().enumerate() {
        let my_team_id = m
            .participants
            .iter()
            .find(|p| p.puuid == target_puuid)
            .map(|p| p.team_id)
            .unwrap_or(0);

        let premade_count_in_game = m
            .participants
            .iter()
            .filter(|p| {
                p.team_id == my_team_id
                    && p.puuid != target_puuid
                    && excluded_premades.contains(&p.puuid)
            })
            .count();
        let is_party_game = premade_count_in_game >= 1;
        if is_party_game {
            party_games += 1;
        }

        let mut samples: Vec<(f64, f64)> = Vec::new();
        let mut sum_w = 0.0;

        for p in &m.participants {
            if p.puuid.is_empty()
                || p.puuid == target_puuid
                || excluded_premades.contains(&p.puuid)
            {
                continue;
            }
            if let Some(entry) = anchor_map.get(&p.puuid) {
                if let Some(sc) = entry.numeric_score {
                    if unique_ranked_puuids.insert(p.puuid.as_str()) {
                        match entry.source_kind.as_str() {
                            "solo_current" => solo_anchors += 1,
                            "solo_prev" | "flex_prev" => prev_season_anchors += 1,
                            _ => {}
                        }
                    }
                    let role_mult = if p.team_id != my_team_id {
                        1.0 // Opponent reflects matchmade lobby level most cleanly
                    } else if is_party_game {
                        0.75
                    } else {
                        0.90
                    };
                    let w = anchor_reliability_weight(entry) * role_mult;
                    samples.push((sc, w));
                    sum_w += w;
                }
            }
        }

        if !samples.is_empty() {
            let lobby_g = robust_game_lobby_score(&samples);
            let recency = 0.95_f64.powi(g_idx as i32);
            let reliability = (sum_w / 1.6).clamp(0.25, 1.0);
            game_estimates.push((lobby_g, recency * reliability));
        }
    }

    let ranked_anchors = unique_ranked_puuids.len();
    let coverage_pct = if total_coplayers > 0 {
        ((ranked_anchors as f64) / (total_coplayers as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };
    let party_game_pct = if !valid_games.is_empty() {
        ((party_games as f64) / (valid_games.len() as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };

    if ranked_anchors < 6 || game_estimates.len() < 3 {
        return HaidouMmrEstimate {
            available: false,
            estimated_score: None,
            confidence_half_width: None,
            tier_label: None,
            valid_kiwi_games: valid_games.len(),
            total_coplayers,
            ranked_anchors,
            coverage_pct,
            pending_lookups,
            reason: if pending_lookups > 0 {
                format!(
                    "已采 {ranked_anchors} 个排位锚点（覆盖 {} 局，剩余 {pending_lookups} 人限流队列待补采，再次刷新继续）",
                    game_estimates.len()
                )
            } else {
                format!(
                    "同局非好友排位锚点仅 {ranked_anchors} 个（覆盖 {} 局，需 ≥6 锚点且 ≥3 局），保持空态",
                    game_estimates.len()
                )
            },
            lobby_baseline_score: None,
            performance_delta: 0,
            solo_anchors,
            prev_season_anchors,
            party_game_pct,
            confidence_level: "insufficient".to_string(),
        };
    }

    // Weighted aggregation across games + Kish effective sample size
    let w_sum: f64 = game_estimates.iter().map(|(_, w)| *w).sum();
    let w_sq_sum: f64 = game_estimates.iter().map(|(_, w)| w * w).sum();
    let n_eff = if w_sq_sum > 1e-9 {
        (w_sum * w_sum) / w_sq_sum
    } else {
        game_estimates.len() as f64
    };

    // Robust cross-game mean (trimmed / Huber over per-game lobby scores)
    let lobby_baseline = robust_game_lobby_score(&game_estimates);

    // Weighted between-game standard error for honest 90% CI
    let weighted_var = game_estimates
        .iter()
        .map(|(x, w)| w * (x - lobby_baseline).powi(2))
        .sum::<f64>()
        / w_sum.max(1e-9);
    // Add minimum floor variance (180^2) so lucky small samples don't claim fake ±35 precision
    let eff_sd = (weighted_var.max(180.0_f64.powi(2))).sqrt();
    let std_err = eff_sd / n_eff.max(1.0).sqrt();
    let ci90 = (1.645 * std_err).round().clamp(45.0, 260.0) as i32;

    // Empirical-Bayes shrunk Winrate + Performance Elo Offset
    let delta_wr = if recent_kiwi_games >= 5 {
        let wr_shrunk = ((recent_kiwi_wins as f64) + 6.0) / ((recent_kiwi_games as f64) + 12.0);
        let odds = (wr_shrunk / (1.0 - wr_shrunk)).clamp(0.25, 4.0);
        (400.0 * odds.log10() * 0.55).clamp(-150.0, 150.0)
    } else {
        0.0
    };
    let delta_perf = match recent_kiwi_perf_score {
        Some(perf) if recent_kiwi_games >= 5 => {
            let n = recent_kiwi_games as f64;
            ((perf - 7.00) * 60.0 * (n / (n + 10.0))).clamp(-65.0, 65.0)
        }
        _ => 0.0,
    };
    let performance_delta = (delta_wr + delta_perf).clamp(-180.0, 180.0).round() as i32;
    let final_score = (lobby_baseline + (performance_delta as f64)).clamp(400.0, 4200.0);

    let confidence_level = if n_eff >= 9.0 && ranked_anchors >= 24 && ci90 <= 115 {
        "high"
    } else if n_eff >= 5.0 && ranked_anchors >= 12 {
        "medium"
    } else {
        "low"
    }
    .to_string();

    let tier_label = format!("约 {} 局", numeric_to_tier_label(final_score));

    let mut detail_parts = vec![format!(
        "对局锚点基线 {} + 近期战绩/表现修正 {:+}",
        lobby_baseline.round() as i32,
        performance_delta
    )];
    detail_parts.push(format!(
        "覆盖 {}/{} 局 · {} 有效锚点（现季单排 {} / 往季补全 {}）",
        game_estimates.len(),
        valid_games.len(),
        ranked_anchors,
        solo_anchors,
        prev_season_anchors
    ));
    if party_game_pct >= 40.0 {
        detail_parts.push(format!(
            "近 {} 局组排占比 {:.0}%，分值含车队匹配强度",
            valid_games.len(),
            party_game_pct
        ));
    }
    if pending_lookups > 0 {
        detail_parts.push(format!("另有 {pending_lookups} 人可再次刷新补采"));
    }

    HaidouMmrEstimate {
        available: true,
        estimated_score: Some(final_score.round() as i32),
        confidence_half_width: Some(ci90),
        tier_label: Some(tier_label),
        valid_kiwi_games: valid_games.len(),
        total_coplayers,
        ranked_anchors,
        coverage_pct,
        pending_lookups,
        reason: detail_parts.join(" ｜ "),
        lobby_baseline_score: Some(lobby_baseline.round() as i32),
        performance_delta,
        solo_anchors,
        prev_season_anchors,
        party_game_pct,
        confidence_level,
    }
}

async fn estimate_haidou_mmr(
    lcu_http: &Client,
    creds: Option<&LcuCredentials>,
    storage: &MatchStorage,
    target_puuid: &str,
    is_self: bool,
    kiwi_matches: &[NormalizedMatch],
    recent_kiwi_perf_score: Option<f64>,
) -> HaidouMmrEstimate {
    // Sample up to 20 recent valid KIWI games for per-game lobby aggregation
    let valid_games: Vec<&NormalizedMatch> = kiwi_matches
        .iter()
        .filter(|m| m.game_duration_sec >= 300)
        .take(20)
        .collect();

    // Compute player's own recent KIWI win rate (up to 30 valid games) for EB Elo adjustment
    let mut recent_kiwi_wins = 0usize;
    let mut recent_kiwi_games = 0usize;
    for m in kiwi_matches.iter().filter(|m| m.game_duration_sec >= 300).take(30) {
        if let Some(me) = m.participants.iter().find(|p| p.puuid == target_puuid) {
            recent_kiwi_games += 1;
            if me.win {
                recent_kiwi_wins += 1;
            }
        }
    }

    if valid_games.len() < 5 {
        return compute_haidou_mmr_core(
            target_puuid,
            &valid_games,
            &HashSet::new(),
            &HashMap::new(),
            0,
            0,
            recent_kiwi_wins,
            recent_kiwi_games,
            recent_kiwi_perf_score,
        );
    }

    // Exclude premades: for self, combine local LCU friend list + recurring teammates;
    // for other players, NEVER use the local user's friend list — infer their premade via >=3 same-team games.
    let mut excluded_premades: HashSet<String> = if is_self {
        if let Some(c) = creds {
            fetch_friend_puuids(lcu_http, c).await
        } else {
            HashSet::new()
        }
    } else {
        HashSet::new()
    };

    let mut same_team_counts: HashMap<String, usize> = HashMap::new();
    for m in kiwi_matches.iter().filter(|m| m.game_duration_sec >= 300).take(60) {
        if let Some(me) = m.participants.iter().find(|p| p.puuid == target_puuid) {
            for p in &m.participants {
                if p.team_id == me.team_id && !p.puuid.is_empty() && p.puuid != target_puuid {
                    *same_team_counts.entry(p.puuid.clone()).or_default() += 1;
                }
            }
        }
    }
    for (p_id, cnt) in same_team_counts {
        if cnt >= 3 {
            excluded_premades.insert(p_id);
        }
    }

    // Collect co-players ordered newest-game first so limited lookups maximize recent-game coverage
    let mut coplayers: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for m in &valid_games {
        for p in &m.participants {
            if p.puuid.is_empty()
                || p.puuid == target_puuid
                || excluded_premades.contains(&p.puuid)
            {
                continue;
            }
            if seen.insert(p.puuid.clone()) {
                coplayers.push(p.puuid.clone());
            }
        }
    }

    let min_ts = (now_ms() as i64) - RANKED_CACHE_TTL_MS;
    let mut anchor_map: HashMap<String, RankedCacheEntry> = HashMap::new();
    let mut uncached: Vec<String> = Vec::new();

    for cp in &coplayers {
        if let Some(cached) = storage.get_ranked_cache(cp, min_ts) {
            // Re-fetch legacy UNRANKED entries once so we can harvest previousSeasonEndTier & SoloQ games!
            if cached.source_kind == "legacy" && cached.numeric_score.is_none() {
                uncached.push(cp.clone());
            } else {
                anchor_map.insert(cp.clone(), cached);
            }
        } else {
            uncached.push(cp.clone());
        }
    }

    let mut fetched_now = 0usize;
    if let Some(c) = creds {
        for cp in uncached.iter().take(MAX_UNCACHED_RANKED_LOOKUPS_PER_SYNC) {
            if fetched_now > 0 {
                // Localhost LCU gentle pacing (140ms spacing, ~7 req/s)
                tokio::time::sleep(Duration::from_millis(140)).await;
            }
            fetched_now += 1;
            if let Some(entry) = fetch_and_cache_ranked_tier(lcu_http, c, storage, cp).await {
                anchor_map.insert(cp.clone(), entry);
            }
        }
    }

    let pending_lookups = uncached.len().saturating_sub(fetched_now);
    compute_haidou_mmr_core(
        target_puuid,
        &valid_games,
        &excluded_premades,
        &anchor_map,
        pending_lookups,
        coplayers.len(),
        recent_kiwi_wins,
        recent_kiwi_games,
        recent_kiwi_perf_score,
    )
}

fn compute_recent_profile_stats(
    queue_filter: &str,
    scored_matches: &[ScoredMatchItem],
    target_puuid: &str,
    catalog: &DDragonCatalog,
    hex_data: &HexDataSnapshot,
) -> RecentProfileStats {
    let valid: Vec<&ScoredMatchItem> = scored_matches
        .iter()
        .filter(|m| !m.is_remake)
        .take(AGGREGATION_WINDOW)
        .collect();

    let n = valid.len();
    if n == 0 {
        return RecentProfileStats::default();
    }

    let mut wins = 0usize;
    let mut losses = 0usize;
    let mut blue_wins = 0usize;
    let mut blue_losses = 0usize;
    let mut red_wins = 0usize;
    let mut red_losses = 0usize;

    let mut kills_sum = 0.0;
    let mut deaths_sum = 0.0;
    let mut assists_sum = 0.0;
    let mut kp_sum = 0.0;
    let mut dmg_share_sum = 0.0;
    let mut tank_share_sum = 0.0;
    let mut gold_share_sum = 0.0;
    let mut cs_per_min_sum = 0.0;
    let mut vis_per_min_sum = 0.0;

    #[derive(Default)]
    struct ChampAcc {
        games: usize,
        wins: usize,
        kills: f64,
        deaths: f64,
        assists: f64,
        score_sum: f64,
        score_cnt: usize,
    }
    let mut champ_acc: HashMap<i64, ChampAcc> = HashMap::new();
    // teammate puuid -> (game_name, tag_line, games, wins)
    let mut mate_acc: HashMap<String, (String, String, usize, usize)> = HashMap::new();

    for m in &valid {
        let me = &m.me.participant;
        if me.win {
            wins += 1;
            if me.team_id == 100 {
                blue_wins += 1;
            } else {
                red_wins += 1;
            }
        } else {
            losses += 1;
            if me.team_id == 100 {
                blue_losses += 1;
            } else {
                red_losses += 1;
            }
        }

        kills_sum += me.kills as f64;
        deaths_sum += me.deaths as f64;
        assists_sum += me.assists as f64;

        let mins = (m.game_duration_sec as f64 / 60.0).max(1.0);
        cs_per_min_sum += (me.cs as f64) / mins;
        vis_per_min_sum += me.vision_score.max(0.0) / mins;

        let teammates: Vec<&NormalizedParticipant> = m
            .participants
            .iter()
            .map(|sp| &sp.participant)
            .filter(|p| p.team_id == me.team_id)
            .collect();

        let team_dmg: f64 = teammates.iter().map(|p| p.damage_to_champions.max(0.0)).sum::<f64>().max(1.0);
        let team_tank: f64 = teammates
            .iter()
            .map(|p| (p.damage_taken + p.damage_self_mitigated).max(0.0))
            .sum::<f64>()
            .max(1.0);
        let team_gold: f64 = teammates.iter().map(|p| p.gold_earned.max(0.0)).sum::<f64>().max(1.0);
        let team_kills: f64 = teammates.iter().map(|p| p.kills as f64).sum::<f64>().max(1.0);

        let kp = ((me.kills + me.assists) as f64 / team_kills).clamp(0.0, 1.0);
        kp_sum += kp;
        dmg_share_sum += (me.damage_to_champions.max(0.0) / team_dmg).clamp(0.0, 1.0);
        tank_share_sum += ((me.damage_taken + me.damage_self_mitigated).max(0.0) / team_tank).clamp(0.0, 1.0);
        gold_share_sum += (me.gold_earned.max(0.0) / team_gold).clamp(0.0, 1.0);

        let ce = champ_acc.entry(me.champion_id).or_default();
        ce.games += 1;
        if me.win {
            ce.wins += 1;
        }
        ce.kills += me.kills as f64;
        ce.deaths += me.deaths as f64;
        ce.assists += me.assists as f64;
        if let Some(ref sc) = m.me.score {
            ce.score_sum += sc.final_score;
            ce.score_cnt += 1;
        }
    }

    // Scan up to 60 stored matches for recent recurring teammates (same team, co-played >= 2)
    for m in scored_matches.iter().filter(|m| !m.is_remake).take(60) {
        let my_team = m.me.participant.team_id;
        let my_win = m.me.participant.win;
        for sp in &m.participants {
            let p = &sp.participant;
            if p.team_id != my_team || p.puuid.is_empty() || p.puuid == target_puuid {
                continue;
            }
            let entry = mate_acc
                .entry(p.puuid.clone())
                .or_insert_with(|| (p.game_name.clone(), p.tag_line.clone(), 0, 0));
            if entry.0.is_empty() && !p.game_name.is_empty() {
                entry.0 = p.game_name.clone();
            }
            if entry.1.is_empty() && !p.tag_line.is_empty() {
                entry.1 = p.tag_line.clone();
            }
            entry.2 += 1;
            if my_win {
                entry.3 += 1;
            }
        }
    }

    let mut top_champions: Vec<ChampionUsageStat> = champ_acc
        .into_iter()
        .map(|(cid, c)| ChampionUsageStat {
            champion_id: cid,
            games: c.games,
            wins: c.wins,
            losses: c.games - c.wins,
            avg_kills: (c.kills / c.games as f64 * 10.0).round() / 10.0,
            avg_deaths: (c.deaths / c.games as f64 * 10.0).round() / 10.0,
            avg_assists: (c.assists / c.games as f64 * 10.0).round() / 10.0,
            avg_score: if c.score_cnt > 0 {
                Some(((c.score_sum / c.score_cnt as f64) * 10.0).round() / 10.0)
            } else {
                None
            },
        })
        .collect();
    top_champions.sort_by(|a, b| b.games.cmp(&a.games).then_with(|| b.wins.cmp(&a.wins)));
    top_champions.truncate(5);

    let mut recent_teammates: Vec<RecentTeammateStat> = mate_acc
        .into_iter()
        .filter(|(_, (_, _, g, _))| *g >= 2)
        .map(|(puuid, (gname, tag, g, w))| RecentTeammateStat {
            puuid,
            game_name: gname,
            tag_line: tag,
            games: g,
            wins: w,
            losses: g - w,
        })
        .collect();
    recent_teammates.sort_by(|a, b| b.games.cmp(&a.games).then_with(|| b.wins.cmp(&a.wins)));
    recent_teammates.truncate(8);

    let nf = n as f64;
    let kda_ratio = ((kills_sum + assists_sum) / deaths_sum.max(1.0) * 100.0).round() / 100.0;

    RecentProfileStats {
        sample_games: n,
        wins,
        losses,
        avg_kills: (kills_sum / nf * 10.0).round() / 10.0,
        avg_deaths: (deaths_sum / nf * 10.0).round() / 10.0,
        avg_assists: (assists_sum / nf * 10.0).round() / 10.0,
        kda_ratio,
        avg_kp_pct: (kp_sum / nf * 1000.0).round() / 10.0,
        avg_dmg_share_pct: (dmg_share_sum / nf * 1000.0).round() / 10.0,
        avg_tank_share_pct: (tank_share_sum / nf * 1000.0).round() / 10.0,
        avg_gold_share_pct: (gold_share_sum / nf * 1000.0).round() / 10.0,
        avg_cs_per_min: (cs_per_min_sum / nf * 10.0).round() / 10.0,
        avg_vision_per_min: (vis_per_min_sum / nf * 10.0).round() / 10.0,
        blue_wins,
        blue_losses,
        red_wins,
        red_losses,
        fun_tags: compute_player_fun_tags(
            queue_filter,
            scored_matches,
            &recent_teammates,
            catalog,
            hex_data,
        ),
        top_champions,
        recent_teammates,
        weakness_profile: None,
    }
}

/// Synchronize matches for puuid using SGP Primary (per-tag continuous pagination cursors) + LCU Automatic Fallback,
/// persist atomically in SQLite, score with independent Scoring Engine v3, and compute 30-game stats & Haidou MMR.
#[allow(clippy::too_many_arguments)]
/// Lightweight post-game incremental sync: fetches only the newest page (SGP primary,
/// LCU fallback) and upserts into SQLite without computing full scoring or MMR anchors.
/// Returns `(synced_new_matches, channel_used)`.
pub async fn sync_latest_matches_to_storage(
    lcu_http: &Client,
    sgp_http: &Client,
    sgp_cursors: &RwLock<HashMap<(String, String), SgpTagCursor>>,
    creds: &LcuCredentials,
    storage: &std::sync::Arc<MatchStorage>,
    puuid: &str,
    queue_filter: &str,
) -> Result<(usize, String), String> {
    if puuid.trim().is_empty() {
        return Ok((0, "sqlite-cache".to_string()));
    }

    let mut synced_new_matches = 0usize;
    let mut sgp_err: Option<String> = None;

    if let Some((sgp_host, sgp_token, _platform_id)) = fetch_sgp_context(lcu_http, creds).await {
        match fetch_via_sgp(
            sgp_http,
            sgp_cursors,
            sgp_host,
            &sgp_token,
            storage,
            puuid,
            queue_filter,
            SgpFetchOptions {
                start_index: 0,
                max_pages: 1,
                stop_on_known_page: false,
                page_size: None,
            },
        )
        .await
        {
            Ok((games, _)) => {
                let ts = now_ms() as i64;
                let st = std::sync::Arc::clone(storage);
                match tokio::task::spawn_blocking(move || {
                    let _prio = crate::ocr::BgThreadPriorityGuard::enter();
                    st.upsert_matches_batch_counts(&games, ts)
                })
                .await
                {
                    Ok(Ok((_, inserted_or_upgraded))) => {
                        synced_new_matches += inserted_or_upgraded;
                    }
                    Ok(Err(e)) => {
                        tracing::warn!("post-game batch upsert failed for SGP games: {e}");
                    }
                    Err(e) => {
                        tracing::warn!("post-game batch upsert join error: {e}");
                    }
                }
                return Ok((synced_new_matches, "sgp".to_string()));
            }
            Err(e) => {
                tracing::debug!("Post-game SGP sync unavailable, falling back to LCU: {e}");
                sgp_err = Some(e);
            }
        }
    }

    match fetch_via_lcu_fallback(lcu_http, creds, storage, puuid).await {
        Ok(games) => {
            let ts = now_ms() as i64;
            let st = std::sync::Arc::clone(storage);
            match tokio::task::spawn_blocking(move || {
                let _prio = crate::ocr::BgThreadPriorityGuard::enter();
                st.upsert_matches_batch_counts(&games, ts)
            })
            .await
            {
                Ok(Ok((_, inserted_or_upgraded))) => {
                    synced_new_matches += inserted_or_upgraded;
                }
                Ok(Err(e)) => {
                    tracing::warn!("post-game batch upsert failed for LCU games: {e}");
                }
                Err(e) => {
                    tracing::warn!("post-game batch upsert join error: {e}");
                }
            }
            Ok((synced_new_matches, "lcu-fallback".to_string()))
        }
        Err(e) => Err(match sgp_err {
            Some(se) => format!("SGP: {se}; LCU: {e}"),
            None => e,
        }),
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn sync_and_score_player(
    lcu_http: &Client,
    sgp_http: &Client,
    sgp_cursors: &RwLock<HashMap<(String, String), SgpTagCursor>>,
    creds: Option<&LcuCredentials>,
    storage: &std::sync::Arc<MatchStorage>,
    catalog: &std::sync::Arc<DDragonCatalog>,
    hex_data: &std::sync::Arc<HexDataSnapshot>,
    puuid: &str,
    is_self: bool,
    queue_filter: &str,
    force_refresh: bool,
    cache_only: bool,
    channel_hint: Option<&str>,
    start_index: usize,
    pages: usize,
    display_limit: usize,
) -> Result<PlayerMatchOverview, String> {
    let mut channel_used = if cache_only {
        channel_hint
            .filter(|h| !h.trim().is_empty())
            .unwrap_or("sqlite-cache")
            .to_string()
    } else {
        "sqlite-cache".to_string()
    };
    let mut channel_notice: Option<String> = None;
    let mut synced_new_matches = 0usize;
    let mut can_load_more = false;

    let queue_ids = queue_ids_for_filter(queue_filter);
    let existing_count = {
        let st = std::sync::Arc::clone(storage);
        let p = puuid.to_string();
        let qids = queue_ids.clone();
        tokio::task::spawn_blocking(move || {
            let _prio = crate::ocr::BgThreadPriorityGuard::enter();
            st.count_player_matches(&p, &qids)
        })
        .await
        .unwrap_or(0)
    };
    let want_pages = pages.clamp(1, 20);
    let want_limit = display_limit.clamp(30, 1000);
    let read_limit = want_limit.max(40);

    if let Some(c) = creds {
        if !cache_only && (force_refresh || start_index > 0 || existing_count < 40) {
            let mut sgp_ok = false;
            if let Some((sgp_host, sgp_token, _platform_id)) = fetch_sgp_context(lcu_http, c).await {
                let effective_host = if is_self {
                    sgp_host
                } else {
                    resolve_known_player_sgp_host_async(storage, puuid, sgp_host).await
                };
                let mut fetch_res = fetch_via_sgp(
                    sgp_http,
                    sgp_cursors,
                    effective_host,
                    &sgp_token,
                    storage,
                    puuid,
                    queue_filter,
                    SgpFetchOptions {
                        start_index,
                        max_pages: want_pages,
                        stop_on_known_page: start_index == 0 && !force_refresh,
                        page_size: None,
                    },
                )
                .await;

                if let Ok((ref games, _)) = fetch_res {
                    if games.is_empty()
                        && start_index == 0
                        && !is_self
                        && is_tencent_sgp_host(sgp_host)
                    {
                        let mut probe_tags: Vec<Option<&str>> = sgp_tags_for_filter(queue_filter)
                            .into_iter()
                            .filter_map(|(_, t)| t.map(Some))
                            .collect();
                        probe_tags.push(None);
                        let probe = probe_tencent_sgp_shard(
                            sgp_http,
                            &sgp_token,
                            puuid,
                            effective_host,
                            &probe_tags,
                            None,
                            queue_filter,
                            None,
                        )
                        .await;
                        if let Some((alt_host, alt_shard)) = probe.hit {
                            tracing::info!(
                                "Cross-shard Tencent SGP hit for {puuid}: {alt_shard} ({alt_host})"
                            );
                            {
                                let mut map = sgp_cursors.write().await;
                                map.retain(|(p, _), _| p != puuid);
                            }
                            fetch_res = fetch_via_sgp(
                                sgp_http,
                                sgp_cursors,
                                alt_host,
                                &sgp_token,
                                storage,
                                puuid,
                                queue_filter,
                                SgpFetchOptions {
                                    start_index,
                                    max_pages: want_pages,
                                    stop_on_known_page: start_index == 0 && !force_refresh,
                                    page_size: None,
                                },
                            )
                            .await;
                        } else if probe.rate_limited && channel_notice.is_none() {
                            channel_notice = Some(
                                "跨区 SGP 探测触发限流保护，暂展示当前已缓存战绩".to_string(),
                            );
                        }
                    }
                }

                match fetch_res {
                    Ok((games, any_can_load_more)) => {
                        let ts = now_ms() as i64;
                        if !games.is_empty() {
                            let st = std::sync::Arc::clone(storage);
                            match tokio::task::spawn_blocking(move || {
                                let _prio = crate::ocr::BgThreadPriorityGuard::enter();
                                st.upsert_matches_batch_counts(&games, ts)
                            })
                            .await
                            {
                                Ok(Ok((_, inserted_or_upgraded))) => {
                                    synced_new_matches += inserted_or_upgraded;
                                }
                                Ok(Err(e)) => {
                                    tracing::warn!("batch upsert failed for SGP games: {e}");
                                    if channel_notice.is_none() {
                                        channel_notice = Some("部分 SGP 战绩写入本地缓存失败".to_string());
                                    }
                                }
                                Err(e) => {
                                    tracing::warn!("batch upsert join error for SGP games: {e}");
                                    if channel_notice.is_none() {
                                        channel_notice = Some("部分 SGP 战绩写入本地缓存失败".to_string());
                                    }
                                }
                            }
                        }
                        channel_used = "sgp".to_string();
                        can_load_more = any_can_load_more;
                        sgp_ok = true;
                    }
                    Err(e) => {
                        tracing::debug!("SGP unavailable, falling back to LCU: {e}");
                        channel_notice = Some(format!("SGP 暂不可用，已平滑降级 LCU（{e}）"));
                    }
                }
            }

            if !sgp_ok && start_index == 0 {
                match fetch_via_lcu_fallback(lcu_http, c, storage, puuid).await {
                    Ok(games) => {
                        let ts = now_ms() as i64;
                        if !games.is_empty() {
                            let st = std::sync::Arc::clone(storage);
                            match tokio::task::spawn_blocking(move || {
                                let _prio = crate::ocr::BgThreadPriorityGuard::enter();
                                st.upsert_matches_batch_counts(&games, ts)
                            })
                            .await
                            {
                                Ok(Ok((_, inserted_or_upgraded))) => {
                                    synced_new_matches += inserted_or_upgraded;
                                }
                                Ok(Err(e)) => {
                                    tracing::warn!("batch upsert failed for LCU games: {e}");
                                    if channel_notice.is_none() {
                                        channel_notice = Some("部分 LCU 战绩写入本地缓存失败".to_string());
                                    }
                                }
                                Err(e) => {
                                    tracing::warn!("batch upsert join error for LCU games: {e}");
                                    if channel_notice.is_none() {
                                        channel_notice = Some("部分 LCU 战绩写入本地缓存失败".to_string());
                                    }
                                }
                            }
                        }
                        channel_used = "lcu-fallback".to_string();
                        if channel_notice.is_none() {
                            channel_notice = Some(
                                "当前使用 LCU 降级口径（约 21 场历史上限，软辅缺队友治盾已自动重归一化）"
                                    .to_string(),
                            );
                        }
                    }
                    Err(e) => {
                        channel_notice = Some(format!("实时拉取失败，展示本地 SQLite 缓存（{e}）"));
                    }
                }
            }
        } else {
            // Check per-tag cursor exhaustion instead of unconditionally forcing can_load_more = true
            let map = sgp_cursors.read().await;
            let all_exhausted = sgp_tags_for_filter(queue_filter).iter().all(|(_, tag)| {
                let key = (puuid.to_string(), tag.unwrap_or("all").to_string());
                map.get(&key).map(|cur| cur.exhausted).unwrap_or(false)
            });
            can_load_more = !all_exhausted && existing_count >= 40;
        }
    } else {
        channel_notice = Some("客户端未连接，仅展示本地 SQLite 已缓存战绩".to_string());
    }

    // Offload SQLite reads, JSON deserialization, and up to 1,000-match scoring to blocking EcoQoS pool
    let (
        total_stored_in_queue,
        scored_matches,
        recent_wins,
        recent_losses,
        profile_stats,
        evaluation,
        kiwi_raw,
        player_note,
    ) = {
        let st = std::sync::Arc::clone(storage);
        let cat = std::sync::Arc::clone(catalog);
        let hex = std::sync::Arc::clone(hex_data);
        let p_owned = puuid.to_string();
        let qf_owned = queue_filter.to_string();
        let qids = queue_ids.clone();
        tokio::task::spawn_blocking(move || -> Result<_, String> {
            let _prio = crate::ocr::BgThreadPriorityGuard::enter();
            let raw_matches = st.list_player_matches(&p_owned, &qids, read_limit)?;
            let total_stored_in_queue = st.count_player_matches(&p_owned, &qids);

            let mut scored_matches: Vec<ScoredMatchItem> = raw_matches
                .iter()
                .filter_map(|m| score_match(m, &p_owned, &cat))
                .collect();

            let mut recent_scores = Vec::new();
            let mut flash_spells = Vec::new();
            let mut recent_wins = 0usize;
            let mut recent_losses = 0usize;

            for m in &scored_matches {
                if m.is_remake {
                    continue;
                }
                if recent_scores.len() < AGGREGATION_WINDOW {
                    if let Some(ref sc) = m.me.score {
                        flash_spells.push((m.me.participant.spell1_id, m.me.participant.spell2_id));
                        recent_scores.push(sc.clone());
                        if m.me.participant.win {
                            recent_wins += 1;
                        } else {
                            recent_losses += 1;
                        }
                    }
                }
            }

            let mut profile_stats =
                compute_recent_profile_stats(&qf_owned, &scored_matches, &p_owned, &cat, &hex);
            profile_stats.weakness_profile = compute_weakness_profile(&scored_matches, &cat);
            let personal_aug_map = if qf_owned == "kiwi" {
                compute_personal_augment_map(&st, &p_owned)
            } else {
                HashMap::new()
            };
            scored_matches.truncate(want_limit);
            for item in &mut scored_matches {
                item.insights =
                    compute_single_match_insights(item, &cat, &hex, &personal_aug_map);
            }
            let max_mate_games = profile_stats
                .recent_teammates
                .first()
                .map(|m| m.games)
                .unwrap_or(0);
            let evaluation = aggregate_player_score(
                ScoringMode::from_queue_filter(&qf_owned),
                &recent_scores,
                &flash_spells,
                max_mate_games,
            );

            let kiwi_raw = if qf_owned == "kiwi" {
                raw_matches
            } else {
                st.list_player_matches(&p_owned, &[2400, 3270], 40)
                    .unwrap_or_default()
            };
            let player_note = st.get_player_note(&p_owned);

            Ok((
                total_stored_in_queue,
                scored_matches,
                recent_wins,
                recent_losses,
                profile_stats,
                evaluation,
                kiwi_raw,
                player_note,
            ))
        })
        .await
        .map_err(|e| format!("本地战绩聚合任务失败: {e}"))??
    };

    let ranked_summary = match creds {
        Some(c) => fetch_player_ranked_summary(lcu_http, c, puuid).await,
        None => None,
    };
    let kiwi_perf_score = if queue_filter == "kiwi" {
        evaluation.shrunk_score
    } else {
        None
    };
    let haidou_mmr = if !kiwi_raw.is_empty() {
        Some(
            estimate_haidou_mmr(
                lcu_http,
                creds,
                storage,
                puuid,
                is_self,
                &kiwi_raw,
                kiwi_perf_score,
            )
            .await,
        )
    } else {
        None
    };

    Ok(PlayerMatchOverview {
        puuid: puuid.to_string(),
        queue_filter: queue_filter.to_string(),
        channel_used,
        channel_notice,
        synced_new_matches,
        total_stored_in_queue,
        can_load_more,
        recent_wins,
        recent_losses,
        profile_stats,
        evaluation,
        ranked_summary,
        haidou_mmr,
        player_note,
        matches: scored_matches,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveRecentMatch {
    pub game_id: i64,
    pub queue_id: i64,
    pub game_creation_ms: i64,
    pub game_duration_sec: u32,
    pub champion_id: i64,
    pub win: bool,
    pub is_remake: bool,
    pub kills: u32,
    pub deaths: u32,
    pub assists: u32,
    pub final_score: Option<f64>,
    pub is_mvp: bool,
    pub is_svp: bool,
}

#[derive(Debug, Clone)]
pub struct LivePlayerScoredBundle {
    pub evaluation: AggregatedPlayerEval,
    pub recent_wins: usize,
    pub recent_losses: usize,
    pub fun_tags: Vec<PlayerFunTag>,
    pub recent_matches: Vec<LiveRecentMatch>,
    pub recent_teammates: Vec<RecentTeammateStat>,
    pub cached_ranked_tier: Option<String>,
    pub player_note: Option<String>,
    pub total_stored: usize,
}

pub fn queue_filter_for_queue_id(queue_id: Option<i64>) -> &'static str {
    match queue_id {
        Some(2400) | Some(3270) => "kiwi",
        Some(420) | Some(440) => "ranked",
        Some(450) => "aram",
        _ => "all",
    }
}

pub fn evaluate_live_player_from_storage(
    storage: &MatchStorage,
    catalog: &DDragonCatalog,
    hex_data: &HexDataSnapshot,
    puuid: &str,
    queue_filter: &str,
) -> LivePlayerScoredBundle {
    let queue_ids = queue_ids_for_filter(queue_filter);
    let raw_matches = storage
        .list_player_matches(puuid, &queue_ids, 36)
        .unwrap_or_default();
    let total_stored = storage.count_player_matches(puuid, &queue_ids);

    let scored_matches: Vec<ScoredMatchItem> = raw_matches
        .iter()
        .filter_map(|m| score_match(m, puuid, catalog))
        .collect();

    let mut recent_scores = Vec::new();
    let mut flash_spells = Vec::new();
    let mut recent_wins = 0usize;
    let mut recent_losses = 0usize;

    for m in &scored_matches {
        if m.is_remake {
            continue;
        }
        if recent_scores.len() < AGGREGATION_WINDOW {
            if let Some(ref sc) = m.me.score {
                flash_spells.push((m.me.participant.spell1_id, m.me.participant.spell2_id));
                recent_scores.push(sc.clone());
                if m.me.participant.win {
                    recent_wins += 1;
                } else {
                    recent_losses += 1;
                }
            }
        }
    }

    let profile_stats =
        compute_recent_profile_stats(queue_filter, &scored_matches, puuid, catalog, hex_data);
    let max_mate_games = profile_stats
        .recent_teammates
        .first()
        .map(|m| m.games)
        .unwrap_or(0);
    let evaluation = aggregate_player_score(
        ScoringMode::from_queue_filter(queue_filter),
        &recent_scores,
        &flash_spells,
        max_mate_games,
    );

    let recent_matches: Vec<LiveRecentMatch> = scored_matches
        .iter()
        .take(10)
        .map(|m| {
            let p = &m.me.participant;
            let sc = m.me.score.as_ref();
            LiveRecentMatch {
                game_id: m.game_id,
                queue_id: m.queue_id,
                game_creation_ms: m.game_creation_ms,
                game_duration_sec: m.game_duration_sec,
                champion_id: p.champion_id,
                win: p.win,
                is_remake: m.is_remake,
                kills: p.kills,
                deaths: p.deaths,
                assists: p.assists,
                final_score: sc.map(|s| s.final_score),
                is_mvp: sc.map(|s| s.is_mvp).unwrap_or(false),
                is_svp: sc.map(|s| s.is_svp).unwrap_or(false),
            }
        })
        .collect();

    let min_ranked_ts = (now_ms() as i64).saturating_sub(7 * 24 * 3600 * 1000);
    let cached_ranked_tier = storage
        .get_ranked_cache(puuid, min_ranked_ts)
        .and_then(|r| {
            if r.tier.is_empty() || r.tier.eq_ignore_ascii_case("UNRANKED") {
                None
            } else if r.division.is_empty() {
                Some(r.tier)
            } else {
                Some(format!("{} {}", r.tier, r.division))
            }
        });

    let player_note = storage.get_player_note(puuid);

    LivePlayerScoredBundle {
        evaluation,
        recent_wins,
        recent_losses,
        fun_tags: profile_stats.fun_tags,
        recent_matches,
        recent_teammates: profile_stats.recent_teammates,
        cached_ranked_tier,
        player_note,
        total_stored,
    }
}

/// Fast 1-page live-lobby sync for one participant (SGP primary + LCU fallback, zero MMR fan-out).
/// All SQLite reads/writes (single batch transaction) and match scoring run inside `spawn_blocking`
/// under `BgThreadPriorityGuard` (BELOW_NORMAL + EcoQoS) so Tokio workers & LoL FPS are never stalled.
#[allow(clippy::too_many_arguments)]
pub async fn sync_and_score_live_player(
    lcu_http: &Client,
    sgp_http: &Client,
    sgp_cursors: &RwLock<HashMap<(String, String), SgpTagCursor>>,
    sgp_ctx: Option<(&'static str, &str)>,
    creds: Option<&LcuCredentials>,
    storage: &std::sync::Arc<MatchStorage>,
    catalog: &std::sync::Arc<DDragonCatalog>,
    hex_data: &std::sync::Arc<HexDataSnapshot>,
    puuid: &str,
    is_self: bool,
    queue_filter: &str,
    force_refresh: bool,
) -> LivePlayerScoredBundle {
    if puuid.is_empty() {
        return evaluate_live_player_from_storage(storage, catalog, hex_data, puuid, queue_filter);
    }

    let queue_ids = queue_ids_for_filter(queue_filter);
    let existing = {
        let st = std::sync::Arc::clone(storage);
        let p = puuid.to_string();
        let qids = queue_ids.clone();
        tokio::task::spawn_blocking(move || {
            let _prio = crate::ocr::BgThreadPriorityGuard::enter();
            st.count_player_matches(&p, &qids)
        })
        .await
        .unwrap_or(0)
    };
    let should_fetch = force_refresh || existing < 15;

    let mut fetched_games: Vec<NormalizedMatch> = Vec::new();
    if should_fetch {
        let mut sgp_ok = false;
        if let Some((sgp_host, sgp_token)) = sgp_ctx {
            let effective_host = if is_self {
                sgp_host
            } else {
                resolve_known_player_sgp_host_async(storage, puuid, sgp_host).await
            };
            if let Ok((games, _)) = fetch_via_sgp(
                sgp_http,
                sgp_cursors,
                effective_host,
                sgp_token,
                storage,
                puuid,
                queue_filter,
                SgpFetchOptions {
                    start_index: 0,
                    max_pages: 1,
                    stop_on_known_page: !force_refresh,
                    // Scoring only uses up to 15 matches; cap live-lobby fetch to 20 per tag
                    page_size: Some(20),
                },
            )
            .await
            {
                fetched_games = games;
                sgp_ok = true;
            }
        }
        if !sgp_ok {
            if let Some(c) = creds {
                if let Ok(games) = fetch_via_lcu_fallback(lcu_http, c, storage, puuid).await {
                    fetched_games = games;
                }
            }
        }
    }

    // Single SQLite batch transaction + rescoring offloaded to EcoQoS blocking pool
    let st = std::sync::Arc::clone(storage);
    let cat = std::sync::Arc::clone(catalog);
    let hex = std::sync::Arc::clone(hex_data);
    let p_owned = puuid.to_string();
    let qf_owned = queue_filter.to_string();
    tokio::task::spawn_blocking(move || {
        let _prio = crate::ocr::BgThreadPriorityGuard::enter();
        if !fetched_games.is_empty() {
            let ts = now_ms() as i64;
            let _ = st.upsert_matches_batch(&fetched_games, ts);
        }
        evaluate_live_player_from_storage(&st, &cat, &hex, &p_owned, &qf_owned)
    })
    .await
    .unwrap_or_else(|_| evaluate_live_player_from_storage(storage, catalog, hex_data, puuid, queue_filter))
}

/// Look up any summoner by gameName#tagLine or PUUID via local LCU.
/// Note: /lol-summoner/v1/alias/lookup only returns { puuid }, so we follow up with
/// /lol-summoner/v2/summoners/puuid/{puuid} to hydrate full gameName, tagLine, level, and profileIconId.
pub async fn lookup_summoner_by_query(
    lcu_http: &Client,
    creds: &LcuCredentials,
    query: &str,
) -> Result<SummonerBrief, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("请输入召唤师名称#编号（例如 Faker#86543）".to_string());
    }
    let base = format!("https://127.0.0.1:{}", creds.port);
    let auth = auth_header(&creds.token);

    let (fallback_name, fallback_tag, url, needs_hydrate) =
        if let Some((name, tag)) = q.split_once('#') {
            let n = name.trim().to_string();
            let t = tag.trim().to_string();
            let u = format!(
                "{base}/lol-summoner/v1/alias/lookup?gameName={}&tagLine={}",
                percent_encode(&n),
                percent_encode(&t)
            );
            (n, t, u, true)
        } else if q.len() >= 32
            && q.contains('-')
            && q.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            (
                String::new(),
                String::new(),
                format!("{base}/lol-summoner/v2/summoners/puuid/{q}"),
                false,
            )
        } else {
            (
                q.to_string(),
                String::new(),
                format!("{base}/lol-summoner/v1/summoners?name={}", percent_encode(q)),
                false,
            )
        };

    let resp = lcu_http
        .get(&url)
        .header("Authorization", &auth)
        .send()
        .await
        .map_err(|e| format!("查询召唤师失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("未找到该召唤师（HTTP {}）", resp.status()));
    }
    let mut val: Value = resp.json().await.map_err(|e| e.to_string())?;
    let puuid = val_str(&val, "puuid");
    if puuid.is_empty() {
        return Err("返回数据缺少 puuid".to_string());
    }

    if needs_hydrate || val_str(&val, "gameName").is_empty() {
        if let Ok(r2) = lcu_http
            .get(format!("{base}/lol-summoner/v2/summoners/puuid/{puuid}"))
            .header("Authorization", &auth)
            .send()
            .await
        {
            if r2.status().is_success() {
                if let Ok(hydrated) = r2.json::<Value>().await {
                    val = hydrated;
                }
            }
        }
    }

    let mut game_name = val_str(&val, "gameName");
    if game_name.is_empty() {
        game_name = val_str(&val, "displayName");
    }
    if game_name.is_empty() {
        game_name = fallback_name;
    }
    if game_name.is_empty() {
        game_name = "未知召唤师".to_string();
    }

    let mut tag_line = val_str(&val, "tagLine");
    if tag_line.is_empty() {
        tag_line = fallback_tag;
    }

    Ok(SummonerBrief {
        puuid,
        game_name,
        tag_line,
        summoner_level: val_u32(&val, "summonerLevel"),
        profile_icon_id: val_u32(&val, "profileIconId"),
    })
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_tencent_and_global_sgp_hosts() {
        assert_eq!(
            resolve_sgp_match_history_host("TENCENT", Some("HN1")),
            Some("https://hn1-k8s-sgp.lol.qq.com:21019")
        );
        assert_eq!(
            resolve_sgp_match_history_host("TENCENT", Some("HN10")),
            Some("https://hn10-k8s-sgp.lol.qq.com:21019")
        );
        assert_eq!(
            resolve_sgp_match_history_host("TW2", None),
            Some("https://apse1-red.pp.sgp.pvp.net")
        );
        assert_eq!(resolve_sgp_match_history_host("UNKNOWN", None), None);
    }

    #[test]
    fn resolves_tencent_shard_and_host_from_match_key() {
        assert_eq!(
            resolve_tencent_shard_from_match_key("HN10_9130345612"),
            Some(("https://hn10-k8s-sgp.lol.qq.com:21019", "HN10"))
        );
        assert_eq!(
            resolve_tencent_shard_from_match_key("tj100_12345"),
            Some(("https://tj100-sgp.lol.qq.com:21019", "TJ100"))
        );
        assert_eq!(resolve_tencent_shard_from_match_key("TW2_12345"), None);
        assert_eq!(
            resolve_sgp_host_from_match_key(
                "HN10_9130345612",
                "https://hn1-k8s-sgp.lol.qq.com:21019"
            ),
            "https://hn10-k8s-sgp.lol.qq.com:21019"
        );
        // Non-Tencent default host should never be redirected to a Tencent shard
        assert_eq!(
            resolve_sgp_host_from_match_key(
                "HN10_9130345612",
                "https://apse1-red.pp.sgp.pvp.net"
            ),
            "https://apse1-red.pp.sgp.pvp.net"
        );
        assert!(is_tencent_sgp_host("https://hn1-k8s-sgp.lol.qq.com:21019"));
        assert!(!is_tencent_sgp_host("https://pbe-sgp.lol.qq.com:21019"));
        assert!(!is_tencent_sgp_host("https://apse1-red.pp.sgp.pvp.net"));
    }

    #[test]
    fn shard_probe_negative_cache_is_scoped_and_clears_on_hit() {
        let pid = "test-neg-cache-puuid-1";
        clear_shard_probe_misses_for_player(pid);
        assert!(!is_shard_probe_miss_cached(pid, "annual:2026"));
        remember_shard_probe_miss(pid, "annual:2026");
        assert!(is_shard_probe_miss_cached(pid, "annual:2026"));
        assert!(!is_shard_probe_miss_cached(pid, "ranked"));

        remember_player_sgp_host(pid, "https://hn10-k8s-sgp.lol.qq.com:21019", "HN10");
        assert!(!is_shard_probe_miss_cached(pid, "annual:2026"));
        assert_eq!(
            cached_player_sgp_host(pid),
            Some(("https://hn10-k8s-sgp.lol.qq.com:21019", "HN10"))
        );
    }

    #[test]
    fn parses_sgp_q2400_summary_with_augments_and_teammate_hs() {
        let sample: Value = serde_json::json!({
            "games": [{
                "json": {
                    "gameId": 8786879262i64,
                    "queueId": 2400,
                    "gameCreation": 1778860291493i64,
                    "gameDuration": 1394,
                    "gameMode": "KIWI",
                    "participants": [{
                        "puuid": "p-abc",
                        "riotIdGameName": "Faker",
                        "riotIdTagline": "86543",
                        "championId": 25,
                        "teamId": 100,
                        "win": true,
                        "kills": 7,
                        "deaths": 10,
                        "assists": 58,
                        "champLevel": 18,
                        "totalDamageDealtToChampions": 22000,
                        "totalDamageTaken": 45000,
                        "damageSelfMitigated": 28000,
                        "damageDealtToTurrets": 1200,
                        "timeCCingOthers": 58,
                        "totalHealsOnTeammates": 1200,
                        "totalDamageShieldedOnTeammates": 14000,
                        "goldEarned": 22431,
                        "goldSpent": 22900,
                        "totalTimeSpentDead": 180,
                        "summoner1Id": 32,
                        "summoner2Id": 4,
                        "item0": 3504,
                        "playerAugment1": 401,
                        "playerAugment2": 0,
                        "challenges": { "enemyChampionImmobilizations": 33 }
                    }]
                }
            }]
        });

        let parsed = parse_sgp_match_history(&sample);
        assert_eq!(parsed.len(), 1);
        let p = &parsed[0].participants[0];
        assert_eq!(parsed[0].data_source, DataSourceKind::SgpFull);
        assert_eq!(p.heals_on_teammates, Some(1200.0));
        assert_eq!(p.shielded_on_teammates, Some(14000.0));
        assert_eq!(p.enemy_champion_immobilizations, Some(33.0));
        assert_eq!(p.augments, vec![401]);
    }

    #[test]
    fn parses_lcu_game_detail_using_participant_stats_win_not_teams() {
        let sample: Value = serde_json::json!({
            "gameId": 99999,
            "queueId": 450,
            "gameCreation": 1778860000000i64,
            "gameDuration": 900,
            "gameMode": "ARAM",
            "teams": [
                { "teamId": 100, "win": "Win" },
                { "teamId": 200, "win": "Win" }
            ],
            "participantIdentities": [
                { "participantId": 1, "player": { "puuid": "p-loss", "gameName": "Alice", "tagLine": "111" } }
            ],
            "participants": [{
                "participantId": 1,
                "teamId": 200,
                "championId": 81,
                "spell1Id": 4,
                "spell2Id": 32,
                "stats": {
                    "win": false,
                    "kills": 5,
                    "deaths": 8,
                    "assists": 12,
                    "champLevel": 15,
                    "totalDamageDealtToChampions": 31000,
                    "totalDamageTaken": 22000,
                    "damageSelfMitigated": 9000,
                    "damageDealtToTurrets": 800,
                    "timeCCingOthers": 10,
                    "goldEarned": 14000,
                    "goldSpent": 13200,
                    "totalTimeSpentDead": 150
                }
            }]
        });

        let parsed = parse_lcu_game_detail(&sample).unwrap();
        assert_eq!(parsed.data_source, DataSourceKind::LcuDetailFallback);
        assert!(!parsed.participants[0].win, "must use stats.win=false even if teams[] says Win");
        assert!(parsed.participants[0].heals_on_teammates.is_none());
    }

    #[test]
    fn tier_numeric_and_label_roundtrip() {
        assert_eq!(ranked_tier_to_numeric("EMERALD", "II", 50), Some(2650.0));
        assert_eq!(numeric_to_tier_label(2650.0), "流光翡翠 II");
        assert_eq!(ranked_tier_to_numeric("NONE", "", 0), None);
    }

    #[test]
    fn ranked_stats_parser_recovers_prev_season_and_uses_additive_flex_offset() {
        // Unranked current split, but Diamond IV last season -> recovers solo_prev!
        let prev_only = serde_json::json!({
            "highestPreviousSeasonEndTier": "DIAMOND",
            "highestPreviousSeasonEndDivision": "IV",
            "queues": [
                { "queueType": "RANKED_SOLO_5x5", "tier": "NONE", "division": "", "leaguePoints": 0, "wins": 0, "losses": 0, "previousSeasonEndTier": "DIAMOND", "previousSeasonEndDivision": "IV" }
            ]
        });
        let e1 = parse_ranked_stats_to_cache("p1", &prev_only, 1000);
        assert_eq!(e1.source_kind, "solo_prev");
        assert_eq!(e1.numeric_score, Some(2765.0)); // 2825 - 60

        // Flex Emerald IV 0LP (2400) -> additive -120 = 2280 (NOT distorted * 0.96 = 2304)
        let flex_only = serde_json::json!({
            "queues": [
                { "queueType": "RANKED_FLEX_SR", "tier": "EMERALD", "division": "IV", "leaguePoints": 0, "wins": 20, "losses": 18 }
            ]
        });
        let e2 = parse_ranked_stats_to_cache("p2", &flex_only, 1000);
        assert_eq!(e2.source_kind, "flex_current");
        assert_eq!(e2.numeric_score, Some(2280.0));
        assert_eq!(e2.games, 38);
    }

    #[test]
    fn haidou_mmr_v2_resists_low_game_placements_and_applies_eb_winrate_offset() {
        let mk_p = |puuid: &str, team: u32, win: bool| NormalizedParticipant {
            puuid: puuid.to_string(),
            game_name: puuid.to_string(),
            tag_line: "000".to_string(),
            champion_id: 1,
            team_id: team,
            win,
            kills: 5,
            deaths: 5,
            assists: 10,
            champ_level: 16,
            damage_to_champions: 20000.0,
            damage_taken: 15000.0,
            damage_self_mitigated: 5000.0,
            damage_to_turrets: 1000.0,
            time_ccing_others: 10.0,
            enemy_champion_immobilizations: None,
            heals_on_teammates: None,
            shielded_on_teammates: None,
            gold_earned: 12000.0,
            gold_spent: 11500.0,
            total_time_spent_dead_sec: 80.0,
            spell1_id: 4,
            spell2_id: 32,
            items: [0; 7],
            augments: vec![],
            cs: 30,
            vision_score: 0.0,
            damage_to_objectives: 0.0,
            team_position: String::new(),
            penta_kills: 0,
            quadra_kills: 0,
            first_blood_kill: false,
            double_kills: 0,
            triple_kills: 0,
            total_heal: 0.0,
            magic_damage_to_champions: 0.0,
            physical_damage_to_champions: 0.0,
            true_damage_to_champions: 0.0,
            solo_kills: 0,
            knock_enemy_into_team_and_kill: 0,
            kills_near_enemy_turret: 0,
            kills_under_own_turret: 0,
            annual_extras: AnnualParticipantExtras::default(),
        };

        let mut matches = Vec::new();
        let mut anchors: HashMap<String, RankedCacheEntry> = HashMap::new();
        for g in 0..6usize {
            let mut parts = vec![mk_p("me", 100, true)];
            for slot in 0..3usize {
                let id = format!("g{g}_e{slot}");
                parts.push(mk_p(&id, 200, false));
                // 2 active 100-game Emerald/Diamond enemies + 1 casual 5-game Bronze placement per game
                let (sc, games) = if slot == 0 {
                    (1000.0, 5)
                } else {
                    (2650.0, 100)
                };
                anchors.insert(
                    id.clone(),
                    RankedCacheEntry {
                        puuid: id,
                        tier: "EMERALD".to_string(),
                        division: "II".to_string(),
                        lp: 50,
                        numeric_score: Some(sc),
                        fetched_at_ms: 1000,
                        games,
                        source_kind: "solo_current".to_string(),
                    },
                );
            }
            matches.push(NormalizedMatch {
                game_id: (g + 1) as i64,
                platform_match_id: format!("HN1_{g}"),
                queue_id: 2400,
                game_creation_ms: 1_770_000_000_000 + g as i64,
                game_duration_sec: 1000,
                game_mode: "KIWI".to_string(),
                data_source: DataSourceKind::SgpFull,
                participants: parts,
            });
        }
        let refs: Vec<&NormalizedMatch> = matches.iter().collect();
        let est_win = compute_haidou_mmr_core(
            "me",
            &refs,
            &HashSet::new(),
            &anchors,
            0,
            18,
            19,
            30,
            Some(7.80),
        );
        assert!(est_win.available);
        // Lobby baseline must resist the 5-game Bronze outliers (stays close to 2500-2650, NOT dragged to 2100!)
        assert!(
            est_win.lobby_baseline_score.unwrap() >= 2450,
            "baseline should resist 5-game Bronze outlier: {:?}",
            est_win
        );
        assert!(est_win.performance_delta > 0, "63% WR + 7.8 perf must add positive offset");
        assert!(est_win.estimated_score.unwrap() > est_win.lobby_baseline_score.unwrap());

        // Losing record + low perf subtracts bounded offset
        let est_loss = compute_haidou_mmr_core(
            "me",
            &refs,
            &HashSet::new(),
            &anchors,
            0,
            18,
            10,
            30,
            Some(6.20),
        );
        assert!(est_loss.performance_delta < 0);
        assert!(est_loss.estimated_score.unwrap() < est_win.estimated_score.unwrap());
    }

    #[test]
    fn queue_filter_for_queue_id_maps_known_and_unknown_queues() {
        assert_eq!(queue_filter_for_queue_id(Some(2400)), "kiwi");
        assert_eq!(queue_filter_for_queue_id(Some(3270)), "kiwi");
        assert_eq!(queue_filter_for_queue_id(Some(420)), "ranked");
        assert_eq!(queue_filter_for_queue_id(Some(440)), "ranked");
        assert_eq!(queue_filter_for_queue_id(Some(450)), "aram");
        assert_eq!(queue_filter_for_queue_id(Some(430)), "all");
        assert_eq!(queue_filter_for_queue_id(None), "all");
    }
}
