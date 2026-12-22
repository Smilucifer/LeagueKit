//! High-Elo ARAM Mayhem / KIWI per-stage (Round 1 / 2 / 3 / 4) big-data source.
//!
//! Verified public static CDN endpoints (no auth, no CAPTCHA, patch-versioned):
//! - Manifest: https://data.aramkit.cn/data/versions.json
//! - High-Elo Stage Rankings (11M+ games): https://data.aramkit.cn/{dataPath}/stats/high/augment-rankings.json
//!
//! Uses exact Riot/101 augment IDs (e.g., 3049 = 装甲冲击, 1152 = 钢化你心, 1048 = 珠光护手).
//! Cached on disk for 6 hours with graceful offline fallback.

use crate::lcu::now_ms;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;

const VERSIONS_URL: &str = "https://data.aramkit.cn/data/versions.json";
const CDN_BASE: &str = "https://data.aramkit.cn";
const UA_CHROME: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";
const TTL_MS: u64 = 6 * 3600 * 1000;
const MIN_STAGE_SAMPLES: u64 = 500;
pub const MIN_HERO_STAGE_SAMPLES: u64 = 150;
pub const MIN_HERO_ALL_SAMPLES: u64 = 250;
const HERO_CACHE_SCHEMA_VERSION: u32 = 3;
const MIN_VERSION_HIGH_MATCHES: u64 = 10_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageAugmentMetric {
    pub stage: u8, // 1..=4
    pub rank: u32,
    pub tier: String, // "S" | "A" | "B" | "C" | "D"
    pub sample_count: u64,
    pub win_rate: f64,  // 0.0..1.0
    pub pick_rate: f64, // 0.0..1.0
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AugmentBigDataStages {
    pub augment_id: u32,
    /// Index 0 = Stage 1, 1 = Stage 2, 2 = Stage 3, 3 = Stage 4
    pub stages: [Option<StageAugmentMetric>; 4],
    /// Pick-rate share occurring in Stages 1+2 across Stages 1..4 (0.0..1.0)
    pub early_pick_share: f64,
    pub best_stage: u8,
}

impl AugmentBigDataStages {
    pub fn metric_for_round(&self, round: u8) -> Option<&StageAugmentMetric> {
        let idx = (round.saturating_sub(1) as usize).min(3);
        self.stages[idx].as_ref()
    }

    pub fn stage1_win_rate(&self) -> Option<f64> {
        self.stages[0]
            .as_ref()
            .filter(|m| m.sample_count >= MIN_STAGE_SAMPLES)
            .map(|m| m.win_rate)
    }

    pub fn has_early_data(&self) -> bool {
        self.stages[0]
            .as_ref()
            .map(|m| m.sample_count >= MIN_STAGE_SAMPLES)
            .unwrap_or(false)
            || self.stages[1]
                .as_ref()
                .map(|m| m.sample_count >= MIN_STAGE_SAMPLES)
                .unwrap_or(false)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BigDataStageSnapshot {
    pub version: String,
    pub data_date: String,
    #[serde(default)]
    pub data_path: String,
    pub high_matches: u64,
    pub fetched_at_ms: u64,
    pub by_augment: HashMap<u32, AugmentBigDataStages>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AramkitHeroSkill {
    pub order: Vec<String>,
    pub sample_count: u64,
    pub pick_rate: f64,
    pub win_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AramkitHeroBuildProfile {
    pub archetype: String,
    pub item_ids: Vec<u32>,
    pub sample_count: u64,
    pub pick_rate: f64,
    pub win_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AramkitAugmentCombo {
    pub augment_ids: [u32; 2],
    pub sample_count: u64,
    pub pick_rate: f64,
    pub win_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AramkitSummonerPair {
    pub spell_ids: [u32; 2],
    pub sample_count: u64,
    pub pick_rate: f64,
    pub win_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AramkitHeroArchetype {
    pub key: String,
    pub pick_rate: f64,
    pub win_rate: f64,
    pub profiles: Vec<AramkitHeroBuildProfile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AramkitHeroAugmentStat {
    pub augment_id: u32,
    pub rank: u32,
    pub tier: String,
    pub sample_count: u64,
    pub pick_rate: f64,
    pub win_rate: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AramkitHeroAugmentProfile {
    pub augment_id: u32,
    pub all: Option<AramkitHeroAugmentStat>,
    /// Index 0 = Stage 1, 1 = Stage 2, 2 = Stage 3, 3 = Stage 4
    pub stages: [Option<StageAugmentMetric>; 4],
}

impl AramkitHeroAugmentProfile {
    pub fn metric_for_round(&self, round: u8) -> Option<&StageAugmentMetric> {
        let idx = (round.saturating_sub(1) as usize).min(3);
        self.stages[idx].as_ref()
    }

    pub fn qualified_metric_for_round(&self, round: u8) -> Option<&StageAugmentMetric> {
        self.metric_for_round(round)
            .filter(|m| m.sample_count >= MIN_HERO_STAGE_SAMPLES)
    }

    pub fn stage1_win_rate(&self) -> Option<f64> {
        self.stages[0]
            .as_ref()
            .filter(|m| m.sample_count >= MIN_HERO_STAGE_SAMPLES)
            .map(|m| m.win_rate)
    }

    pub fn best_stage(&self) -> u8 {
        let mut best_stage = 0u8;
        let mut best_wr = -1.0f64;
        for m in self.stages.iter().flatten() {
            if m.sample_count >= MIN_HERO_STAGE_SAMPLES && m.win_rate > best_wr {
                best_wr = m.win_rate;
                best_stage = m.stage;
            }
        }
        best_stage
    }

    pub fn qualified_all_as_metric(&self, round: u8) -> Option<StageAugmentMetric> {
        let all = self.all.as_ref()?;
        if all.sample_count < MIN_HERO_ALL_SAMPLES {
            return None;
        }
        Some(StageAugmentMetric {
            stage: round.clamp(1, 4),
            rank: all.rank,
            tier: all.tier.clone(),
            sample_count: all.sample_count,
            win_rate: all.win_rate,
            pick_rate: all.pick_rate,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AramkitHeroItemStat {
    pub item_id: u32,
    pub sample_count: u64,
    pub pick_rate: f64,
    pub win_rate: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AramkitHeroHighElo {
    pub champion_id: i64,
    pub version: String,
    pub data_date: String,
    pub fetched_at_ms: u64,
    #[serde(default)]
    pub schema_version: u32,
    pub skills: Vec<AramkitHeroSkill>,
    pub builds: Vec<AramkitHeroBuildProfile>,
    #[serde(default)]
    pub augment_combinations: Vec<AramkitAugmentCombo>,
    #[serde(default)]
    pub augment_stats: HashMap<u32, AramkitHeroAugmentProfile>,
    #[serde(default)]
    pub high_elo_items: Vec<AramkitHeroItemStat>,
    #[serde(default)]
    pub summoners: Vec<AramkitSummonerPair>,
    #[serde(default)]
    pub archetypes: Vec<AramkitHeroArchetype>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighEloChampionRankings {
    pub version: String,
    pub data_date: String,
    pub fetched_at_ms: u64,
    pub heroes: Vec<crate::sources::hex101::HexHeroRankRow>,
}

#[derive(Deserialize)]
struct HeroDiskCache {
    fetched_at_ms: u64,
    detail: AramkitHeroHighElo,
}

#[derive(Serialize)]
struct HeroDiskCacheWriteRef<'a> {
    fetched_at_ms: u64,
    detail: &'a AramkitHeroHighElo,
}

#[derive(Clone, Deserialize, Serialize)]
struct ManifestCache {
    fetched_at_ms: u64,
    version: String,
    data_date: String,
    data_path: String,
}

#[derive(Deserialize)]
struct DiskCache {
    fetched_at_ms: u64,
    snapshot: BigDataStageSnapshot,
}

#[derive(Serialize)]
struct DiskCacheWriteRef<'a> {
    fetched_at_ms: u64,
    snapshot: &'a BigDataStageSnapshot,
}

fn cache_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| {
        d.join("LeagueKit")
            .join("cache")
            .join("aramkit")
            .join("high-augment-stages.json")
    })
}

fn read_disk_cache() -> Option<DiskCache> {
    let p = cache_path()?;
    let txt = std::fs::read_to_string(p).ok()?;
    serde_json::from_str(&txt).ok()
}

fn write_disk_cache(snap: &BigDataStageSnapshot) {
    let Some(p) = cache_path() else {
        return;
    };
    let env = DiskCacheWriteRef {
        fetched_at_ms: now_ms(),
        snapshot: snap,
    };
    if let Ok(body) = serde_json::to_string(&env) {
        let _ = crate::sources::atomic_write_str(&p, &body);
    }
}

fn normalize_rate(v: Option<&Value>, allow_zero: bool) -> Option<f64> {
    let raw = v?.as_f64()?;
    if !raw.is_finite() || raw < 0.0 {
        return None;
    }
    let ratio = if raw > 1.0 && raw <= 100.0 {
        raw / 100.0
    } else if raw <= 1.0 {
        raw
    } else {
        return None;
    };
    if !allow_zero && ratio <= 0.0 {
        return None;
    }
    Some(ratio)
}

pub fn parse_stage_rankings(
    version: &str,
    data_date: &str,
    high_matches: u64,
    root: &Value,
) -> BigDataStageSnapshot {
    let mut by_augment: HashMap<u32, AugmentBigDataStages> = HashMap::new();
    let Some(stages_obj) = root.get("stages").and_then(|v| v.as_object()) else {
        return BigDataStageSnapshot {
            version: version.to_string(),
            data_date: data_date.to_string(),
            data_path: String::new(),
            high_matches,
            fetched_at_ms: now_ms(),
            by_augment,
        };
    };

    for stage_num in 1u8..=4u8 {
        let key = stage_num.to_string();
        let Some(rows) = stages_obj.get(&key).and_then(|v| v.as_array()) else {
            continue;
        };
        for row in rows {
            let Some(aid) = row.get("id").and_then(|v| v.as_u64()).map(|n| n as u32) else {
                continue;
            };
            let Some(win_rate) = normalize_rate(row.get("winRate"), false) else {
                continue;
            };
            let pick_rate = normalize_rate(row.get("pickRate"), true).unwrap_or(0.0);
            let metric = StageAugmentMetric {
                stage: stage_num,
                rank: row.get("rank").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                tier: row
                    .get("tier")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                sample_count: row.get("sampleCount").and_then(|v| v.as_u64()).unwrap_or(0),
                win_rate,
                pick_rate,
            };
            let entry = by_augment
                .entry(aid)
                .or_insert_with(|| AugmentBigDataStages {
                    augment_id: aid,
                    stages: [None, None, None, None],
                    early_pick_share: 0.0,
                    best_stage: 0,
                });
            entry.stages[(stage_num - 1) as usize] = Some(metric);
        }
    }

    for entry in by_augment.values_mut() {
        let pr: [f64; 4] = [
            entry.stages[0].as_ref().map(|m| m.pick_rate).unwrap_or(0.0),
            entry.stages[1].as_ref().map(|m| m.pick_rate).unwrap_or(0.0),
            entry.stages[2].as_ref().map(|m| m.pick_rate).unwrap_or(0.0),
            entry.stages[3].as_ref().map(|m| m.pick_rate).unwrap_or(0.0),
        ];
        let total_pr: f64 = pr.iter().sum();
        entry.early_pick_share = if total_pr > 1e-6 {
            (pr[0] + pr[1]) / total_pr
        } else {
            0.0
        };
        let mut best_s = 0u8;
        let mut best_wr = -1.0_f64;
        for (i, slot) in entry.stages.iter().enumerate() {
            if let Some(m) = slot {
                if m.sample_count >= MIN_STAGE_SAMPLES && m.win_rate > best_wr {
                    best_wr = m.win_rate;
                    best_s = (i + 1) as u8;
                }
            }
        }
        entry.best_stage = best_s;
    }

    BigDataStageSnapshot {
        version: version.to_string(),
        data_date: data_date.to_string(),
        data_path: String::new(),
        high_matches,
        fetched_at_ms: now_ms(),
        by_augment,
    }
}

fn manifest_cache_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| {
        d.join("LeagueKit")
            .join("cache")
            .join("aramkit")
            .join("manifest-latest.json")
    })
}

fn hero_cache_path(champion_id: i64) -> Option<PathBuf> {
    dirs::config_dir().map(|d| {
        d.join("LeagueKit")
            .join("cache")
            .join("aramkit")
            .join(format!("hero-{champion_id}.json"))
    })
}

fn read_hero_disk_cache(champion_id: i64) -> Option<HeroDiskCache> {
    let p = hero_cache_path(champion_id)?;
    let txt = std::fs::read_to_string(p).ok()?;
    serde_json::from_str(&txt).ok()
}

fn write_hero_disk_cache(detail: &AramkitHeroHighElo) {
    let Some(p) = hero_cache_path(detail.champion_id) else {
        return;
    };
    let env = HeroDiskCacheWriteRef {
        fetched_at_ms: now_ms(),
        detail,
    };
    if let Ok(body) = serde_json::to_string(&env) {
        let _ = crate::sources::atomic_write_str(&p, &body);
    }
}

fn read_manifest_cache() -> Option<ManifestCache> {
    let p = manifest_cache_path()?;
    let txt = std::fs::read_to_string(p).ok()?;
    serde_json::from_str(&txt).ok()
}

fn fresh_manifest_version(now: u64) -> Option<String> {
    read_manifest_cache()
        .filter(|m| !m.version.is_empty() && now.saturating_sub(m.fetched_at_ms) < TTL_MS)
        .map(|m| m.version)
}

fn cache_version_matches(cached_version: &str, expected_manifest_version: Option<&str>) -> bool {
    match expected_manifest_version {
        Some(expected) if !expected.is_empty() => cached_version == expected,
        _ => true,
    }
}

fn write_manifest_cache(m: &ManifestCache) {
    let Some(p) = manifest_cache_path() else {
        return;
    };
    if let Ok(body) = serde_json::to_string(m) {
        let _ = crate::sources::atomic_write_str(&p, &body);
    }
}

async fn resolve_latest_manifest(client: &Client, force_refresh: bool) -> Option<ManifestCache> {
    let cached = read_manifest_cache();
    let now = now_ms();
    if !force_refresh {
        if let Some(ref c) = cached {
            if !c.data_path.is_empty() && now.saturating_sub(c.fetched_at_ms) < TTL_MS {
                return Some(c.clone());
            }
        }
    }
    let resp = match client
        .get(VERSIONS_URL)
        .header("User-Agent", UA_CHROME)
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r,
        _ => return cached,
    };
    let val = match resp.json::<Value>().await {
        Ok(v) => v,
        Err(_) => return cached,
    };
    let Some(versions) = val.get("versions").and_then(|v| v.as_array()) else {
        return cached;
    };
    for ver_obj in versions.iter().take(3) {
        let high_matches = ver_obj
            .get("highMatches")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        if high_matches < MIN_VERSION_HIGH_MATCHES {
            continue;
        }
        let data_path = ver_obj
            .get("dataPath")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim_start_matches('/')
            .to_string();
        if data_path.is_empty() {
            continue;
        }
        let m = ManifestCache {
            fetched_at_ms: now,
            version: ver_obj
                .get("version")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            data_date: ver_obj
                .get("dataDate")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            data_path,
        };
        write_manifest_cache(&m);
        return Some(m);
    }
    cached
}

/// Parse `stats/high/champion-details/{id}.json` into high-Elo skill orders and core build profiles.
pub fn parse_hero_high_elo(
    champion_id: i64,
    version: &str,
    data_date: &str,
    raw: &Value,
) -> AramkitHeroHighElo {
    let mut skills = Vec::new();
    if let Some(arr) = raw.get("skills").and_then(|v| v.as_array()) {
        for item in arr {
            let order_str = item.get("order").and_then(|v| v.as_str()).unwrap_or("");
            let order: Vec<String> = order_str
                .split('>')
                .map(|s| s.trim().to_ascii_uppercase())
                .filter(|s| matches!(s.as_str(), "Q" | "W" | "E"))
                .collect();
            if order.len() < 2 {
                continue;
            }
            skills.push(AramkitHeroSkill {
                order,
                sample_count: item
                    .get("sampleCount")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0),
                pick_rate: normalize_rate(item.get("pickRate"), true).unwrap_or(0.0),
                win_rate: normalize_rate(item.get("winRate"), true).unwrap_or(0.0),
            });
        }
    }

    let mut builds = Vec::new();
    let mut parsed_archetypes = Vec::new();
    let archetypes = raw
        .get("builds")
        .and_then(|b| b.get("filtered"))
        .and_then(|f| f.get("archetypes"))
        .and_then(|a| a.as_array());
    if let Some(archs) = archetypes {
        for arch in archs {
            let arch_key = arch
                .get("key")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let arch_pick = normalize_rate(arch.get("pickRate"), true).unwrap_or(0.0);
            let arch_win = normalize_rate(arch.get("winRate"), true).unwrap_or(0.0);
            let Some(profiles) = arch.get("profiles").and_then(|v| v.as_array()) else {
                continue;
            };
            let mut arch_profiles = Vec::new();
            for prof in profiles {
                let item_ids: Vec<u32> = prof
                    .get("itemSet")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|x| x.get("id").and_then(|id| id.as_u64()))
                            .map(|id| id as u32)
                            .filter(|&id| id > 0)
                            .collect()
                    })
                    .unwrap_or_default();
                if item_ids.is_empty() {
                    continue;
                }
                let p = AramkitHeroBuildProfile {
                    archetype: arch_key.clone(),
                    item_ids,
                    sample_count: prof
                        .get("sampleCount")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0),
                    pick_rate: normalize_rate(prof.get("pickRate"), true).unwrap_or(0.0),
                    win_rate: normalize_rate(prof.get("winRate"), true).unwrap_or(0.0),
                };
                builds.push(p.clone());
                arch_profiles.push(p);
            }
            if !arch_profiles.is_empty() {
                parsed_archetypes.push(AramkitHeroArchetype {
                    key: arch_key,
                    pick_rate: arch_pick,
                    win_rate: arch_win,
                    profiles: arch_profiles,
                });
            }
        }
    }

    let mut augment_combinations = Vec::new();
    if let Some(arr) = raw.get("augmentCombinations").and_then(|v| v.as_array()) {
        for item in arr {
            let ids: Vec<u32> = item
                .get("augmentIds")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_u64())
                        .map(|n| n as u32)
                        .filter(|&n| n > 0)
                        .collect()
                })
                .unwrap_or_default();
            if ids.len() == 2 && ids[0] != ids[1] {
                augment_combinations.push(AramkitAugmentCombo {
                    augment_ids: [ids[0], ids[1]],
                    sample_count: item
                        .get("sampleCount")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0),
                    pick_rate: normalize_rate(item.get("pickRate"), true).unwrap_or(0.0),
                    win_rate: normalize_rate(item.get("winRate"), true).unwrap_or(0.0),
                });
            }
        }
    }

    let mut summoners = Vec::new();
    if let Some(arr) = raw.get("summoners").and_then(|v| v.as_array()) {
        for item in arr {
            let ids: Vec<u32> = item
                .get("spells")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.get("id").and_then(|id| id.as_u64()))
                        .map(|n| n as u32)
                        .filter(|&n| n > 0)
                        .collect()
                })
                .unwrap_or_default();
            if ids.len() == 2 && ids[0] != ids[1] {
                summoners.push(AramkitSummonerPair {
                    spell_ids: [ids[0], ids[1]],
                    sample_count: item
                        .get("sampleCount")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0),
                    pick_rate: normalize_rate(item.get("pickRate"), true).unwrap_or(0.0),
                    win_rate: normalize_rate(item.get("winRate"), true).unwrap_or(0.0),
                });
            }
        }
    }

    let mut augment_stats: HashMap<u32, AramkitHeroAugmentProfile> = HashMap::new();
    if let Some(aug_root) = raw.get("augments") {
        if let Some(all_arr) = aug_root.get("all").and_then(|v| v.as_array()) {
            for item in all_arr {
                let id = item.get("id").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let Some(win_rate) = normalize_rate(item.get("winRate"), false) else {
                    continue;
                };
                if id == 0 {
                    continue;
                }
                let stat = AramkitHeroAugmentStat {
                    augment_id: id,
                    rank: item.get("rank").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                    tier: item
                        .get("tier")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    sample_count: item
                        .get("sampleCount")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0),
                    pick_rate: normalize_rate(item.get("pickRate"), true).unwrap_or(0.0),
                    win_rate,
                };
                let entry = augment_stats
                    .entry(id)
                    .or_insert_with(|| AramkitHeroAugmentProfile {
                        augment_id: id,
                        all: None,
                        stages: [None, None, None, None],
                    });
                entry.all = Some(stat);
            }
        }
        if let Some(stages_obj) = aug_root.get("stages").and_then(|v| v.as_object()) {
            for stage_idx in 0..4usize {
                let stage_num = (stage_idx + 1) as u8;
                let key = stage_num.to_string();
                let Some(rows) = stages_obj.get(&key).and_then(|v| v.as_array()) else {
                    continue;
                };
                for item in rows {
                    let id = item.get("id").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    let Some(win_rate) = normalize_rate(item.get("winRate"), false) else {
                        continue;
                    };
                    if id == 0 {
                        continue;
                    }
                    let metric = StageAugmentMetric {
                        stage: stage_num,
                        rank: item.get("rank").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                        tier: item
                            .get("tier")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        sample_count: item
                            .get("sampleCount")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0),
                        win_rate,
                        pick_rate: normalize_rate(item.get("pickRate"), true).unwrap_or(0.0),
                    };
                    let entry = augment_stats
                        .entry(id)
                        .or_insert_with(|| AramkitHeroAugmentProfile {
                            augment_id: id,
                            all: None,
                            stages: [None, None, None, None],
                        });
                    entry.stages[stage_idx] = Some(metric);
                }
            }
        }
    }

    let mut high_elo_items = Vec::new();
    if let Some(arr) = raw
        .get("items")
        .and_then(|v| v.get("filtered"))
        .and_then(|v| v.get("all"))
        .and_then(|v| v.as_array())
    {
        for item in arr {
            let item_id = item.get("id").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let Some(win_rate) = normalize_rate(item.get("winRate"), false) else {
                continue;
            };
            if item_id == 0 {
                continue;
            }
            high_elo_items.push(AramkitHeroItemStat {
                item_id,
                sample_count: item
                    .get("sampleCount")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0),
                pick_rate: normalize_rate(item.get("pickRate"), true).unwrap_or(0.0),
                win_rate,
            });
        }
    }

    AramkitHeroHighElo {
        champion_id,
        version: version.to_string(),
        data_date: data_date.to_string(),
        fetched_at_ms: now_ms(),
        schema_version: HERO_CACHE_SCHEMA_VERSION,
        skills,
        builds,
        augment_combinations,
        augment_stats,
        high_elo_items,
        summoners,
        archetypes: parsed_archetypes,
    }
}

fn champ_rankings_cache_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| {
        d.join("LeagueKit")
            .join("cache")
            .join("aramkit")
            .join("high-champion-rankings.json")
    })
}

/// Parse `stats/high/champion-rankings.json` into `HexHeroRankRow` with monotonic win-rate percentile grades.
pub fn parse_high_elo_champion_rankings(
    version: &str,
    data_date: &str,
    raw: &Value,
) -> HighEloChampionRankings {
    let mut rows: Vec<crate::sources::hex101::HexHeroRankRow> = Vec::new();
    if let Some(arr) = raw.get("rows").and_then(|v| v.as_array()) {
        for item in arr {
            let Some(cid) = item.get("id").and_then(|v| v.as_i64()) else {
                continue;
            };
            let win_rate = item
                .get("winRate")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let pick_rate = item
                .get("pickRate")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let rank = item.get("rank").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let tier_label = item
                .get("tier")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if cid <= 0 || win_rate <= 0.0 {
                continue;
            }
            rows.push(crate::sources::hex101::HexHeroRankRow {
                champion_id: cid,
                rank,
                rank_change: String::new(),
                tier_label,
                grade: String::new(),
                win_rate,
                pick_rate,
                partners: Vec::new(),
            });
        }
    }
    // Sort by win_rate descending so S/A/B/C/D grade is 100% monotonic with displayed win rate
    rows.sort_by(|a, b| {
        b.win_rate
            .total_cmp(&a.win_rate)
            .then_with(|| b.pick_rate.total_cmp(&a.pick_rate))
    });
    let total = rows.len().max(1);
    for (idx, row) in rows.iter_mut().enumerate() {
        row.rank = (idx + 1) as u32;
        let pct = (idx as f64) / (total as f64);
        let grade = if pct < 0.16 {
            "S"
        } else if pct < 0.40 {
            "A"
        } else if pct < 0.70 {
            "B"
        } else if pct < 0.90 {
            "C"
        } else {
            "D"
        };
        row.grade = grade.to_string();
        if row.tier_label.is_empty() {
            row.tier_label = grade.to_string();
        }
    }

    HighEloChampionRankings {
        version: version.to_string(),
        data_date: data_date.to_string(),
        fetched_at_ms: now_ms(),
        heroes: rows,
    }
}

/// Load global high-Elo 173-champion rankings from 6h disk cache or public static CDN.
pub async fn load_or_fetch_high_elo_champion_rankings(
    client: &Client,
    force_refresh: bool,
) -> HighEloChampionRankings {
    let cached: Option<HighEloChampionRankings> = champ_rankings_cache_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|txt| serde_json::from_str(&txt).ok());
    let now = now_ms();
    if !force_refresh {
        let expected_ver = fresh_manifest_version(now);
        if let Some(ref c) = cached {
            if c.heroes.len() >= 50
                && now.saturating_sub(c.fetched_at_ms) < TTL_MS
                && cache_version_matches(&c.version, expected_ver.as_deref())
            {
                return c.clone();
            }
        }
    }

    let Some(manifest) = resolve_latest_manifest(client, force_refresh).await else {
        return cached.unwrap_or_default();
    };
    let url = format!(
        "{CDN_BASE}/{}/stats/high/champion-rankings.json",
        manifest.data_path
    );
    match client.get(&url).header("User-Agent", UA_CHROME).send().await {
        Ok(resp) if resp.status().is_success() => match resp.json::<Value>().await {
            Ok(val) => {
                let parsed = parse_high_elo_champion_rankings(
                    &manifest.version,
                    &manifest.data_date,
                    &val,
                );
                if parsed.heroes.len() >= 50 {
                    if let Some(p) = champ_rankings_cache_path() {
                        if let Ok(body) = serde_json::to_string(&parsed) {
                            let _ = crate::sources::atomic_write_str(&p, &body);
                        }
                    }
                    return parsed;
                }
            }
            Err(e) => tracing::warn!("aramkit champion-rankings JSON parse error: {e}"),
        },
        Ok(resp) => tracing::warn!("aramkit champion-rankings HTTP {}", resp.status()),
        Err(e) => tracing::warn!("aramkit champion-rankings fetch error: {e}"),
    }

    cached.unwrap_or_default()
}

/// Load global high-Elo single-champion skills & core builds from 6h disk cache or public static CDN.
pub async fn load_or_fetch_hero_high_elo(
    client: &Client,
    champion_id: i64,
    force_refresh: bool,
) -> Option<AramkitHeroHighElo> {
    if champion_id <= 0 {
        return None;
    }
    let cached = read_hero_disk_cache(champion_id);
    let now = now_ms();
    if !force_refresh {
        let expected_ver = fresh_manifest_version(now);
        if let Some(ref c) = cached {
            if (!c.detail.skills.is_empty() || !c.detail.builds.is_empty())
                && c.detail.schema_version >= HERO_CACHE_SCHEMA_VERSION
                && now.saturating_sub(c.fetched_at_ms) < TTL_MS
                && cache_version_matches(&c.detail.version, expected_ver.as_deref())
            {
                return Some(c.detail.clone());
            }
        }
    }

    let Some(manifest) = resolve_latest_manifest(client, force_refresh).await else {
        return cached.map(|c| c.detail);
    };
    let url = format!(
        "{CDN_BASE}/{}/stats/high/champion-details/{champion_id}.json",
        manifest.data_path
    );
    match client.get(&url).header("User-Agent", UA_CHROME).send().await {
        Ok(resp) if resp.status().is_success() => match resp.json::<Value>().await {
            Ok(val) => {
                let detail =
                    parse_hero_high_elo(champion_id, &manifest.version, &manifest.data_date, &val);
                if !detail.skills.is_empty() || !detail.builds.is_empty() {
                    write_hero_disk_cache(&detail);
                    return Some(detail);
                }
            }
            Err(e) => tracing::warn!("aramkit hero {champion_id} JSON parse error: {e}"),
        },
        Ok(resp) => tracing::warn!("aramkit hero {champion_id} HTTP {}", resp.status()),
        Err(e) => tracing::warn!("aramkit hero {champion_id} fetch error: {e}"),
    }

    cached.map(|c| c.detail)
}

/// Load high-Elo per-stage augment rankings from 6h disk cache or public static CDN.
/// Falls back gracefully across top 3 patch entries and to expired disk cache if offline.
pub async fn load_or_fetch_bigdata_stages(
    client: &Client,
    force_refresh: bool,
) -> BigDataStageSnapshot {
    let cached = read_disk_cache();
    let now = now_ms();
    if !force_refresh {
        let expected_ver = fresh_manifest_version(now);
        if let Some(ref c) = cached {
            if !c.snapshot.by_augment.is_empty()
                && now.saturating_sub(c.fetched_at_ms) < TTL_MS
                && cache_version_matches(&c.snapshot.version, expected_ver.as_deref())
            {
                return c.snapshot.clone();
            }
        }
    }

    let manifest_val = match client
        .get(VERSIONS_URL)
        .header("User-Agent", UA_CHROME)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => match resp.json::<Value>().await {
            Ok(v) => v,
            Err(_) => return cached.map(|c| c.snapshot).unwrap_or_default(),
        },
        _ => return cached.map(|c| c.snapshot).unwrap_or_default(),
    };

    let Some(versions) = manifest_val.get("versions").and_then(|v| v.as_array()) else {
        return cached.map(|c| c.snapshot).unwrap_or_default();
    };

    for ver_obj in versions.iter().take(3) {
        let high_matches = ver_obj
            .get("highMatches")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        if high_matches < MIN_VERSION_HIGH_MATCHES {
            continue;
        }
        let version = ver_obj
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let data_path = ver_obj
            .get("dataPath")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim_start_matches('/');
        let data_date = ver_obj
            .get("dataDate")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if data_path.is_empty() {
            continue;
        }

        let rankings_url = format!("{CDN_BASE}/{data_path}/stats/high/augment-rankings.json");
        match client
            .get(&rankings_url)
            .header("User-Agent", UA_CHROME)
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => match resp.json::<Value>().await {
                Ok(val) => {
                    let snap = parse_stage_rankings(&version, &data_date, high_matches, &val);
                    if snap.by_augment.len() >= 20 {
                        write_disk_cache(&snap);
                        if !version.is_empty() {
                            write_manifest_cache(&ManifestCache {
                                fetched_at_ms: now_ms(),
                                version: version.clone(),
                                data_path: data_path.to_string(),
                                data_date: data_date.clone(),
                            });
                        }
                        return snap;
                    }
                }
                Err(e) => tracing::warn!("aramkit rankings JSON parse error ({version}): {e}"),
            },
            Ok(resp) => tracing::warn!("aramkit rankings HTTP {} ({version})", resp.status()),
            Err(e) => tracing::warn!("aramkit rankings fetch error ({version}): {e}"),
        }
    }

    cached.map(|c| c.snapshot).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_high_elo_four_stage_augment_rankings() {
        let raw = serde_json::json!({
            "stages": {
                "1": [
                    { "id": 3049, "rank": 20, "tier": "S", "sampleCount": 80000, "winRate": 0.5652, "pickRate": 0.0067 },
                    { "id": 1152, "rank": 40, "tier": "A", "sampleCount": 140000, "winRate": 0.5198, "pickRate": 0.0131 }
                ],
                "2": [
                    { "id": 3049, "rank": 35, "tier": "S", "sampleCount": 42000, "winRate": 0.5317, "pickRate": 0.0036 },
                    { "id": 1152, "rank": 45, "tier": "A", "sampleCount": 80000, "winRate": 0.5195, "pickRate": 0.0075 }
                ],
                "3": [
                    { "id": 3049, "rank": 60, "tier": "A", "sampleCount": 44000, "winRate": 0.5162, "pickRate": 0.0039 }
                ],
                "4": [
                    { "id": 3049, "rank": 70, "tier": "A", "sampleCount": 38000, "winRate": 0.5080, "pickRate": 0.0038 }
                ]
            }
        });
        let snap = parse_stage_rankings("16.23", "2026-12-02", 11_349_876, &raw);
        let ac = snap.by_augment.get(&3049).expect("armor crash");
        assert_eq!(ac.best_stage, 1);
        assert!((ac.metric_for_round(1).unwrap().win_rate - 0.5652).abs() < 1e-4);
        assert!((ac.metric_for_round(3).unwrap().win_rate - 0.5162).abs() < 1e-4);

        let sh = snap.by_augment.get(&1152).expect("steel your heart");
        assert!((sh.early_pick_share - 1.0).abs() < 1e-4);
        assert!(sh.metric_for_round(3).is_none());
    }

    #[test]
    fn cache_version_mismatch_triggers_refresh() {
        assert!(cache_version_matches("16.24", Some("16.24")));
        assert!(!cache_version_matches("16.23", Some("16.24")));
        assert!(cache_version_matches("16.23", None));
        assert!(cache_version_matches("16.23", Some("")));
    }

    #[test]
    fn parses_hero_augment_all_and_stages_with_schema_version() {
        let raw = serde_json::json!({
            "augments": {
                "all": [
                    { "id": 1030, "rank": 3, "tier": "S", "sampleCount": 81320, "pickRate": 0.185, "winRate": 0.5341 },
                    { "id": 1154, "rank": 77, "tier": "B", "sampleCount": 3973, "pickRate": 0.009, "winRate": 0.4709 }
                ],
                "stages": {
                    "1": [
                        { "id": 1030, "rank": 4, "tier": "S", "sampleCount": 21059, "pickRate": 0.0486, "winRate": 0.5418 },
                        { "id": 1154, "rank": 53, "tier": "B", "sampleCount": 2147, "pickRate": 0.005, "winRate": 0.4774 }
                    ],
                    "2": [
                        { "id": 1030, "rank": 1, "tier": "S", "sampleCount": 18691, "pickRate": 0.044, "winRate": 0.5459 }
                    ]
                }
            },
            "items": {
                "filtered": {
                    "all": [
                        { "id": 3008, "sampleCount": 107855, "pickRate": 0.1889, "winRate": 0.5244 },
                        { "id": 3089, "sampleCount": 408706, "pickRate": 0.7158, "winRate": 0.5067 }
                    ]
                }
            }
        });
        let detail = parse_hero_high_elo(45, "16.24", "2026-12-20", &raw);
        assert_eq!(detail.schema_version, HERO_CACHE_SCHEMA_VERSION);
        assert_eq!(detail.high_elo_items.len(), 2);
        assert_eq!(detail.high_elo_items[0].item_id, 3008);
        assert!((detail.high_elo_items[0].win_rate - 0.5244).abs() < 1e-4);
        let eureka = detail.augment_stats.get(&1030).expect("eureka");
        assert_eq!(eureka.all.as_ref().unwrap().tier, "S");
        assert!((eureka.qualified_metric_for_round(1).unwrap().win_rate - 0.5418).abs() < 1e-4);
        assert_eq!(eureka.best_stage(), 2);

        let spatula = detail.augment_stats.get(&1154).expect("spatula");
        assert!((spatula.qualified_metric_for_round(1).unwrap().win_rate - 0.4774).abs() < 1e-4);
        assert!(spatula.qualified_metric_for_round(3).is_none());
        assert!((spatula.qualified_all_as_metric(3).unwrap().win_rate - 0.4709).abs() < 1e-4);
    }
}
