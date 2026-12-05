//! 101.qq.com & gtimg KIWI (Hextech ARAM) data source with local disk caching.
//!
//! Verified live endpoints:
//! - Catalog (242 augments): https://game.gtimg.cn/images/lol/act/img/js/kiwi/kiwi_augments.json
//! - Global augment rank:    https://mlol.qt.qq.com/go/battle_info/odp_proxy/fuwen_aram_rune_rank_v2?augmentid_level=255
//! - Global hero rank:       https://mlol.qt.qq.com/go/battle_info/odp_proxy/fuwen_aram_hero_rank_v2?dtstatdate=<YYYYMMDD>

use crate::lcu::now_ms;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

const BASE_101: &str = "https://mlol.qt.qq.com";
const GTIMG_CATALOG_URL: &str = "https://game.gtimg.cn/images/lol/act/img/js/kiwi/kiwi_augments.json";
const REFERER_101: &str = "https://101.qq.com/";
const UA_CHROME: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";

const TTL_CATALOG_MS: u64 = 6 * 3600 * 1000;
const TTL_RANK_MS: u64 = 3600 * 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AugmentCatalogItem {
    pub id: u32,
    pub name: String,
    pub name_en: String,
    pub level: String,
    pub level_zh: String,
    pub tooltip: String,
    pub icon_url: String,
    pub small_icon_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HexAugmentRankRow {
    pub augment_id: u32,
    pub name: String,
    pub level: String,
    pub level_zh: String,
    pub tooltip: String,
    pub icon_url: String,
    /// Five-tier Hextech value rank: "夯" | "顶级" | "人上人" | "NPC" | "拉完了"
    pub value_tier: String,
    /// Global win rate (0.0..1.0), explicitly global 101 scope
    pub win_rate: f64,
    /// Average value delta vs 50% baseline (e.g. +0.0898 = +8.98%)
    pub avg_value_delta: f64,
    /// Global pick rate (0.0..1.0)
    pub pick_rate: f64,
    pub win_rank: u32,
    pub pick_rank: u32,
    pub best_hero_ids: Vec<i64>,
    pub covered_hero_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HexSynergyPartner {
    pub champion_id: i64,
    pub pick_rate: f64,
    pub win_rate: f64,
    pub rank: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HexHeroRankRow {
    pub champion_id: i64,
    pub rank: u32,
    pub rank_change: String,
    pub tier_label: String,
    pub win_rate: f64,
    pub pick_rate: f64,
    pub partners: Vec<HexSynergyPartner>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HexDataSnapshot {
    pub dtstatdate: String,
    pub fetched_at_ms: u64,
    pub catalog: HashMap<u32, AugmentCatalogItem>,
    pub augments: Vec<HexAugmentRankRow>,
    pub heroes: Vec<HexHeroRankRow>,
    pub notice: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct DiskCacheEnvelope {
    fetched_at_ms: u64,
    payload: Value,
}

fn cache_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("LeagueKit").join("cache").join("hex101"))
}

fn read_disk_cache(key: &str) -> Option<DiskCacheEnvelope> {
    let path = cache_dir()?.join(format!("{key}.json"));
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_disk_cache(key: &str, payload: &Value) {
    let Some(dir) = cache_dir() else {
        return;
    };
    let _ = std::fs::create_dir_all(&dir);
    let env = DiskCacheEnvelope {
        fetched_at_ms: now_ms(),
        payload: payload.clone(),
    };
    if let Ok(body) = serde_json::to_string(&env) {
        let _ = std::fs::write(dir.join(format!("{key}.json")), body);
    }
}

async fn fetch_json_cached(
    client: &Client,
    key: &str,
    url: &str,
    ttl_ms: u64,
    force_refresh: bool,
) -> Result<Value, String> {
    let cached = read_disk_cache(key);
    let now = now_ms();
    if !force_refresh {
        if let Some(ref c) = cached {
            if now.saturating_sub(c.fetched_at_ms) < ttl_ms {
                return Ok(c.payload.clone());
            }
        }
    }

    match client
        .get(url)
        .header("Referer", REFERER_101)
        .header("User-Agent", UA_CHROME)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            let val: Value = resp
                .json()
                .await
                .map_err(|e| format!("{key} JSON parse error: {e}"))?;
            write_disk_cache(key, &val);
            Ok(val)
        }
        Ok(resp) => {
            if let Some(c) = cached {
                Ok(c.payload)
            } else {
                Err(format!("{key} HTTP {}", resp.status()))
            }
        }
        Err(e) => {
            if let Some(c) = cached {
                Ok(c.payload)
            } else {
                Err(format!("{key} network error: {e}"))
            }
        }
    }
}

fn extract_101_inner_json(root: &Value) -> Option<Value> {
    let fvals = root.get("data")?.get("_fieldValues")?.as_object()?;
    let first = fvals.values().next()?;
    if first.is_object() {
        Some(first.clone())
    } else {
        let s = first.as_str()?;
        serde_json::from_str::<Value>(s).ok()
    }
}

fn level_to_zh(level: &str) -> String {
    match level {
        "kPrismatic" | "prismatic" => "棱彩".to_string(),
        "kGold" | "gold" => "黄金".to_string(),
        "kSilver" | "silver" => "白银".to_string(),
        other => other.to_string(),
    }
}

pub fn parse_gtimg_catalog(root: &Value) -> HashMap<u32, AugmentCatalogItem> {
    let items = root
        .as_array()
        .or_else(|| root.get("data").and_then(|d| d.as_array()));
    let Some(arr) = items else {
        return HashMap::new();
    };
    let mut map = HashMap::with_capacity(arr.len());
    for item in arr {
        let id = item
            .get("augmentID")
            .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
            .map(|n| n as u32);
        let Some(id) = id else {
            continue;
        };
        let level = item
            .get("level")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let name_en = item
            .get("name_en")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let name = item
            .get("name_cn")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&name_en)
            .to_string();
        let tooltip = item
            .get("tooltip")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| item.get("desc").and_then(|v| v.as_str()))
            .unwrap_or("")
            .to_string();
        let icon_url = item
            .get("large_Icon")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let small_icon_url = item
            .get("small_Icon")
            .and_then(|v| v.as_str())
            .unwrap_or(&icon_url)
            .to_string();

        map.insert(
            id,
            AugmentCatalogItem {
                id,
                name,
                name_en,
                level_zh: level_to_zh(&level),
                level,
                tooltip,
                icon_url,
                small_icon_url,
            },
        );
    }
    map
}

/// Assign 5-tier Hextech value label ("夯" / "顶级" / "人上人" / "NPC" / "拉完了")
/// by percentile rank of winRate within the dataset (strictly deterministic).
pub fn assign_augment_value_tiers(rows: &mut [HexAugmentRankRow]) {
    if rows.is_empty() {
        return;
    }
    let mut indices: Vec<usize> = (0..rows.len()).collect();
    indices.sort_by(|&a, &b| {
        rows[b]
            .win_rate
            .total_cmp(&rows[a].win_rate)
            .then_with(|| rows[b].pick_rate.total_cmp(&rows[a].pick_rate))
    });
    let total = indices.len() as f64;
    for (pos, idx) in indices.into_iter().enumerate() {
        let pct = (pos as f64) / total;
        let tier = if pct < 0.12 {
            "夯"
        } else if pct < 0.32 {
            "顶级"
        } else if pct < 0.62 {
            "人上人"
        } else if pct < 0.85 {
            "NPC"
        } else {
            "拉完了"
        };
        rows[idx].value_tier = tier.to_string();
    }
}

pub fn parse_global_augments(
    root: &Value,
    catalog: &HashMap<u32, AugmentCatalogItem>,
) -> (String, Vec<HexAugmentRankRow>) {
    let Some(inner) = extract_101_inner_json(root) else {
        return (String::new(), Vec::new());
    };
    let dtstatdate = inner
        .get("dtstatdate")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let list_raw = inner
        .get("augmentlist")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let mut rows = Vec::new();
    for chunk in list_raw.split('#') {
        let fields: Vec<&str> = chunk.trim().split('_').collect();
        if fields.len() < 9 {
            continue;
        }
        let Ok(aug_id) = fields[0].parse::<u32>() else {
            continue;
        };
        let pick_rate = fields[2].parse::<f64>().unwrap_or(0.0);
        let pick_rank = fields[3].parse::<u32>().unwrap_or(0);
        let win_rate = fields[5].parse::<f64>().unwrap_or(0.0);
        let win_rank = fields[6].parse::<u32>().unwrap_or(0);
        let best_hero_ids: Vec<i64> = fields[8]
            .split(',')
            .filter_map(|s| s.trim().parse::<i64>().ok())
            .collect();

        let meta = catalog.get(&aug_id);
        let name = meta
            .map(|m| m.name.clone())
            .unwrap_or_else(|| format!("强化 #{aug_id}"));
        let level = meta.map(|m| m.level.clone()).unwrap_or_default();
        let level_zh = meta
            .map(|m| m.level_zh.clone())
            .unwrap_or_else(|| "未知".to_string());
        let tooltip = meta.map(|m| m.tooltip.clone()).unwrap_or_default();
        let icon_url = meta.map(|m| m.icon_url.clone()).unwrap_or_default();
        let covered_hero_count = best_hero_ids.len();

        rows.push(HexAugmentRankRow {
            augment_id: aug_id,
            name,
            level,
            level_zh,
            tooltip,
            icon_url,
            value_tier: "NPC".to_string(),
            win_rate,
            avg_value_delta: ((win_rate - 0.50) * 10000.0).round() / 10000.0,
            pick_rate,
            win_rank,
            pick_rank,
            best_hero_ids,
            covered_hero_count,
        });
    }

    assign_augment_value_tiers(&mut rows);
    rows.sort_by(|a, b| b.win_rate.total_cmp(&a.win_rate));
    (dtstatdate, rows)
}

pub fn parse_hero_rank_v2(root: &Value) -> Vec<HexHeroRankRow> {
    let Some(inner) = extract_101_inner_json(root) else {
        return Vec::new();
    };
    let list_raw = inner
        .get("listcollect")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let mut rows = Vec::new();
    for chunk in list_raw.split('#') {
        let fields: Vec<&str> = chunk.trim().split('_').collect();
        if fields.len() < 5 {
            continue;
        }
        let Ok(champion_id) = fields[0].parse::<i64>() else {
            continue;
        };
        let rank = fields[1].parse::<u32>().unwrap_or(0);
        let rank_change = fields[2].to_string();
        let win_rate = fields[3].parse::<f64>().unwrap_or(0.0);
        let pick_rate = fields[4].parse::<f64>().unwrap_or(0.0);

        let mut partners = Vec::new();
        if fields.len() >= 6 {
            for pchunk in fields[5].split('&').take(6) {
                let pf: Vec<&str> = pchunk.split(',').collect();
                if pf.len() >= 4 {
                    if let Ok(pid) = pf[0].trim().parse::<i64>() {
                        partners.push(HexSynergyPartner {
                            champion_id: pid,
                            pick_rate: pf[1].trim().parse::<f64>().unwrap_or(0.0),
                            win_rate: pf[2].trim().parse::<f64>().unwrap_or(0.0),
                            rank: pf[3].trim().parse::<u32>().unwrap_or(0),
                        });
                    }
                }
            }
        }

        rows.push(HexHeroRankRow {
            champion_id,
            rank,
            rank_change,
            tier_label: "T2".to_string(),
            win_rate,
            pick_rate,
            partners,
        });
    }

    rows.sort_by_key(|r| if r.rank == 0 { u32::MAX } else { r.rank });
    let total = rows.len().max(1) as f64;
    for (idx, row) in rows.iter_mut().enumerate() {
        let pct = (idx as f64) / total;
        row.tier_label = if pct < 0.10 {
            "T0".to_string()
        } else if pct < 0.30 {
            "T1".to_string()
        } else if pct < 0.60 {
            "T2".to_string()
        } else if pct < 0.85 {
            "T3".to_string()
        } else {
            "T4".to_string()
        };
    }
    rows
}

pub async fn load_or_fetch_hex_data(force_refresh: bool) -> HexDataSnapshot {
    let client = match Client::builder().timeout(Duration::from_secs(10)).build() {
        Ok(c) => c,
        Err(e) => {
            return HexDataSnapshot {
                notice: Some(format!("HTTP 客户端初始化失败：{e}")),
                ..Default::default()
            };
        }
    };

    let aug_url = format!(
        "{BASE_101}/go/battle_info/odp_proxy/fuwen_aram_rune_rank_v2?augmentid_level=255"
    );
    let (cat_res, aug_res) = tokio::join!(
        fetch_json_cached(&client, "kiwi-catalog", GTIMG_CATALOG_URL, TTL_CATALOG_MS, force_refresh),
        fetch_json_cached(&client, "global-augments", &aug_url, TTL_RANK_MS, force_refresh),
    );

    let mut notices = Vec::new();
    let catalog = match cat_res {
        Ok(v) => parse_gtimg_catalog(&v),
        Err(e) => {
            notices.push(format!("强化目录拉取失败({e})"));
            HashMap::new()
        }
    };

    let (dtstatdate, augments) = match aug_res {
        Ok(v) => parse_global_augments(&v, &catalog),
        Err(e) => {
            notices.push(format!("全局强化榜拉取失败({e})"));
            (String::new(), Vec::new())
        }
    };

    let heroes = if !dtstatdate.is_empty() {
        let hero_url = format!(
            "{BASE_101}/go/battle_info/odp_proxy/fuwen_aram_hero_rank_v2?dtstatdate={dtstatdate}"
        );
        match fetch_json_cached(&client, "global-heroes", &hero_url, TTL_RANK_MS, force_refresh).await {
            Ok(v) => parse_hero_rank_v2(&v),
            Err(e) => {
                notices.push(format!("英雄强度榜拉取失败({e})"));
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };

    HexDataSnapshot {
        dtstatdate,
        fetched_at_ms: now_ms(),
        catalog,
        augments,
        heroes,
        notice: if notices.is_empty() {
            None
        } else {
            Some(notices.join(" · "))
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_101_global_augments_and_assigns_five_value_tiers() {
        let cat_json = serde_json::json!([
            { "augmentID": 1004, "name_cn": "珠光护手", "name_en": "Jeweled", "level": "kPrismatic", "tooltip": "技能可暴击", "large_Icon": "https://img/1004.png" }
        ]);
        let catalog = parse_gtimg_catalog(&cat_json);
        assert_eq!(catalog.get(&1004).unwrap().name, "珠光护手");

        let raw = serde_json::json!({
            "code": 0,
            "data": {
                "_fieldValues": {
                    "R1": r#"{"dtstatdate":"20261205","augmentlist":"1004_255_0.3158_27_0_0.5898_11_0_13,4,145#1002_255_0.09_141_0_0.4600_199_0_223"}"#
                }
            }
        });
        let (date, rows) = parse_global_augments(&raw, &catalog);
        assert_eq!(date, "20261205");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "珠光护手");
        assert_eq!(rows[0].value_tier, "夯");
        assert!((rows[0].avg_value_delta - 0.0898).abs() < 1e-4);
        assert_eq!(rows[0].covered_hero_count, 3);
    }

    #[test]
    fn parses_101_hero_rank_v2_listcollect() {
        let raw = serde_json::json!({
            "code": 0,
            "data": {
                "_fieldValues": {
                    "R15380": r#"{"listcollect":"223_1_未变化_0.5443_0.1445_4,0.0566,0.6075,1&157,0.0532,0.6112,2#104_2_+1_0.5100_0.0900_25,0.04,0.55,1"}"#
                }
            }
        });
        let heroes = parse_hero_rank_v2(&raw);
        assert_eq!(heroes.len(), 2);
        assert_eq!(heroes[0].champion_id, 223);
        assert_eq!(heroes[0].tier_label, "T0");
        assert_eq!(heroes[0].partners.len(), 2);
        assert_eq!(heroes[0].partners[0].champion_id, 4);
    }
}
