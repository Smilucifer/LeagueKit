//! Data Dragon metadata loader with version-bound disk cache & soft 5-role convex inference.

use crate::scoring::RoleBlend;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

const FALLBACK_VERSION: &str = "16.23.1";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChampionMeta {
    pub id: i64,
    pub key: String,
    pub name: String,
    pub title: String,
    pub tags: Vec<String>,
    pub icon_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemMeta {
    pub id: u32,
    pub name: String,
    pub gold_total: u32,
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DDragonCatalog {
    pub version: String,
    pub champions: HashMap<i64, ChampionMeta>,
    pub items: HashMap<u32, ItemMeta>,
}

impl Default for DDragonCatalog {
    fn default() -> Self {
        Self {
            version: FALLBACK_VERSION.to_string(),
            champions: HashMap::new(),
            items: HashMap::new(),
        }
    }
}

impl DDragonCatalog {
    /// Compute soft 5-role convex tendency vector (sum = 1.0) by blending
    /// champion.json tag priors (55%) with completed item.json stat telemetry (45%).
    /// Eliminates max() Winner's Curse inflation on hybrid champions.
    pub fn infer_role_blend(&self, champion_id: i64, item_ids: &[u32]) -> RoleBlend {
        let prior = self
            .champions
            .get(&champion_id)
            .map(|c| tags_to_prior(&c.tags))
            .unwrap_or(RoleBlend {
                carry: 0.35,
                tank_frontline: 0.15,
                engage_support: 0.10,
                enchanter_support: 0.10,
                bruiser: 0.30,
            });

        let mut carry = 0.0;
        let mut tank = 0.0;
        let mut engage = 0.0;
        let mut enchanter = 0.0;
        let mut bruiser = 0.0;
        let mut completed_count: f64 = 0.0;

        for &item_id in item_ids {
            if item_id == 0 {
                continue;
            }
            let Some(item) = self.items.get(&item_id) else {
                continue;
            };
            // Ignore boots, potions, and cheap components (< 1800g) for role telemetry
            if item.gold_total < 1800 || item.tags.iter().any(|t| t == "Boots") {
                continue;
            }
            completed_count += 1.0;

            let is_offense_ad = item.ad >= 30.0 || item.crit > 0.0 || item.attack_speed >= 0.20;
            let is_offense_ap = item.ap >= 50.0;
            let is_defensive = item.armor >= 30.0 || item.mr >= 30.0 || item.hp >= 350.0;
            let is_enchanter_item = item.heal_shield_power > 0.0
                || item.tags.iter().any(|t| t == "ManaRegen" && item.ap > 0.0);

            if is_enchanter_item {
                enchanter += 1.25;
                if is_offense_ap {
                    carry += 0.25;
                }
            } else if is_defensive && (item.ad >= 25.0 || item.ap >= 45.0) {
                bruiser += 1.0;
                tank += 0.25;
                if is_offense_ap {
                    carry += 0.20;
                }
            } else if is_defensive {
                tank += 0.85;
                engage += 0.40;
            } else if is_offense_ad || is_offense_ap {
                carry += 1.15;
            } else {
                engage += 0.5;
                bruiser += 0.5;
            }
        }

        if completed_count < 1.0 {
            return prior.normalized();
        }

        let item_blend = RoleBlend {
            carry,
            tank_frontline: tank,
            engage_support: engage,
            enchanter_support: enchanter,
            bruiser,
        }
        .normalized();

        // More completed items smoothly increase item telemetry weight up to 48%
        let item_weight = (0.20 + 0.07 * completed_count).min(0.48);
        let prior_weight = 1.0 - item_weight;

        RoleBlend {
            carry: prior_weight * prior.carry + item_weight * item_blend.carry,
            tank_frontline: prior_weight * prior.tank_frontline
                + item_weight * item_blend.tank_frontline,
            engage_support: prior_weight * prior.engage_support
                + item_weight * item_blend.engage_support,
            enchanter_support: prior_weight * prior.enchanter_support
                + item_weight * item_blend.enchanter_support,
            bruiser: prior_weight * prior.bruiser + item_weight * item_blend.bruiser,
        }
        .normalized()
    }
}

fn tags_to_prior(tags: &[String]) -> RoleBlend {
    if tags.is_empty() {
        return RoleBlend {
            carry: 0.35,
            tank_frontline: 0.15,
            engage_support: 0.10,
            enchanter_support: 0.10,
            bruiser: 0.30,
        };
    }

    let mut acc = RoleBlend {
        carry: 0.0,
        tank_frontline: 0.0,
        engage_support: 0.0,
        enchanter_support: 0.0,
        bruiser: 0.0,
    };

    // Primary tag gets 0.68 weight, secondary tag gets 0.32 weight
    let weights: &[f64] = if tags.len() == 1 { &[1.0] } else { &[0.68, 0.32] };
    for (tag, &w) in tags.iter().zip(weights.iter()) {
        let v = match tag.as_str() {
            "Marksman" => RoleBlend { carry: 0.92, tank_frontline: 0.0, engage_support: 0.0, enchanter_support: 0.0, bruiser: 0.08 },
            "Mage" => RoleBlend { carry: 0.78, tank_frontline: 0.0, engage_support: 0.06, enchanter_support: 0.14, bruiser: 0.02 },
            "Assassin" => RoleBlend { carry: 0.80, tank_frontline: 0.0, engage_support: 0.0, enchanter_support: 0.0, bruiser: 0.20 },
            "Fighter" => RoleBlend { carry: 0.16, tank_frontline: 0.18, engage_support: 0.04, enchanter_support: 0.0, bruiser: 0.62 },
            "Tank" => RoleBlend { carry: 0.02, tank_frontline: 0.64, engage_support: 0.24, enchanter_support: 0.0, bruiser: 0.10 },
            "Support" => {
                // Distinguish tank-support (Tank+Support) from enchanter/mage support
                if tags.iter().any(|t| t == "Tank") {
                    RoleBlend { carry: 0.02, tank_frontline: 0.32, engage_support: 0.58, enchanter_support: 0.08, bruiser: 0.0 }
                } else {
                    RoleBlend { carry: 0.08, tank_frontline: 0.02, engage_support: 0.16, enchanter_support: 0.74, bruiser: 0.0 }
                }
            }
            _ => RoleBlend { carry: 0.25, tank_frontline: 0.20, engage_support: 0.15, enchanter_support: 0.15, bruiser: 0.25 },
        };
        acc.carry += w * v.carry;
        acc.tank_frontline += w * v.tank_frontline;
        acc.engage_support += w * v.engage_support;
        acc.enchanter_support += w * v.enchanter_support;
        acc.bruiser += w * v.bruiser;
    }
    acc.normalized()
}

fn cache_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("LeagueKit").join("cache").join("ddragon"))
}

#[derive(Deserialize)]
struct RawChampionFile {
    data: HashMap<String, RawChampion>,
}

#[derive(Deserialize)]
struct RawChampion {
    id: String,
    key: String,
    name: String,
    title: String,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct RawItemFile {
    data: HashMap<String, RawItem>,
}

#[derive(Deserialize)]
struct RawItem {
    name: String,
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
            items.insert(
                id,
                ItemMeta {
                    id,
                    name: item.name,
                    gold_total: item.gold.total,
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
                },
            );
        }
    }

    Ok(DDragonCatalog {
        version: version.to_string(),
        champions,
        items,
    })
}

/// Load Data Dragon catalog, preferring version-bound disk cache and refreshing automatically on patch bump.
pub async fn load_or_fetch_catalog() -> DDragonCatalog {
    let client = Client::builder()
        .timeout(Duration::from_secs(12))
        .build()
        .ok();

    let version = if let Some(ref c) = client {
        match c
            .get("https://ddragon.leagueoflegends.com/api/versions.json")
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => resp
                .json::<Vec<String>>()
                .await
                .ok()
                .and_then(|v| v.into_iter().next())
                .unwrap_or_else(|| FALLBACK_VERSION.to_string()),
            _ => FALLBACK_VERSION.to_string(),
        }
    } else {
        FALLBACK_VERSION.to_string()
    };

    let version_dir = cache_dir().map(|d| d.join(&version));
    let champ_path = version_dir.as_ref().map(|d| d.join("champion.json"));
    let item_path = version_dir.as_ref().map(|d| d.join("item.json"));

    if let (Some(cp), Some(ip)) = (&champ_path, &item_path) {
        if let (Ok(cj), Ok(ij)) = (std::fs::read_to_string(cp), std::fs::read_to_string(ip)) {
            if let Ok(cat) = parse_catalog(&version, &cj, &ij) {
                return cat;
            }
        }
    }

    if let Some(ref c) = client {
        let champ_url = format!(
            "https://ddragon.leagueoflegends.com/cdn/{version}/data/zh_CN/champion.json"
        );
        let item_url = format!(
            "https://ddragon.leagueoflegends.com/cdn/{version}/data/zh_CN/item.json"
        );

        let (champ_res, item_res) = tokio::join!(c.get(&champ_url).send(), c.get(&item_url).send());
        if let (Ok(cr), Ok(ir)) = (champ_res, item_res) {
            if cr.status().is_success() && ir.status().is_success() {
                if let (Ok(cj), Ok(ij)) = (cr.text().await, ir.text().await) {
                    if let Ok(cat) = parse_catalog(&version, &cj, &ij) {
                        if let (Some(dir), Some(cp), Some(ip)) = (&version_dir, &champ_path, &item_path) {
                            let _ = std::fs::create_dir_all(dir);
                            let _ = std::fs::write(cp, &cj);
                            let _ = std::fs::write(ip, &ij);
                        }
                        return cat;
                    }
                }
            }
        }
    }

    // Fallback: try any previously cached version on disk
    if let Some(root) = cache_dir() {
        if let Ok(entries) = std::fs::read_dir(&root) {
            for entry in entries.flatten() {
                let p = entry.path();
                let ver = entry.file_name().to_string_lossy().into_owned();
                if let (Ok(cj), Ok(ij)) = (
                    std::fs::read_to_string(p.join("champion.json")),
                    std::fs::read_to_string(p.join("item.json")),
                ) {
                    if let Ok(cat) = parse_catalog(&ver, &cj, &ij) {
                        return cat;
                    }
                }
            }
        }
    }

    DDragonCatalog {
        version,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infers_soft_convex_role_blend_for_enchanter_and_tank() {
        let mut cat = DDragonCatalog::default();
        cat.champions.insert(
            25,
            ChampionMeta {
                id: 25,
                key: "Morgana".to_string(),
                name: "莫甘娜".to_string(),
                title: "堕落天使".to_string(),
                tags: vec!["Support".to_string(), "Mage".to_string()],
                icon_url: String::new(),
            },
        );
        cat.items.insert(
            3504,
            ItemMeta {
                id: 3504,
                name: "炽热香炉".to_string(),
                gold_total: 2300,
                tags: vec!["SpellDamage".to_string(), "ManaRegen".to_string()],
                icon_url: String::new(),
                heal_shield_power: 0.10,
                ad: 0.0,
                ap: 50.0,
                attack_speed: 0.0,
                crit: 0.0,
                armor: 0.0,
                mr: 0.0,
                hp: 0.0,
                has_mana: false,
                has_grievous_wounds: false,
            },
        );
        let blend = cat.infer_role_blend(25, &[3504]);
        let sum = blend.carry + blend.tank_frontline + blend.engage_support + blend.enchanter_support + blend.bruiser;
        assert!((sum - 1.0).abs() < 1e-6);
        assert!(blend.enchanter_support > 0.55, "enchanter support should dominate, got {:?}", blend);
    }
}
