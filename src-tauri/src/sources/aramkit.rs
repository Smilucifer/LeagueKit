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
    pub high_matches: u64,
    pub fetched_at_ms: u64,
    pub by_augment: HashMap<u32, AugmentBigDataStages>,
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
    if let Some(parent) = p.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let env = DiskCacheWriteRef {
        fetched_at_ms: now_ms(),
        snapshot: snap,
    };
    if let Ok(body) = serde_json::to_string(&env) {
        let tmp = p.with_extension("json.tmp");
        if std::fs::write(&tmp, body).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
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
        high_matches,
        fetched_at_ms: now_ms(),
        by_augment,
    }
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
        if let Some(ref c) = cached {
            if !c.snapshot.by_augment.is_empty() && now.saturating_sub(c.fetched_at_ms) < TTL_MS {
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
}
