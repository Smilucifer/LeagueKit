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

const BASE_101: &str = "https://mlol.qt.qq.com";
const GTIMG_CATALOG_URL: &str = "https://game.gtimg.cn/images/lol/act/img/js/kiwi/kiwi_augments.json";
const REFERER_101: &str = "https://101.qq.com/";
const UA_CHROME: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";

const TTL_CATALOG_MS: u64 = 6 * 3600 * 1000;
const TTL_RANK_MS: u64 = 3600 * 1000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HexSynergyPartner {
    pub champion_id: i64,
    pub pick_rate: f64,
    pub win_rate: f64,
    pub rank: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HexHeroRankRow {
    pub champion_id: i64,
    pub rank: u32,
    pub rank_change: String,
    pub tier_label: String,
    /// HexBox-style S/A/B/C/D letter grade derived from 101 rank percentile
    #[serde(default)]
    pub grade: String,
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
    #[serde(default)]
    pub high_elo_heroes: Vec<HexHeroRankRow>,
    #[serde(default)]
    pub high_elo_version: Option<String>,
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HexHeroAugmentPick {
    pub augment_id: u32,
    pub rank: u32,
    pub level: String,
    pub tier: String,
    pub pick_rate: f64,
    pub grade: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HexBuildItemRow {
    pub item_ids: Vec<u32>,
    pub pick_rate: Option<f64>,
    pub win_rate: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HexSkillPlan {
    pub qwe: Vec<String>,
    pub seq: Vec<String>,
    pub pick_rate: Option<f64>,
    pub win_rate: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeroKiwiGuideSummary {
    /// Human-readable primary/secondary skill priority, e.g. "主E副Q", "主Q副W"
    pub skill_main_label: String,
    /// Ordered base skills, e.g. ["E", "Q", "W"]
    pub skill_order: Vec<String>,
    /// Data provenance label, e.g. "海斗精修 + 高分数据" | "高分胜率最优" | "101 兜底"
    pub source_label: String,
    /// True when curated high-elo KIWI guide rules were applied
    pub is_curated: bool,
    /// Concise skill-order explanation
    pub skill_reason: Option<String>,
    /// Concise gameplay tip
    pub play_tip: Option<String>,
    /// Concise build/pitfall warning
    pub avoid_tip: Option<String>,
    /// True when Luden's Companion (6655) was demoted/filtered in favor of a stronger core
    pub luden_filtered: bool,
    /// Patch version of high-elo dataset when merged (e.g. "16.24")
    pub data_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HexAugmentCombo {
    pub augment_ids: [u32; 2],
    pub sample_count: u64,
    pub pick_rate: f64,
    pub win_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HexSummonerPair {
    pub spell_ids: [u32; 2],
    pub sample_count: u64,
    pub pick_rate: f64,
    pub win_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HexBuildArchetype {
    pub key: String,
    pub label: String,
    pub pick_rate: f64,
    pub win_rate: f64,
    pub core: Vec<HexBuildItemRow>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HexHeroBuildDetail {
    pub champion_id: i64,
    pub dtstatdate: String,
    pub fetched_at_ms: u64,
    pub augments: Vec<HexHeroAugmentPick>,
    pub starter: Vec<HexBuildItemRow>,
    pub boots: Vec<HexBuildItemRow>,
    pub core: Vec<HexBuildItemRow>,
    pub first_items: Vec<HexBuildItemRow>,
    pub situational: Vec<HexBuildItemRow>,
    pub skills: Vec<HexSkillPlan>,
    #[serde(default, skip_serializing)]
    pub partners: Vec<HexSynergyPartner>,
    #[serde(default)]
    pub guide: Option<HeroKiwiGuideSummary>,
    #[serde(default, skip_serializing)]
    pub augment_combos: Vec<HexAugmentCombo>,
    #[serde(default)]
    pub hero_augment_stages: HashMap<u32, crate::sources::aramkit::AramkitHeroAugmentProfile>,
    #[serde(default)]
    pub summoners: Vec<HexSummonerPair>,
    #[serde(default)]
    pub build_archetypes: Vec<HexBuildArchetype>,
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

#[derive(Serialize)]
struct DiskCacheWriteRef<'a> {
    fetched_at_ms: u64,
    payload: &'a Value,
}

fn write_disk_cache(key: &str, payload: &Value) {
    let Some(dir) = cache_dir() else {
        return;
    };
    let _ = std::fs::create_dir_all(&dir);
    let env = DiskCacheWriteRef {
        fetched_at_ms: now_ms(),
        payload,
    };
    if let Ok(body) = serde_json::to_string(&env) {
        let final_path = dir.join(format!("{key}.json"));
        let _ = crate::sources::atomic_write_str(&final_path, &body);
    }
}

fn is_valid_101_payload(key: &str, val: &Value) -> bool {
    if key == "kiwi-catalog" {
        return val.as_array().map(|a| !a.is_empty()).unwrap_or(false)
            || val
                .get("data")
                .and_then(|v| v.as_array())
                .map(|a| !a.is_empty())
                .unwrap_or(false)
            || val
                .get("augments")
                .and_then(|v| v.as_array())
                .map(|a| !a.is_empty())
                .unwrap_or(false);
    }
    if let Some(code) = val.get("code").and_then(|v| v.as_i64()) {
        if code != 0 {
            return false;
        }
    }
    if let Some(status) = val.get("status").and_then(|v| v.as_i64()) {
        if status != 0 {
            return false;
        }
    }
    extract_101_inner_json(val).is_some()
}

async fn fetch_json_cached(
    client: &Client,
    key: &str,
    url: &str,
    ttl_ms: u64,
    force_refresh: bool,
) -> Result<Value, String> {
    let key_owned = key.to_string();
    let cached = tokio::task::spawn_blocking(move || {
        let _prio = crate::ocr::BgThreadPriorityGuard::enter();
        read_disk_cache(&key_owned)
    })
    .await
    .ok()
    .flatten();
    let now = now_ms();
    if !force_refresh {
        if let Some(ref c) = cached {
            if now.saturating_sub(c.fetched_at_ms) < ttl_ms && is_valid_101_payload(key, &c.payload)
            {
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
        Ok(resp) if resp.status().is_success() => match resp.json::<Value>().await {
            Ok(val) if is_valid_101_payload(key, &val) => {
                let k_w = key.to_string();
                let v_w = val.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    let _prio = crate::ocr::BgThreadPriorityGuard::enter();
                    write_disk_cache(&k_w, &v_w);
                })
                .await;
                Ok(val)
            }
            Ok(_) => {
                if let Some(c) = cached.filter(|c| is_valid_101_payload(key, &c.payload)) {
                    tracing::warn!("{key}: 101 payload rejected, falling back to cached copy");
                    Ok(c.payload)
                } else {
                    Err(format!("{key} invalid payload"))
                }
            }
            Err(e) => {
                if let Some(c) = cached.filter(|c| is_valid_101_payload(key, &c.payload)) {
                    tracing::warn!("{key} JSON parse error ({e}), falling back to cached copy");
                    Ok(c.payload)
                } else {
                    Err(format!("{key} JSON parse error: {e}"))
                }
            }
        },
        Ok(resp) => {
            if let Some(c) = cached.filter(|c| is_valid_101_payload(key, &c.payload)) {
                Ok(c.payload)
            } else {
                Err(format!("{key} HTTP {}", resp.status()))
            }
        }
        Err(e) => {
            if let Some(c) = cached.filter(|c| is_valid_101_payload(key, &c.payload)) {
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
            grade: "B".to_string(),
            win_rate,
            pick_rate,
            partners,
        });
    }

    // Compute S/A/B/C/D (T0..T4) strictly by win-rate percentile so the hero grade badge,
    // displayed winRate, and ★ best-pick star are 100% monotonic and never contradict each other.
    let mut wr_order: Vec<usize> = (0..rows.len()).collect();
    wr_order.sort_by(|&a, &b| {
        rows[b]
            .win_rate
            .total_cmp(&rows[a].win_rate)
            .then_with(|| rows[b].pick_rate.total_cmp(&rows[a].pick_rate))
            .then_with(|| rows[a].champion_id.cmp(&rows[b].champion_id))
    });
    let total = rows.len().max(1) as f64;
    for (wr_idx, row_idx) in wr_order.into_iter().enumerate() {
        let pct = (wr_idx as f64) / total;
        let (tier, grade) = if pct < 0.12 {
            ("T0", "S")
        } else if pct < 0.35 {
            ("T1", "A")
        } else if pct < 0.65 {
            ("T2", "B")
        } else if pct < 0.88 {
            ("T3", "C")
        } else {
            ("T4", "D")
        };
        rows[row_idx].tier_label = tier.to_string();
        rows[row_idx].grade = grade.to_string();
    }
    rows.sort_by(|a, b| {
        b.win_rate
            .total_cmp(&a.win_rate)
            .then_with(|| a.rank.cmp(&b.rank))
    });
    rows
}

pub async fn load_or_fetch_hex_data(client: &Client, force_refresh: bool) -> HexDataSnapshot {
    let aug_url = format!(
        "{BASE_101}/go/battle_info/odp_proxy/fuwen_aram_rune_rank_v2?augmentid_level=255"
    );
    let (cat_res, aug_res) = tokio::join!(
        fetch_json_cached(client, "kiwi-catalog", GTIMG_CATALOG_URL, TTL_CATALOG_MS, force_refresh),
        fetch_json_cached(client, "global-augments", &aug_url, TTL_RANK_MS, force_refresh),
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
        match fetch_json_cached(client, "global-heroes", &hero_url, TTL_RANK_MS, force_refresh).await {
            Ok(v) => parse_hero_rank_v2(&v),
            Err(e) => {
                notices.push(format!("英雄强度榜拉取失败({e})"));
                Vec::new()
            }
        }
    } else if let Some(cached) = read_disk_cache("global-heroes") {
        parse_hero_rank_v2(&cached.payload)
    } else {
        Vec::new()
    };

    HexDataSnapshot {
        dtstatdate,
        fetched_at_ms: now_ms(),
        catalog,
        augments,
        heroes,
        high_elo_heroes: Vec::new(),
        high_elo_version: None,
        notice: if notices.is_empty() {
            None
        } else {
            Some(notices.join(" · "))
        },
    }
}

fn parse_basis_ratio(v: Option<&Value>) -> Option<f64> {
    let raw = v?.as_f64().or_else(|| v?.as_str()?.parse::<f64>().ok())?;
    if !raw.is_finite() || raw < 0.0 {
        return None;
    }
    let ratio = if raw > 1.0 { raw / 10000.0 } else { raw };
    Some((ratio * 10000.0).round() / 10000.0)
}

fn split_101_pipe_records(raw: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for chunk in raw.split('#') {
        let mut s = chunk.trim();
        if s.is_empty() {
            continue;
        }
        if let Some((head, rest)) = s.split_once(':') {
            if !head.is_empty() && head.len() <= 12 {
                s = rest.trim();
            }
        }
        let fields: Vec<String> = s.split('|').map(|f| f.trim().to_string()).collect();
        if fields.len() >= 4 {
            out.push(fields);
        }
    }
    out
}

fn parse_hero_augment_rows(raw: &str) -> Vec<HexHeroAugmentPick> {
    let mut rows = Vec::new();
    for fields in split_101_pipe_records(raw) {
        if fields.len() < 5 {
            continue;
        }
        let rank = fields[0].parse::<u32>().unwrap_or(0);
        let Ok(augment_id) = fields[2].parse::<u32>() else {
            continue;
        };
        let level = fields[3].clone();
        let tier = match level.as_str() {
            "kSilver" => "silver",
            "kGold" => "gold",
            "kPrismatic" => "prismatic",
            _ => "",
        }
        .to_string();
        let pick_rate = fields[4].parse::<f64>().unwrap_or(0.0);
        let grade = fields.get(5).cloned().unwrap_or_default();
        rows.push(HexHeroAugmentPick {
            augment_id,
            rank,
            level,
            tier,
            pick_rate,
            grade,
        });
    }
    rows
}

fn parse_pipe_item_rows(raw: &str) -> Vec<HexBuildItemRow> {
    let mut rows = Vec::new();
    for chunk in raw.split('#') {
        let s = chunk.trim();
        if s.is_empty() {
            continue;
        }
        let parts: Vec<&str> = s.split('$').collect();
        let item_ids: Vec<u32> = parts[0]
            .split(',')
            .filter_map(|x| x.trim().parse::<u32>().ok())
            .collect();
        if item_ids.is_empty() {
            continue;
        }
        let pick_rate = parts.get(1).and_then(|p| p.trim().parse::<f64>().ok());
        let win_rate = parts.get(2).and_then(|p| p.trim().parse::<f64>().ok());
        rows.push(HexBuildItemRow {
            item_ids,
            pick_rate,
            win_rate,
        });
    }
    rows
}

fn extract_json_map(raw: Option<&Value>) -> Option<serde_json::Map<String, Value>> {
    match raw {
        Some(Value::Object(m)) => Some(m.clone()),
        Some(Value::String(s)) => serde_json::from_str::<Value>(s)
            .ok()
            .and_then(|v| v.as_object().cloned()),
        _ => None,
    }
}

fn parse_json_item_rows(raw: Option<&Value>, key: &str) -> Vec<HexBuildItemRow> {
    let Some(obj) = extract_json_map(raw) else {
        return Vec::new();
    };

    let mut ordered: Vec<(usize, HexBuildItemRow)> = Vec::new();
    for (order, val) in &obj {
        let Some(item) = val.as_object() else {
            continue;
        };
        let ids_str = item.get(key).and_then(|v| v.as_str()).unwrap_or("");
        let item_ids: Vec<u32> = ids_str
            .replace(',', "&")
            .split('&')
            .filter_map(|x| x.trim().parse::<u32>().ok())
            .collect();
        if item_ids.is_empty() {
            continue;
        }
        let idx = order.parse::<usize>().unwrap_or(ordered.len() + 1);
        ordered.push((
            idx,
            HexBuildItemRow {
                item_ids,
                win_rate: parse_basis_ratio(item.get("winrate")),
                pick_rate: parse_basis_ratio(item.get("showrate")),
            },
        ));
    }
    ordered.sort_by_key(|(idx, _)| *idx);
    ordered.into_iter().map(|(_, row)| row).collect()
}

fn map_skill_token(tok: &str) -> String {
    match tok.trim() {
        "1" => "Q".to_string(),
        "2" => "W".to_string(),
        "3" => "E".to_string(),
        "4" => "R".to_string(),
        other => other.to_string(),
    }
}

fn parse_skill_plans(raw: Option<&Value>) -> Vec<HexSkillPlan> {
    let Some(obj) = extract_json_map(raw) else {
        return Vec::new();
    };

    let mut plans = Vec::new();
    for val in obj.values() {
        let Some(plan) = val.as_object() else {
            continue;
        };
        let qwe: Vec<String> = plan
            .get("qwe")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .split('&')
            .filter(|s| !s.trim().is_empty())
            .map(map_skill_token)
            .collect();
        if qwe.is_empty() {
            continue;
        }
        let mut best_seq: Vec<String> = Vec::new();
        let mut best_wr = -1.0_f64;
        if let Some(sks) = plan.get("sks").and_then(|v| v.as_object()) {
            for sub in sks.values() {
                let Some(sub_obj) = sub.as_object() else {
                    continue;
                };
                let seq: Vec<String> = sub_obj
                    .get("sk")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .split('&')
                    .filter(|s| !s.trim().is_empty())
                    .map(map_skill_token)
                    .collect();
                let wr = parse_basis_ratio(sub_obj.get("sk_w")).unwrap_or(0.0);
                if !seq.is_empty() && wr > best_wr {
                    best_wr = wr;
                    best_seq = seq;
                }
            }
        }
        plans.push(HexSkillPlan {
            qwe,
            seq: best_seq,
            pick_rate: parse_basis_ratio(plan.get("qwe_s")),
            win_rate: parse_basis_ratio(plan.get("qwe_w")),
        });
    }
    // Sort by win_rate descending among plans with >=5% pick_rate; if both fall below 5%, sort by pick_rate first
    plans.sort_by(|a, b| {
        let a_ok = a.pick_rate.unwrap_or(0.0) >= 0.05;
        let b_ok = b.pick_rate.unwrap_or(0.0) >= 0.05;
        b_ok.cmp(&a_ok).then_with(|| {
            if a_ok {
                b.win_rate
                    .unwrap_or(0.0)
                    .total_cmp(&a.win_rate.unwrap_or(0.0))
                    .then_with(|| {
                        b.pick_rate
                            .unwrap_or(0.0)
                            .total_cmp(&a.pick_rate.unwrap_or(0.0))
                    })
            } else {
                b.pick_rate
                    .unwrap_or(0.0)
                    .total_cmp(&a.pick_rate.unwrap_or(0.0))
                    .then_with(|| {
                        b.win_rate
                            .unwrap_or(0.0)
                            .total_cmp(&a.win_rate.unwrap_or(0.0))
                    })
            }
        })
    });
    plans
}

fn parse_hero_partners(raw: &str) -> Vec<HexSynergyPartner> {
    let mut rows = Vec::new();
    for chunk in raw.split('#') {
        let fields: Vec<&str> = chunk.trim().split('|').collect();
        if fields.len() < 4 {
            continue;
        }
        let Ok(champion_id) = fields[0].trim().parse::<i64>() else {
            continue;
        };
        rows.push(HexSynergyPartner {
            champion_id,
            win_rate: fields[1].trim().parse::<f64>().unwrap_or(0.0),
            pick_rate: fields[2].trim().parse::<f64>().unwrap_or(0.0),
            rank: fields[3].trim().parse::<u32>().unwrap_or(0),
        });
    }
    rows.sort_by_key(|r| if r.rank == 0 { u32::MAX } else { r.rank });
    rows
}

/// Parse 101 `itemover_rec` full 6-item build rows:
/// `"1_3009,3116,3742,4401,6653,6657_0.0753_0.4452;2_..."`
/// Falls back to `parse_pipe_item_rows` if payload uses `#`/`$` delimiters instead.
fn parse_itemover_rows(raw: &str) -> Vec<HexBuildItemRow> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.contains('_') && trimmed.contains(',') {
        let mut rows = Vec::new();
        for chunk in trimmed.split(';') {
            let parts: Vec<&str> = chunk.trim().split('_').collect();
            if parts.len() < 4 {
                continue;
            }
            let item_ids: Vec<u32> = parts[1]
                .split(',')
                .filter_map(|s| s.trim().parse::<u32>().ok())
                .filter(|&id| id > 0)
                .collect();
            if item_ids.is_empty() {
                continue;
            }
            let pick_rate = parts[2].trim().parse::<f64>().ok();
            let win_rate = parts[3].trim().parse::<f64>().ok();
            rows.push(HexBuildItemRow {
                item_ids,
                pick_rate,
                win_rate,
            });
        }
        if !rows.is_empty() {
            // Gate out ultra-low-sample (<0.5% pick rate) full-build noise whenever viable routes exist,
            // then sort by win_rate descending (tie-break pick_rate descending).
            const MIN_FULL_BUILD_PICK_RATE: f64 = 0.005;
            let has_viable = rows
                .iter()
                .any(|r| r.pick_rate.unwrap_or(0.0) >= MIN_FULL_BUILD_PICK_RATE);
            rows.sort_by(|a, b| {
                let a_ok = !has_viable || a.pick_rate.unwrap_or(0.0) >= MIN_FULL_BUILD_PICK_RATE;
                let b_ok = !has_viable || b.pick_rate.unwrap_or(0.0) >= MIN_FULL_BUILD_PICK_RATE;
                b_ok.cmp(&a_ok)
                    .then_with(|| {
                        b.win_rate
                            .unwrap_or(0.0)
                            .total_cmp(&a.win_rate.unwrap_or(0.0))
                    })
                    .then_with(|| {
                        b.pick_rate
                            .unwrap_or(0.0)
                            .total_cmp(&a.pick_rate.unwrap_or(0.0))
                    })
            });
            return rows;
        }
    }
    parse_pipe_item_rows(trimmed)
}

/// Parse 101 `fuwen_hero_rank?championid=<id>` response into structured build, skills, and hero-specific augment ranks.
pub fn parse_hero_build_detail(root: &Value, champion_id: i64) -> HexHeroBuildDetail {
    let Some(inner) = extract_101_inner_json(root) else {
        return HexHeroBuildDetail {
            champion_id,
            fetched_at_ms: now_ms(),
            notice: Some("未解析到该英雄 101 出装与强化数据".to_string()),
            ..Default::default()
        };
    };

    let dtstatdate = inner
        .get("dtstatdate")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let irank_raw = inner
        .get("augment_json_irank")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let tiered_raw = inner
        .get("augment_json")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let mut irank = parse_hero_augment_rows(irank_raw);
    let tiered = parse_hero_augment_rows(tiered_raw);
    if irank.is_empty() {
        irank = tiered.clone();
    }
    let tiered_map: HashMap<u32, &HexHeroAugmentPick> =
        tiered.iter().map(|r| (r.augment_id, r)).collect();

    let mut deduped: HashMap<u32, HexHeroAugmentPick> = HashMap::new();
    for mut row in irank {
        if row.tier.is_empty() {
            if let Some(extra) = tiered_map.get(&row.augment_id) {
                row.tier = extra.tier.clone();
                if row.level.is_empty() {
                    row.level = extra.level.clone();
                }
            }
        }
        let replace = deduped
            .get(&row.augment_id)
            .map(|prev| {
                let nr = if row.rank == 0 { u32::MAX } else { row.rank };
                let pr = if prev.rank == 0 { u32::MAX } else { prev.rank };
                nr < pr
            })
            .unwrap_or(true);
        if replace {
            deduped.insert(row.augment_id, row);
        }
    }
    let mut augments: Vec<HexHeroAugmentPick> = deduped.into_values().collect();
    augments.sort_by_key(|r| if r.rank == 0 { u32::MAX } else { r.rank });

    HexHeroBuildDetail {
        champion_id,
        dtstatdate,
        fetched_at_ms: now_ms(),
        augments,
        starter: parse_pipe_item_rows(inner.get("itemout").and_then(|v| v.as_str()).unwrap_or("")),
        boots: parse_pipe_item_rows(inner.get("itemshoes").and_then(|v| v.as_str()).unwrap_or("")),
        core: parse_json_item_rows(inner.get("itemcore_json"), "itemcore"),
        first_items: parse_json_item_rows(inner.get("itemone_json"), "itemone"),
        situational: parse_itemover_rows(
            inner
                .get("itemover_rec")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
        ),
        skills: parse_skill_plans(inner.get("skill_json")),
        partners: parse_hero_partners(
            inner
                .get("championid_json")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
        ),
        guide: None,
        augment_combos: Vec::new(),
        hero_augment_stages: HashMap::new(),
        summoners: Vec::new(),
        build_archetypes: Vec::new(),
        notice: None,
    }
}

pub async fn load_or_fetch_hero_build(
    client: &Client,
    champion_id: i64,
    force_refresh: bool,
) -> HexHeroBuildDetail {
    if champion_id <= 0 {
        return HexHeroBuildDetail::default();
    }
    let key = format!("hero-{champion_id}");
    let url = format!("{BASE_101}/go/battle_info/odp_proxy/fuwen_hero_rank?championid={champion_id}");
    match fetch_json_cached(client, &key, &url, TTL_RANK_MS, force_refresh).await {
        Ok(val) => parse_hero_build_detail(&val, champion_id),
        Err(e) => HexHeroBuildDetail {
            champion_id,
            fetched_at_ms: now_ms(),
            notice: Some(format!("101 本英雄出装拉取失败({e})")),
            ..Default::default()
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
                    "R15380": r#"{"listcollect":"223_1_未变化_0.5443_0.1445_4,0.0566,0.6075,1&157,0.0532,0.6112,2#104_2_+1_0.5100_0.0900_25,0.04,0.55,1#29_92_0_0.4750_0.0807#711_132_0_0.4922_0.0213"}"#
                }
            }
        });
        let heroes = parse_hero_rank_v2(&raw);
        assert_eq!(heroes.len(), 4);
        // Sorted strictly by win_rate descending so higher WR always gets equal or better grade
        assert_eq!(heroes[0].champion_id, 223);
        assert_eq!(heroes[0].tier_label, "T0");
        assert_eq!(heroes[0].grade, "S");
        assert_eq!(heroes[0].partners.len(), 2);
        assert_eq!(heroes[0].partners[0].champion_id, 4);
        // Vex (711, 49.22%) MUST rank above Twitch (29, 47.50%) despite Twitch's higher 101 popularity rank
        let vex = heroes.iter().find(|h| h.champion_id == 711).unwrap();
        let twitch = heroes.iter().find(|h| h.champion_id == 29).unwrap();
        assert!(vex.win_rate > twitch.win_rate);
        assert_ne!(vex.grade, "D");
        assert!(matches!(
            (vex.grade.as_str(), twitch.grade.as_str()),
            ("A" | "B", "C" | "D") | ("B", "B")
        ));
    }

    #[test]
    fn parses_101_hero_build_detail_augments_items_skills() {
        let inner = serde_json::json!({
            "dtstatdate": "20261206",
            "augment_json_irank": "kPrismatic:1|223|1004|kPrismatic|0.2450|S#kGold:2|223|1022|kGold|0.1810|A",
            "itemout": "3112,2003$0.6120$0.5410",
            "itemshoes": "3111$0.4800$0.5320",
            "itemcore_json": r#"{"1":{"itemcore":"3084&3083&3075","winrate":"5820","showrate":"3140"}}"#,
            "itemone_json": r#"{"1":{"itemone":"3084","winrate":"5610","showrate":"6200"}}"#,
            "itemover_rec": "1_3009,3116,3742,4401,6653,6657_0.0753_0.4452;2_3009,3116,4401,4633,6653,6657_0.0072_0.5421",
            "skill_json": r#"{"1":{"qwe":"1&3&2","qwe_s":"6800","qwe_w":"5420","sks":{"1":{"sk":"1&2&3&1&1&4","sk_s":"4200","sk_w":"5500"}}}}"#,
            "championid_json": "4|0.6075|0.0566|1#157|0.5900|0.0410|2"
        });
        let raw = serde_json::json!({
            "code": 0,
            "data": { "_fieldValues": { "R1": inner.to_string() } }
        });
        let detail = parse_hero_build_detail(&raw, 223);
        assert_eq!(detail.champion_id, 223);
        assert_eq!(detail.augments.len(), 2);
        assert_eq!(detail.situational.len(), 2);
        // Sorted by win_rate descending: 0.5421 row comes first with all 6 items parsed
        assert_eq!(detail.situational[0].item_ids, vec![3009, 3116, 4401, 4633, 6653, 6657]);
        assert!((detail.situational[0].win_rate.unwrap() - 0.5421).abs() < 1e-4);
        assert_eq!(detail.augments[0].augment_id, 1004);
        assert_eq!(detail.augments[0].grade, "S");
        assert_eq!(detail.core[0].item_ids, vec![3084, 3083, 3075]);
        assert!((detail.core[0].win_rate.unwrap() - 0.582).abs() < 1e-4);
        assert_eq!(detail.skills[0].qwe, vec!["Q", "E", "W"]);
        assert_eq!(detail.skills[0].seq, vec!["Q", "W", "E", "Q", "Q", "R"]);
        assert_eq!(detail.partners.len(), 2);

        // Ultra-low-sample (<0.5% pick rate) 6-item build must not outrank viable routes
        let noisy_rows = parse_itemover_rows(
            "1_3009,3116,3742,4401,6653,6657_0.0012_0.6800;2_3009,3116,4401,4633,6653,6657_0.0072_0.5421",
        );
        assert_eq!(noisy_rows[0].item_ids, vec![3009, 3116, 4401, 4633, 6653, 6657]);
    }
}
