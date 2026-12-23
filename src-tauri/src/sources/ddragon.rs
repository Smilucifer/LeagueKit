//! Data Dragon metadata loader with version-bound disk cache.

use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

const FALLBACK_VERSION: &str = "16.23.1";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChampionMeta {
    pub id: i64,
    pub key: String,
    pub name: String,
    pub title: String,
    pub tags: Vec<String>,
    pub icon_url: String,
    #[serde(default)]
    pub attack_rating: u8,
    #[serde(default)]
    pub magic_rating: u8,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemMeta {
    pub id: u32,
    pub name: String,
    pub gold_total: u32,
    #[serde(default)]
    pub from: Vec<u32>,
    pub tags: Vec<String>,
    pub icon_url: String,
    pub heal_shield_power: f64,
    pub ad: f64,
    pub ap: f64,
    pub attack_speed: f64,
    pub crit: f64,
    pub armor: f64,
    pub mr: f64,
    pub hp: f64,
    #[serde(default)]
    pub has_mana: bool,
    #[serde(default)]
    pub has_grievous_wounds: bool,
    #[serde(default)]
    pub has_pct_armor_pen: bool,
    #[serde(default)]
    pub has_pct_magic_pen: bool,
    #[serde(default)]
    pub has_life_steal_or_vamp: bool,
    #[serde(default)]
    pub has_shield_effect: bool,
    #[serde(default)]
    pub has_tenacity_or_qss: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DDragonCatalog {
    pub version: String,
    pub champions: HashMap<i64, ChampionMeta>,
    pub items: HashMap<u32, ItemMeta>,
    #[serde(skip)]
    name_index: HashMap<String, i64>,
}

/// Slim IPC DTO for frontend rendering (omits 10 backend-only item scoring stats, cutting IPC JSON ~60%).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrontendItemMeta {
    pub id: u32,
    pub name: String,
    pub gold_total: u32,
    pub tags: Vec<String>,
    pub icon_url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrontendDDragonCatalog {
    pub version: String,
    pub champions: HashMap<i64, ChampionMeta>,
    pub items: HashMap<u32, FrontendItemMeta>,
}

/// Normalize Arena/KIWI/Ornn item variant IDs (e.g. `223089 -> 3089`).
pub fn base_item_id(id: u32) -> u32 {
    if id >= 10000 {
        id % 10000
    } else {
        id
    }
}

impl DDragonCatalog {
    pub fn from_parts(
        version: String,
        champions: HashMap<i64, ChampionMeta>,
        items: HashMap<u32, ItemMeta>,
    ) -> Self {
        let mut cat = Self {
            version,
            champions,
            items,
            name_index: HashMap::new(),
        };
        cat.rebuild_name_index();
        cat
    }

    /// Lookup an item by exact ID, falling back to `id % 10000` for Arena/KIWI/Ornn variants.
    pub fn get_item(&self, id: u32) -> Option<&ItemMeta> {
        if id == 0 {
            return None;
        }
        self.items
            .get(&id)
            .or_else(|| self.items.get(&(id % 10000)))
    }

    /// Rebuild O(1) lookup index for `find_champion_id` (localized name, title, exact key, ASCII key).
    pub fn rebuild_name_index(&mut self) {
        self.name_index.clear();
        self.name_index.reserve(self.champions.len() * 3);
        for c in self.champions.values() {
            if !c.name.is_empty() {
                self.name_index.entry(c.name.clone()).or_insert(c.id);
            }
            if !c.title.is_empty() {
                self.name_index.entry(c.title.clone()).or_insert(c.id);
            }
            let key_lower = c.key.to_ascii_lowercase();
            if !key_lower.is_empty() {
                self.name_index.entry(key_lower).or_insert(c.id);
            }
        }
    }

    /// Resolve champion numeric ID from localized name, title, or ASCII key (O(1) via prebuilt index).
    pub fn find_champion_id(&self, raw_name: &str) -> Option<i64> {
        let q = raw_name.trim();
        if q.is_empty() {
            return None;
        }
        if !self.name_index.is_empty() {
            if let Some(&id) = self.name_index.get(q) {
                return Some(id);
            }
            let q_ascii: String = q
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .map(|c| c.to_ascii_lowercase())
                .collect();
            if !q_ascii.is_empty() {
                if let Some(&id) = self.name_index.get(&q_ascii) {
                    return Some(id);
                }
            }
            return None;
        }
        // Fallback for hand-constructed test catalogs where `rebuild_name_index` was not called
        let q_ascii: String = q
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_lowercase())
            .collect();
        self.champions
            .values()
            .find(|c| {
                c.name == q
                    || c.title == q
                    || c.key.eq_ignore_ascii_case(q)
                    || (!q_ascii.is_empty() && c.key.to_ascii_lowercase() == q_ascii)
            })
            .map(|c| c.id)
    }

    pub fn to_frontend_dto(&self) -> FrontendDDragonCatalog {
        FrontendDDragonCatalog {
            version: self.version.clone(),
            champions: self.champions.clone(),
            items: self
                .items
                .iter()
                .map(|(&id, it)| {
                    (
                        id,
                        FrontendItemMeta {
                            id: it.id,
                            name: it.name.clone(),
                            gold_total: it.gold_total,
                            tags: it.tags.clone(),
                            icon_url: it.icon_url.clone(),
                        },
                    )
                })
                .collect(),
        }
    }
}

impl Default for DDragonCatalog {
    fn default() -> Self {
        Self {
            version: FALLBACK_VERSION.to_string(),
            champions: HashMap::new(),
            items: HashMap::new(),
            name_index: HashMap::new(),
        }
    }
}

fn cache_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("LeagueKit").join("cache").join("ddragon"))
}

#[derive(Deserialize)]
struct RawChampionFile {
    data: HashMap<String, RawChampion>,
}

#[derive(Deserialize, Default)]
struct RawChampionInfo {
    #[serde(default)]
    attack: u8,
    #[serde(default)]
    magic: u8,
}

#[derive(Deserialize)]
struct RawChampion {
    id: String,
    key: String,
    name: String,
    title: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    info: RawChampionInfo,
}

#[derive(Deserialize)]
struct RawItemFile {
    data: HashMap<String, RawItem>,
}

#[derive(Deserialize)]
struct RawItem {
    name: String,
    #[serde(default)]
    from: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    gold: RawItemGold,
    #[serde(default)]
    stats: HashMap<String, f64>,
    #[serde(default)]
    description: String,
}

#[derive(Deserialize, Default)]
struct RawItemGold {
    #[serde(default)]
    total: u32,
}

fn parse_catalog(version: &str, champ_json: &str, item_json: &str) -> Result<DDragonCatalog, String> {
    let raw_champs: RawChampionFile =
        serde_json::from_str(champ_json).map_err(|e| format!("champion.json parse: {e}"))?;
    let raw_items: RawItemFile =
        serde_json::from_str(item_json).map_err(|e| format!("item.json parse: {e}"))?;

    let mut champions = HashMap::with_capacity(raw_champs.data.len());
    for c in raw_champs.data.into_values() {
        if let Ok(id) = c.key.parse::<i64>() {
            let icon_url = format!(
                "https://ddragon.leagueoflegends.com/cdn/{version}/img/champion/{}.png",
                c.id
            );
            champions.insert(
                id,
                ChampionMeta {
                    id,
                    key: c.id,
                    name: c.name,
                    title: c.title,
                    tags: c.tags,
                    icon_url,
                    attack_rating: c.info.attack,
                    magic_rating: c.info.magic,
                },
            );
        }
    }

    let mut items = HashMap::with_capacity(raw_items.data.len());
    for (id_str, item) in raw_items.data {
        if let Ok(id) = id_str.parse::<u32>() {
            let icon_url = format!(
                "https://ddragon.leagueoflegends.com/cdn/{version}/img/item/{id}.png"
            );
            let hs = if item.description.contains("治疗和护盾强度")
                || item.description.contains("Heal and Shield Power")
            {
                0.10
            } else {
                0.0
            };
            let has_mana = item.stats.get("FlatMPPoolMod").copied().unwrap_or(0.0) > 0.0;
            let has_grievous_wounds = item.description.contains("重伤")
                || item.description.contains("Grievous Wounds");
            let base_id = id % 10000;
            let has_pct_armor_pen = item.description.contains("%</attention>护甲穿透")
                || item.description.contains("%</attention> Armor Penetration")
                || base_id == 3302 // 界弓 (Terminus passive % dual pen)
                || base_id == 3071; // 黑色切割者 (Black Cleaver % armor shred)
            let has_pct_magic_pen = item.description.contains("%</attention>法术穿透")
                || item.description.contains("%</attention> Magic Penetration")
                || base_id == 3302 // 界弓 (Terminus passive % dual pen)
                || base_id == 8010; // 放血者的诅咒 (Bloodletter's Curse % MR shred)
            let has_life_steal_or_vamp = item.tags.iter().any(|t| t == "LifeSteal" || t == "SpellVamp")
                || item.description.contains("全能吸血")
                || item.description.contains("生命偷取")
                || item.description.contains("Omnivamp")
                || item.description.contains("Life Steal");
            let has_shield_effect = !matches!(base_id, 6695 | 3065 | 3102 | 3814)
                && (item.description.contains("护盾") || item.description.contains("Shield"))
                && item.gold.total >= 2000
                && !item.description.contains("护盾强度")
                && !item.description.contains("Shield Power");
            let has_tenacity_or_qss = item.description.contains("韧性")
                || item.description.contains("Tenacity")
                || item.description.contains("移除所有")
                || item.description.contains("Quicksilver");
            let from: Vec<u32> = item
                .from
                .iter()
                .filter_map(|s| s.parse::<u32>().ok())
                .collect();
            items.insert(
                id,
                ItemMeta {
                    id,
                    name: item.name,
                    gold_total: item.gold.total,
                    from,
                    tags: item.tags,
                    icon_url,
                    heal_shield_power: hs,
                    ad: item.stats.get("FlatPhysicalDamageMod").copied().unwrap_or(0.0),
                    ap: item.stats.get("FlatMagicDamageMod").copied().unwrap_or(0.0),
                    attack_speed: item.stats.get("PercentAttackSpeedMod").copied().unwrap_or(0.0),
                    crit: item.stats.get("FlatCritChanceMod").copied().unwrap_or(0.0),
                    armor: item.stats.get("FlatArmorMod").copied().unwrap_or(0.0),
                    mr: item.stats.get("FlatSpellBlockMod").copied().unwrap_or(0.0),
                    hp: item.stats.get("FlatHPPoolMod").copied().unwrap_or(0.0),
                    has_mana,
                    has_grievous_wounds,
                    has_pct_armor_pen,
                    has_pct_magic_pen,
                    has_life_steal_or_vamp,
                    has_shield_effect,
                    has_tenacity_or_qss,
                },
            );
        }
    }

    let mut catalog = DDragonCatalog {
        version: version.to_string(),
        champions,
        items,
        name_index: HashMap::new(),
    };
    catalog.rebuild_name_index();
    Ok(catalog)
}

fn parse_semver_key(ver: &str) -> (u32, u32, u32) {
    let mut parts = ver.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

/// Synchronously load the newest version-bound Data Dragon catalog from disk cache.
pub fn load_latest_cached_catalog() -> Option<DDragonCatalog> {
    let root = cache_dir()?;
    let entries = std::fs::read_dir(&root).ok()?;
    let mut candidates: Vec<((u32, u32, u32), String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let p = entry.path();
            if !p.is_dir() {
                return None;
            }
            let ver = entry.file_name().to_string_lossy().into_owned();
            Some((parse_semver_key(&ver), ver, p))
        })
        .collect();
    candidates.sort_by_key(|b| std::cmp::Reverse(b.0));

    for (_, ver, p) in candidates {
        if let (Ok(cj), Ok(ij)) = (
            std::fs::read_to_string(p.join("champion.json")),
            std::fs::read_to_string(p.join("item.json")),
        ) {
            if let Ok(cat) = parse_catalog(&ver, &cj, &ij) {
                return Some(cat);
            }
        }
    }
    None
}

/// Non-blocking EcoQoS disk cache loader for instant startup (<10ms on warm cache).
pub async fn load_cached_catalog_async() -> Option<DDragonCatalog> {
    tokio::task::spawn_blocking(|| {
        let _prio = crate::ocr::BgThreadPriorityGuard::enter();
        load_latest_cached_catalog()
    })
    .await
    .ok()
    .flatten()
}

/// Check `versions.json` and download/parse a newer Data Dragon catalog ONLY if `remote_version`
/// differs from `current_version`. All disk I/O and multi-MB JSON parsing run under EcoQoS.
pub async fn refresh_catalog_if_newer(
    client: &Client,
    current_version: Option<&str>,
) -> Option<DDragonCatalog> {
    let remote_version = match client
        .get("https://ddragon.leagueoflegends.com/api/versions.json")
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => resp
            .json::<Vec<String>>()
            .await
            .ok()
            .and_then(|v| v.into_iter().next()),
        _ => None,
    };

    let version = remote_version?;
    if current_version.is_some_and(|cur| !cur.is_empty() && cur == version) {
        return None;
    }

    let version_dir = cache_dir().map(|d| d.join(&version));
    let champ_path = version_dir.as_ref().map(|d| d.join("champion.json"));
    let item_path = version_dir.as_ref().map(|d| d.join("item.json"));

    if let (Some(cp), Some(ip)) = (&champ_path, &item_path) {
        let cp_c = cp.clone();
        let ip_c = ip.clone();
        let ver_c = version.clone();
        if let Ok(Some(cat)) = tokio::task::spawn_blocking(move || {
            let _prio = crate::ocr::BgThreadPriorityGuard::enter();
            let cj = std::fs::read_to_string(&cp_c).ok()?;
            let ij = std::fs::read_to_string(&ip_c).ok()?;
            parse_catalog(&ver_c, &cj, &ij).ok()
        })
        .await
        {
            return Some(cat);
        }
    }

    let champ_url = format!(
        "https://ddragon.leagueoflegends.com/cdn/{version}/data/zh_CN/champion.json"
    );
    let item_url = format!(
        "https://ddragon.leagueoflegends.com/cdn/{version}/data/zh_CN/item.json"
    );

    let (champ_res, item_res) =
        tokio::join!(client.get(&champ_url).send(), client.get(&item_url).send());
    if let (Ok(cr), Ok(ir)) = (champ_res, item_res) {
        if cr.status().is_success() && ir.status().is_success() {
            if let (Ok(cj), Ok(ij)) = (cr.text().await, ir.text().await) {
                let ver_c = version.clone();
                let parsed = tokio::task::spawn_blocking(move || {
                    let _prio = crate::ocr::BgThreadPriorityGuard::enter();
                    let cat = parse_catalog(&ver_c, &cj, &ij).ok()?;
                    if let (Some(dir), Some(cp), Some(ip)) =
                        (&version_dir, &champ_path, &item_path)
                    {
                        let _ = std::fs::create_dir_all(dir);
                        let _ = crate::sources::atomic_write_str(cp, &cj);
                        let _ = crate::sources::atomic_write_str(ip, &ij);
                    }
                    Some(cat)
                })
                .await
                .ok()
                .flatten();
                if let Some(cat) = parsed {
                    return Some(cat);
                }
            }
        }
    }
    None
}

/// Load Data Dragon catalog, preferring version-bound disk cache and refreshing automatically on patch bump.
pub async fn load_or_fetch_catalog(client: &Client) -> DDragonCatalog {
    if let Some(cat) = refresh_catalog_if_newer(client, None).await {
        return cat;
    }
    if let Some(cat) = load_cached_catalog_async().await {
        return cat;
    }
    DDragonCatalog::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_catalog_starts_empty_with_fallback_version() {
        let cat = DDragonCatalog::default();
        assert!(!cat.version.is_empty());
        assert!(cat.champions.is_empty());
        assert!(cat.items.is_empty());
    }

    #[test]
    fn parse_catalog_extracts_attack_and_magic_ratings() {
        let champ_json = r#"{
            "data": {
                "Akali": {
                    "id": "Akali",
                    "key": "84",
                    "name": "离群之刺",
                    "title": "阿卡丽",
                    "tags": ["Assassin"],
                    "info": { "attack": 5, "magic": 8 }
                }
            }
        }"#;
        let item_json = r#"{"data":{}}"#;
        let cat = parse_catalog("16.24.1", champ_json, item_json).expect("catalog");
        let akali = cat.champions.get(&84).expect("akali");
        assert_eq!(akali.attack_rating, 5);
        assert_eq!(akali.magic_rating, 8);
    }
}
