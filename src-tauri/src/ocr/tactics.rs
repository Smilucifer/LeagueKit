//! Real-time KIWI Team Composition, Dynamic Build Archetype, Augment Context Verdict,
//! and Tactical Build Advisory Engine (penetration, grievous wounds, & special augment build flows).
//!
//! Strictly deterministic, 100% driven by live Riot Live Client Data + DDragon 16.x item stats
//! + 101/gtimg 242-augment catalog. Zero fabrication.

use crate::lcu::live::LiveClientPlayerState;
use crate::overlay::SpecialBuildRule;
use crate::sources::aramkit::{
    AramkitHeroAugmentProfile, AugmentBigDataStages, MIN_HERO_STAGE_SAMPLES,
};
use crate::sources::ddragon::DDragonCatalog;
use crate::sources::hex101::{
    AugmentCatalogItem, HexDataSnapshot, HexHeroAugmentPick,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Estimate the active KIWI augment selection round (1..=6) from tracked completions,
/// Live Client level (exact KIWI unlock milestones Lv 3/7/11/15, time fallback only when level=0),
/// and optional manual user override.
pub fn infer_current_round(
    rounds_completed: u8,
    active_level: i32,
    game_time: f64,
    manual_override: Option<u8>,
) -> u8 {
    if let Some(m) = manual_override {
        return m.clamp(1, 6);
    }
    let from_tracked = rounds_completed.saturating_add(1).clamp(1, 6);
    let from_live = if active_level > 0 {
        if active_level >= 15 {
            4
        } else if active_level >= 11 {
            3
        } else if active_level >= 7 {
            2
        } else {
            1
        }
    } else if game_time >= 720.0 {
        4
    } else if game_time >= 480.0 {
        3
    } else if game_time >= 240.0 {
        2
    } else {
        1
    };
    from_tracked.max(from_live)
}

/// 6 practical KIWI/ARAM tactical archetypes (dynamically re-classified by live purchased items).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KiwiArchetype {
    Tank,      // 坦 (前排坦克)
    Bruiser,   // 战 (战士半肉)
    Assassin,  // 刺 (刺客 / AP突进爆发，如 AP 石头人)
    PokeMage,  // 丢子 (长手消耗法师 / 穿甲 Poke 射手)
    Marksman,  // 射 (持续平A射手)
    Enchanter, // 软辅 (护盾治疗功能辅)
}

impl KiwiArchetype {
    pub fn short_zh(self) -> &'static str {
        match self {
            Self::Tank => "坦",
            Self::Bruiser => "战",
            Self::Assassin => "刺",
            Self::PokeMage => "丢子",
            Self::Marksman => "射",
            Self::Enchanter => "软辅",
        }
    }

    pub fn full_zh(self) -> &'static str {
        match self {
            Self::Tank => "坦克前排",
            Self::Bruiser => "战士半肉",
            Self::Assassin => "爆发刺客",
            Self::PokeMage => "消耗丢子",
            Self::Marksman => "持续射手",
            Self::Enchanter => "软辅功能",
        }
    }

    pub fn is_squishy(self) -> bool {
        matches!(
            self,
            Self::Assassin | Self::PokeMage | Self::Marksman | Self::Enchanter
        )
    }

    pub fn is_carry(self) -> bool {
        matches!(self, Self::Assassin | Self::PokeMage | Self::Marksman | Self::Bruiser)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DamageProfile {
    Ap,
    Ad,
    Hybrid,
    Tank,
}

impl DamageProfile {
    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Ap => "法强",
            Self::Ad => "物理",
            Self::Hybrid => "混伤",
            Self::Tank => "坦克",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LivePlayerArchetype {
    pub champion_id: i64,
    pub champion_name: String,
    pub archetype: KiwiArchetype,
    pub damage_profile: DamageProfile,
    pub build_note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveTeamTactics {
    pub ally_summary: String,
    pub enemy_summary: String,
    pub enemy_damage_hint: String,
    pub self_archetype: KiwiArchetype,
    pub self_damage_profile: DamageProfile,
    pub self_archetype_label: String,
    pub enemy_tanks: usize,
    pub enemy_bruisers: usize,
    pub enemy_squishies: usize,
    pub enemy_poke: usize,
    pub enemy_enchanters: usize,
    pub enemy_ap_count: usize,
    pub enemy_ad_count: usize,
    pub enemy_stacked_armor: usize,
    pub enemy_stacked_mr: usize,
    pub ally_frontline_count: usize,
    #[serde(default)]
    pub enemy_sustain_count: usize,
    #[serde(default)]
    pub enemy_hp_stackers: usize,
    #[serde(default)]
    pub enemy_shield_count: usize,
    #[serde(default)]
    pub enemy_crit_count: usize,
    #[serde(default)]
    pub enemy_cc_count: usize,
    #[serde(default)]
    pub enemy_armor_names: Vec<String>,
    #[serde(default)]
    pub enemy_mr_names: Vec<String>,
    #[serde(default)]
    pub enemy_sustain_names: Vec<String>,
    #[serde(default)]
    pub enemy_shield_names: Vec<String>,
    #[serde(default)]
    pub enemy_crit_names: Vec<String>,
    #[serde(default)]
    pub threat_tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildAdvisory {
    pub id: String,
    /// "special" | "augment_synergy" | "penetration" | "hp_shred" | "grievous" | "anti_shield" | "defense"
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub item_ids: Vec<u32>,
    pub priority_before_core: bool,
    pub satisfied: bool,
    /// "high" | "medium" | "info"
    #[serde(default)]
    pub urgency: String,
    /// "augment" | "death_audit" | "enemy_items"
    #[serde(default)]
    pub trigger_source: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AugmentTacticalEval {
    /// "strong" | "good" | "conflict" | "neutral"
    pub verdict: &'static str,
    pub verdict_label: &'static str,
    pub context_bonus: f64,
    pub reason: String,
    pub special_build_hint: Option<String>,
}

/// Artillery / Poke Mages that function primarily as "丢子" in ARAM/KIWI.
const POKE_MAGE_IDS: &[i64] = &[
    101, // 泽拉斯
    99,  // 拉克丝
    115, // 吉格斯
    161, // 维克兹
    126, // 杰斯
    76,  // 奈德丽
    142, // 佐伊
    910, // 彗
    63,  // 布兰德
    25,  // 莫甘娜
    112, // 维克托
    134, // 辛德拉
    61,  // 奥莉安娜
    143, // 婕拉
    518, // 妮蔻
    74,  // 黑默丁格
    34,  // 艾尼维亚
    45,  // 维迦
    90,  // 玛尔扎哈
    711, // 薇古丝
    800, // 梅尔
    893, // 阿萝拉
    901, // 斯莫德
    147, // 萨勒芬妮 (海斗高分 57%+ 主流为 AP 消耗，软辅仅 0.48%)
];

/// Classic AP-nuke-capable Tanks/Engage champs (e.g., Malphite, Nunu, Blitz, Amumu, Shyvana, Gragas, Cho, Maokai, Zac).
const AP_NUKE_TANK_IDS: &[i64] = &[54, 20, 53, 32, 102, 79, 31, 57, 154, 89, 111, 113];

/// Enchanters / Healing-Shielding Supports.
const ENCHANTER_IDS: &[i64] = &[16, 117, 40, 267, 37, 902, 350, 43, 888, 427, 26];

/// Champions with high inherent self-healing (triggers Grievous Wounds awareness).
const HIGH_SUSTAIN_IDS: &[i64] = &[266, 36, 122, 19, 8, 50, 48, 2, 114, 39, 120, 777, 157, 234, 82, 517, 420, 141, 200, 950];

/// Champions with high inherent team/self shielding (triggers Anti-Shield awareness).
const HIGH_SHIELD_IDS: &[i64] = &[43, 117, 40, 99, 147, 427, 223, 875, 82, 61, 92, 98, 14, 111, 72, 77, 902, 37];

/// Champions with high-impact hard CC / pick kits (triggers Tenacity / Banshee / QSS awareness).
const HARD_CC_IDS: &[i64] = &[
    89, 111, 25, 53, 412, 32, 57, 90, 127, 113, 3, 12, 526, 201, 45, 99, 22, 518, 147, 9, 72,
    888, 497, 44, 4, 1, 80, 254, 19, 54, 31, 154, 516, 79,
];

/// Classify a live player's real-time KIWI archetype from Champion Prior + Live Purchased Items.
pub fn classify_live_player(
    champion_id: i64,
    champion_name: &str,
    item_ids: &[u32],
    ddragon: &DDragonCatalog,
) -> (LivePlayerArchetype, bool, bool) {
    let cid = if champion_id > 0 {
        champion_id
    } else {
        ddragon.find_champion_id(champion_name).unwrap_or(0)
    };
    let champ_meta = ddragon.champions.get(&cid);
    let tags: &[String] = champ_meta.map(|c| c.tags.as_slice()).unwrap_or(&[]);
    let primary_tag = tags.first().map(|s| s.as_str()).unwrap_or("");
    let has_tag = |t: &str| tags.iter().any(|x| x == t);

    // Aggregate real item telemetry from DDragon (with %10000 variant fallback)
    let mut ap_total = 0.0_f64;
    let mut ad_total = 0.0_f64;
    let mut crit_total = 0.0_f64;
    let mut as_total = 0.0_f64;
    let mut hp_total = 0.0_f64;
    let mut armor_total = 0.0_f64;
    let mut mr_total = 0.0_f64;
    let mut hsp_count = 0usize;
    let mut has_heartsteel = false;
    let mut has_lost_chapter_or_ap_starter = false;
    let mut has_guardian_horn = false;
    let mut completed_count = 0usize;

    for &iid in item_ids {
        let base = iid % 10000;
        if base == 3084 {
            has_heartsteel = true;
        }
        if base == 3802 || base == 3112 || base == 1026 {
            has_lost_chapter_or_ap_starter = true;
        }
        if base == 2051 {
            has_guardian_horn = true;
        }
        if let Some(it) = ddragon.get_item(iid) {
            ap_total += it.ap;
            ad_total += it.ad;
            crit_total += it.crit;
            as_total += it.attack_speed;
            hp_total += it.hp;
            armor_total += it.armor;
            mr_total += it.mr;
            if it.heal_shield_power > 0.0 {
                hsp_count += 1;
            }
            if it.gold_total >= 2200 {
                completed_count += 1;
            }
        }
    }

    let tank_stat_score = hp_total / 12.0 + armor_total * 1.5 + mr_total * 1.5;
    let stacked_armor = armor_total >= 65.0;
    let stacked_mr = mr_total >= 55.0;

    // 1. Default archetype from champion prior
    let mut arch = if ENCHANTER_IDS.contains(&cid) {
        KiwiArchetype::Enchanter
    } else if POKE_MAGE_IDS.contains(&cid) {
        KiwiArchetype::PokeMage
    } else if primary_tag == "Tank" || (has_tag("Tank") && has_tag("Support")) {
        KiwiArchetype::Tank
    } else if primary_tag == "Assassin" {
        KiwiArchetype::Assassin
    } else if primary_tag == "Marksman" {
        KiwiArchetype::Marksman
    } else if primary_tag == "Mage" {
        KiwiArchetype::PokeMage
    } else if primary_tag == "Fighter" {
        KiwiArchetype::Bruiser
    } else if primary_tag == "Support" {
        KiwiArchetype::Enchanter
    } else {
        KiwiArchetype::Bruiser
    };

    let mut build_note = arch.full_zh().to_string();
    let mut forced_ap_profile = false;

    // 2. Dynamic Live Item Overrides (cross-archetype build shifts!)
    // (a) Tank / Engage building AP burst (e.g. AP Malphite -> 刺/AP爆发, even from Lost Chapter starter!)
    //     Note: Tanks building HP+AP bruiser items (Rylai/Liandry/RoA/Riftmaker, hp >= 250) stay Bruiser ("法坦半肉"),
    //     not glass-cannon Assassin!
    if (arch == KiwiArchetype::Tank || AP_NUKE_TANK_IDS.contains(&cid))
        && ((ap_total >= 55.0 && ap_total >= tank_stat_score * 0.9)
            || (completed_count == 0 && has_lost_chapter_or_ap_starter && !has_guardian_horn))
    {
        if hp_total >= 250.0 {
            arch = KiwiArchetype::Bruiser;
            build_note = "法坦半肉".to_string();
        } else {
            arch = KiwiArchetype::Assassin;
            build_note = "AP爆发(刺)".to_string();
        }
        forced_ap_profile = true;
    }
    // (b) Assassin / Mage / Fighter building heavy Tank (e.g. Heartsteel Tank Katarina/Akali/Gragas)
    else if matches!(arch, KiwiArchetype::Assassin | KiwiArchetype::Bruiser | KiwiArchetype::PokeMage)
        && ((has_heartsteel && tank_stat_score >= 85.0)
            || (tank_stat_score >= 120.0 && tank_stat_score > ap_total.max(ad_total) * 1.25))
    {
        if armor_total + mr_total >= 60.0 || hp_total >= 1100.0 {
            arch = KiwiArchetype::Tank;
            build_note = "转肉坦".to_string();
        } else {
            arch = KiwiArchetype::Bruiser;
            build_note = "半肉流".to_string();
        }
    }
    // (c) Marksman building pure AP (e.g. AP Kai'Sa / AP Varus / AP Kog'Maw) -> 丢子
    else if arch == KiwiArchetype::Marksman && ap_total >= 90.0 && ap_total > ad_total * 1.1 {
        arch = KiwiArchetype::PokeMage;
        build_note = "AP消耗".to_string();
        forced_ap_profile = true;
    }
    // (d) Marksman building Lethality/Poke Caster (1+ item, >=50 AD, no crit/AS) -> 丢子 (Varus/Ashe/MF)
    else if arch == KiwiArchetype::Marksman
        && completed_count >= 1
        && ad_total >= 50.0
        && crit_total < 0.20
        && as_total < 0.25
    {
        arch = KiwiArchetype::PokeMage;
        build_note = "穿甲丢子".to_string();
    }
    // (e) Enchanter building pure AP damage without heal/shield items -> 丢子
    else if arch == KiwiArchetype::Enchanter && ap_total >= 110.0 && hsp_count == 0 {
        arch = KiwiArchetype::PokeMage;
        build_note = "输出法师".to_string();
        forced_ap_profile = true;
    }
    // (f) Pure Tank confirmed with tank items
    else if arch == KiwiArchetype::Tank && (tank_stat_score >= 40.0 || has_guardian_horn) {
        build_note = "坦克前排".to_string();
    }

    // 3. Determine damage profile
    let damage_profile = if forced_ap_profile && ad_total < 50.0 {
        DamageProfile::Ap
    } else if arch == KiwiArchetype::Tank && ap_total < 70.0 && ad_total < 60.0 {
        DamageProfile::Tank
    } else if ap_total >= 50.0 && ad_total >= 50.0 {
        DamageProfile::Hybrid
    } else if ap_total >= 35.0 && ap_total > ad_total {
        DamageProfile::Ap
    } else if ad_total >= 35.0 && ad_total >= ap_total {
        DamageProfile::Ad
    } else if has_tag("Mage")
        || arch == KiwiArchetype::Enchanter
        || (arch == KiwiArchetype::PokeMage
            && !matches!(cid, 126 | 901)
            && !has_tag("Marksman")
            && !has_tag("Fighter"))
    {
        DamageProfile::Ap
    } else if arch == KiwiArchetype::Tank {
        DamageProfile::Tank
    } else {
        DamageProfile::Ad
    };

    let display_name = champ_meta
        .map(|c| c.name.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| champion_name.to_string());

    (
        LivePlayerArchetype {
            champion_id: cid,
            champion_name: display_name,
            archetype: arch,
            damage_profile,
            build_note,
        },
        stacked_armor,
        stacked_mr,
    )
}

fn format_comp_summary(archetypes: &[KiwiArchetype]) -> String {
    let order = [
        KiwiArchetype::Tank,
        KiwiArchetype::Bruiser,
        KiwiArchetype::PokeMage,
        KiwiArchetype::Marksman,
        KiwiArchetype::Assassin,
        KiwiArchetype::Enchanter,
    ];
    let mut parts = Vec::new();
    for arch in order {
        let cnt = archetypes.iter().filter(|&&a| a == arch).count();
        if cnt > 0 {
            parts.push(format!("{cnt}{}", arch.short_zh()));
        }
    }
    if parts.is_empty() {
        "阵容解析中".to_string()
    } else {
        parts.join(" ")
    }
}

/// Analyze full 10-player live match composition & build profiles from Live Client Data.
pub fn analyze_live_team_tactics(
    players: &[LiveClientPlayerState],
    active_riot_id: &str,
    active_champ_id: i64,
    active_champ_name: &str,
    owned_item_ids: &[u32],
    ddragon: &DDragonCatalog,
) -> Option<LiveTeamTactics> {
    if players.is_empty() {
        return None;
    }

    let my_team = players
        .iter()
        .find(|p| {
            (!active_riot_id.is_empty() && p.riot_id.eq_ignore_ascii_case(active_riot_id))
                || (!active_champ_name.is_empty()
                    && p.champion_name.eq_ignore_ascii_case(active_champ_name))
        })
        .map(|p| p.team.as_str())
        .unwrap_or("ORDER");

    let mut ally_archs = Vec::new();
    let mut other_ally_frontline = 0usize;
    let mut enemy_archs = Vec::new();
    let mut enemy_ap = 0usize;
    let mut enemy_ad = 0usize;
    let mut enemy_stacked_armor = 0usize;
    let mut enemy_stacked_mr = 0usize;
    let mut enemy_sustain_count = 0usize;
    let mut enemy_hp_stackers = 0usize;
    let mut enemy_shield_count = 0usize;
    let mut enemy_crit_count = 0usize;
    let mut enemy_cc_count = 0usize;
    let mut enemy_armor_names: Vec<String> = Vec::new();
    let mut enemy_mr_names: Vec<String> = Vec::new();
    let mut enemy_sustain_names: Vec<String> = Vec::new();
    let mut enemy_shield_names: Vec<String> = Vec::new();
    let mut enemy_crit_names: Vec<String> = Vec::new();

    let (self_info, _, _) =
        classify_live_player(active_champ_id, active_champ_name, owned_item_ids, ddragon);

    for p in players {
        let is_self_row = (!active_riot_id.is_empty()
            && p.riot_id.eq_ignore_ascii_case(active_riot_id))
            || (active_riot_id.is_empty()
                && !active_champ_name.is_empty()
                && p.champion_name.eq_ignore_ascii_case(active_champ_name));
        let row_cid = if is_self_row && active_champ_id > 0 {
            active_champ_id
        } else {
            0
        };
        let (info, s_arm, s_mr) = classify_live_player(row_cid, &p.champion_name, &p.item_ids, ddragon);
        if p.team == my_team {
            ally_archs.push(info.archetype);
            if !is_self_row && matches!(info.archetype, KiwiArchetype::Tank | KiwiArchetype::Bruiser) {
                other_ally_frontline += 1;
            }
        } else {
            enemy_archs.push(info.archetype);
            match info.damage_profile {
                DamageProfile::Ap => enemy_ap += 1,
                DamageProfile::Ad => enemy_ad += 1,
                DamageProfile::Hybrid => {
                    enemy_ap += 1;
                    enemy_ad += 1;
                }
                DamageProfile::Tank => {}
            }
            let cname = info.champion_name.clone();
            if s_arm {
                enemy_stacked_armor += 1;
                if !cname.is_empty() {
                    enemy_armor_names.push(cname.clone());
                }
            }
            if s_mr {
                enemy_stacked_mr += 1;
                if !cname.is_empty() {
                    enemy_mr_names.push(cname.clone());
                }
            }

            // Live DDragon item telemetry audit on this enemy
            let mut item_hp = 0.0_f64;
            let mut item_crit = 0.0_f64;
            let mut has_heartsteel = false;
            let mut has_sustain_item = false;
            let mut has_shield_item = false;
            for &iid in &p.item_ids {
                let base = iid % 10000;
                if base == 3084 {
                    has_heartsteel = true;
                }
                if matches!(base, 3083 | 3065 | 6610) {
                    has_sustain_item = true;
                }
                if let Some(it) = ddragon.get_item(iid) {
                    item_hp += it.hp;
                    item_crit += it.crit;
                    if it.has_life_steal_or_vamp || it.heal_shield_power > 0.0 {
                        has_sustain_item = true;
                    }
                    if it.has_shield_effect {
                        has_shield_item = true;
                    }
                }
            }

            if item_hp >= 700.0 || has_heartsteel {
                enemy_hp_stackers += 1;
            }
            if item_crit >= 0.25 {
                enemy_crit_count += 1;
                if !cname.is_empty() {
                    enemy_crit_names.push(cname.clone());
                }
            }
            if HIGH_SUSTAIN_IDS.contains(&info.champion_id)
                || ENCHANTER_IDS.contains(&info.champion_id)
                || info.archetype == KiwiArchetype::Enchanter
                || has_sustain_item
            {
                enemy_sustain_count += 1;
                if !cname.is_empty() {
                    enemy_sustain_names.push(cname.clone());
                }
            }
            if HIGH_SHIELD_IDS.contains(&info.champion_id) || has_shield_item {
                enemy_shield_count += 1;
                if !cname.is_empty() {
                    enemy_shield_names.push(cname.clone());
                }
            }
            if HARD_CC_IDS.contains(&info.champion_id) {
                enemy_cc_count += 1;
            }
        }
    }

    let enemy_tanks = enemy_archs.iter().filter(|&&a| a == KiwiArchetype::Tank).count();
    let enemy_bruisers = enemy_archs.iter().filter(|&&a| a == KiwiArchetype::Bruiser).count();
    let enemy_squishies = enemy_archs.iter().filter(|a| a.is_squishy()).count();
    let enemy_poke = enemy_archs.iter().filter(|&&a| a == KiwiArchetype::PokeMage).count();
    let enemy_enchanters = enemy_archs
        .iter()
        .filter(|&&a| a == KiwiArchetype::Enchanter)
        .count();
    // Excludes self so solo Tank/Bruiser gets "我方缺前排·补坦度" properly
    let ally_frontline_count = other_ally_frontline;

    let mut threat_tags: Vec<String> = Vec::new();
    if enemy_stacked_armor >= 1 {
        threat_tags.push(format!("{enemy_stacked_armor}人叠甲"));
    }
    if enemy_stacked_mr >= 1 {
        threat_tags.push(format!("{enemy_stacked_mr}人叠魔抗"));
    }
    if enemy_sustain_count >= 2 {
        threat_tags.push(format!("{enemy_sustain_count}人高回复"));
    }
    if enemy_crit_count >= 2 {
        threat_tags.push(format!("{enemy_crit_count}人暴击"));
    }
    if enemy_shield_count >= 2 {
        threat_tags.push(format!("{enemy_shield_count}人高盾"));
    }
    if enemy_cc_count >= 3 {
        threat_tags.push(format!("{enemy_cc_count}强控"));
    }
    threat_tags.truncate(4);

    let enemy_damage_hint = if enemy_ap >= 3 && enemy_ad <= 1 {
        "高魔伤".to_string()
    } else if enemy_ad >= 3 && enemy_ap <= 1 {
        "高物伤".to_string()
    } else if enemy_tanks + enemy_bruisers >= 3 {
        "重前排".to_string()
    } else if enemy_squishies >= 4 {
        "多脆皮".to_string()
    } else {
        "均衡".to_string()
    };

    let self_archetype_label = if !self_info.champion_name.is_empty() {
        format!("{}·{}", self_info.champion_name, self_info.build_note)
    } else {
        self_info.build_note.clone()
    };

    Some(LiveTeamTactics {
        ally_summary: format_comp_summary(&ally_archs),
        enemy_summary: format_comp_summary(&enemy_archs),
        enemy_damage_hint,
        self_archetype: self_info.archetype,
        self_damage_profile: self_info.damage_profile,
        self_archetype_label,
        enemy_tanks,
        enemy_bruisers,
        enemy_squishies,
        enemy_poke,
        enemy_enchanters,
        enemy_ap_count: enemy_ap,
        enemy_ad_count: enemy_ad,
        enemy_stacked_armor,
        enemy_stacked_mr,
        ally_frontline_count,
        enemy_sustain_count,
        enemy_hp_stackers,
        enemy_shield_count,
        enemy_crit_count,
        enemy_cc_count,
        enemy_armor_names,
        enemy_mr_names,
        enemy_sustain_names,
        enemy_shield_names,
        enemy_crit_names,
        threat_tags,
    })
}

/// Official KIWI Augment ID for 命运之武器 (Weapon of Destiny).
pub const AUGMENT_DESTINY_WEAPON_ID: u32 = 3081;

fn is_destiny_weapon_augment(aid: u32, name: &str, tooltip: &str) -> bool {
    aid == AUGMENT_DESTINY_WEAPON_ID
        || name.contains("命运之武器")
        || tooltip.contains("命运之武器")
        || tooltip.contains("第一件传说级装备")
}

/// Role-based first legendary item plan for 命运之武器 (3081).
/// Returns `(role_label, recommended_item_ids, item_names, reason)`.
pub fn destiny_weapon_plan(
    self_arch: KiwiArchetype,
    self_profile: DamageProfile,
    enemy_shield_count: usize,
) -> (&'static str, Vec<u32>, &'static str, &'static str) {
    match self_arch {
        KiwiArchetype::Marksman => (
            "射手",
            vec![3153],
            "破败王者之刃",
            "攻速、攻击力、吸血全部吃满升级倍率，打前排与脆皮通吃",
        ),
        KiwiArchetype::Tank => (
            "坦克",
            vec![3084],
            "心之钢",
            "双重无限叠层，最大生命值与被动伤害同步膨胀",
        ),
        KiwiArchetype::Enchanter => (
            "软辅",
            vec![6621],
            "黎明核心",
            "治疗护盾强度与法强双吃升级，中后期奶盾拉满",
        ),
        KiwiArchetype::PokeMage => {
            if self_profile == DamageProfile::Ad {
                if enemy_shield_count >= 2 {
                    (
                        "物理消耗",
                        vec![6695, 2517],
                        "巨蛇之牙 / 无穷饥渴",
                        "敌方多护盾速锁巨蛇之牙破盾，或锁无穷饥渴吃满攻击与全能吸血",
                    )
                } else {
                    (
                        "物理消耗",
                        vec![2517, 6695],
                        "无穷饥渴 / 巨蛇之牙",
                        "物理消耗英雄锁无穷饥渴吃满攻击力与技能全能吸血（敌方多护盾换巨蛇之牙）",
                    )
                }
            } else {
                (
                    "法师",
                    vec![4646],
                    "风暴狂涌",
                    "高法强+百分比移速吃满升级倍率，比卢登滚雪球快得多",
                )
            }
        }
        KiwiArchetype::Bruiser | KiwiArchetype::Assassin => {
            if self_profile == DamageProfile::Ap {
                (
                    "法系战士/刺客",
                    vec![4646],
                    "风暴狂涌",
                    "高法强+百分比移速吃满升级倍率，进场爆发与机动拉满",
                )
            } else if enemy_shield_count >= 2 {
                (
                    "物理战士/刺客",
                    vec![6695, 2517],
                    "巨蛇之牙 / 无穷饥渴",
                    "敌方多护盾可速锁巨蛇之牙，或常规锁无穷饥渴吃满攻击与全能吸血",
                )
            } else {
                (
                    "物理战士/刺客",
                    vec![2517, 6695],
                    "无穷饥渴 / 巨蛇之牙",
                    "常规首件锁无穷饥渴吃满攻击与全能吸血；敌方多护盾可锁巨蛇之牙",
                )
            }
        }
    }
}

/// Metadata for a built-in tactical build rule group exposed in Settings (Morph A unified catalog).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TacticalRuleGroupMeta {
    pub id: String,
    pub category: String,
    pub title: String,
    pub detail: String,
    pub gate_badge: String,
    pub rule_count: usize,
}

/// Authoritative catalog of built-in KIWI tactical build rule groups (single source of truth).
pub fn builtin_tactical_rule_catalog() -> Vec<TacticalRuleGroupMeta> {
    vec![
        TacticalRuleGroupMeta {
            id: "destiny_weapon".to_string(),
            category: "首件".to_string(),
            title: "命运之武器 → 6定位首件必锁".to_string(),
            detail: "首件传说装永久绑定不可售出，按当前定位/敌方护盾自动锁定最优首件并顶进买装目标".to_string(),
            gate_badge: "6定位动态".to_string(),
            rule_count: 1,
        },
        TacticalRuleGroupMeta {
            id: "mech_armor_crash".to_string(),
            category: "机制".to_string(),
            title: "装甲冲击 → 多锁子甲开局".to_string(),
            detail: "1~2 轮早抓先连买 2~3 件锁子甲 (800G) 拉满护甲收益，第 3 轮后自动降级防后期陷阱".to_string(),
            gate_badge: "1~2轮门控".to_string(),
            rule_count: 1,
        },
        TacticalRuleGroupMeta {
            id: "mech_onhit_terminus".to_string(),
            category: "机制".to_string(),
            title: "攻击附法伤 / 飞弹 → 推荐界弓".to_string(),
            detail: "抓到暴击飞弹/点亮他们/注魔/嗡嗡怪兽等强化时推荐界弓 (3000G)；已加定位门控，纯 AP 丢子/软辅/坦克不误推".to_string(),
            gate_badge: "定位门控".to_string(),
            rule_count: 1,
        },
        TacticalRuleGroupMeta {
            id: "upgrade_items".to_string(),
            category: "升级".to_string(),
            title: "升级必出 · 无尽 / 风暴狂涌 / 中娅 / 耀光等".to_string(),
            detail: "覆盖风暴狂涌、无尽、死舞、收集者、中娅、耀光、献祭、贪欲、焚天、花晓之剑共 10 项升级强化，买齐前置顶提示".to_string(),
            gate_badge: "进度追踪".to_string(),
            rule_count: 10,
        },
        TacticalRuleGroupMeta {
            id: "quest_mechanics".to_string(),
            category: "任务".to_string(),
            title: "任务必合 · 沃格勒特帽 / 艾卡西亚 / 终极九头蛇 / 尊我为王等".to_string(),
            detail: "按双件/三件齐备实时追踪合成进度（0/2→2/2），覆盖金铲铲留空位与尊我为王传送门机制".to_string(),
            gate_badge: "多件追踪".to_string(),
            rule_count: 5,
        },
        TacticalRuleGroupMeta {
            id: "stat_conversions".to_string(),
            category: "反转".to_string(),
            title: "属性反转 · 物理转魔法 / 魔法转物理 / 大腕 / 尤里卡等".to_string(),
            detail: "锁定真实输出画像并反向推荐高倍率转化核心装（含攻速转急速/暴伤、法力转法强、生命转穿甲、攻击转攻速）".to_string(),
            gate_badge: "画像锁定".to_string(),
            rule_count: 8,
        },
        TacticalRuleGroupMeta {
            id: "augment_synergies".to_string(),
            category: "联动".to_string(),
            title: "通用协同 · 珠光暴击 / 歌利亚叠血 / 灼烧 / 双刀流 / 治盾 / 移速".to_string(),
            detail: "自动识别强化词条家族，按当前输出画像匹配暴击、心之钢、灼烧、攻速特效、治盾或移速装".to_string(),
            gate_badge: "自动联动".to_string(),
            rule_count: 6,
        },
        TacticalRuleGroupMeta {
            id: "enemy_counters".to_string(),
            category: "对抗".to_string(),
            title: "实时对抗 · 敌方叠抗 / 高回复 / 多护盾 / 暴击与强控".to_string(),
            detail: "根据敌方实时已出装备与阵容构成，自动提示百分比穿甲、重伤、巨蛇之牙、兰顿/魔抗/韧性装".to_string(),
            gate_badge: "实时审计".to_string(),
            rule_count: 4,
        },
    ]
}

/// Map any emitted `BuildAdvisory.id` to its parent `TacticalRuleGroupMeta.id`.
pub fn advisory_rule_group_id(adv_id: &str) -> &'static str {
    if adv_id == "aug:destiny_weapon" {
        "destiny_weapon"
    } else if adv_id == "rule:armor_crash_chain_vest" {
        "mech_armor_crash"
    } else if adv_id == "rule:onhit_magic_terminus" {
        "mech_onhit_terminus"
    } else if adv_id.starts_with("aug:upg_") {
        "upgrade_items"
    } else if adv_id.starts_with("aug:quest_") {
        "quest_mechanics"
    } else if adv_id.starts_with("aug:conv_") || adv_id == "aug:ap_to_haste" {
        "stat_conversions"
    } else if adv_id.starts_with("aug:") {
        "augment_synergies"
    } else if adv_id.starts_with("pen:")
        || adv_id.starts_with("shred:")
        || adv_id.starts_with("gw:")
        || adv_id.starts_with("shield:")
        || adv_id.starts_with("def:")
    {
        "enemy_counters"
    } else {
        "augment_synergies"
    }
}

/// Filter computed build advisories by user-disabled tactical rule group IDs.
pub fn filter_advisories_by_disabled_groups(
    advisories: Vec<BuildAdvisory>,
    disabled_groups: &[String],
) -> Vec<BuildAdvisory> {
    if disabled_groups.is_empty() {
        return advisories;
    }
    advisories
        .into_iter()
        .filter(|a| {
            let g = advisory_rule_group_id(&a.id);
            !disabled_groups.iter().any(|d| d == g)
        })
        .collect()
}

/// Role-gate for special build rules (e.g. Terminus requires on-hit/AS uptime; never push onto pure AP casters or pure tanks).
pub fn special_rule_fits_tactics(rule: &SpecialBuildRule, tactics: Option<&LiveTeamTactics>) -> bool {
    if rule.id == "onhit_magic_terminus" {
        if let Some(t) = tactics {
            let is_pure_ap_caster = matches!(
                t.self_archetype,
                KiwiArchetype::PokeMage | KiwiArchetype::Enchanter
            ) && t.self_damage_profile == DamageProfile::Ap;
            let is_pure_tank = t.self_archetype == KiwiArchetype::Tank
                && t.self_damage_profile == DamageProfile::Tank;
            if is_pure_ap_caster || is_pure_tank {
                return false;
            }
        }
    }
    true
}

/// Check whether a `SpecialBuildRule` matches an augment by name keywords or tooltip semantics.
pub fn rule_matches_augment(rule: &SpecialBuildRule, meta: &AugmentCatalogItem) -> bool {
    if !rule.enabled {
        return false;
    }
    if rule
        .augment_keywords
        .iter()
        .any(|kw| !kw.trim().is_empty() && meta.name.contains(kw.trim()))
    {
        return true;
    }
    let non_empty_tips: Vec<&str> = rule
        .tooltip_all_keywords
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if !non_empty_tips.is_empty() {
        let combined = format!("{} {}", meta.name, meta.tooltip);
        let all_hit = non_empty_tips.iter().all(|&k| {
            if k == "攻击" {
                combined.contains("攻击") || combined.contains("普攻")
            } else {
                combined.contains(k)
            }
        });
        if all_hit {
            return true;
        }
    }
    false
}

/// Context-aware evaluation of a single augment card against live team tactics, own build,
/// current selection round (1..=6), 11M+ high-Elo big-data per-stage stats, and special build rules.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_augment_with_tactics(
    meta: &AugmentCatalogItem,
    hero_pick: Option<&HexHeroAugmentPick>,
    owned_item_ids: &[u32],
    tactics: Option<&LiveTeamTactics>,
    special_rules: &[SpecialBuildRule],
    current_round: u8,
    stage_stats: Option<&AugmentBigDataStages>,
    ddragon: &DDragonCatalog,
) -> AugmentTacticalEval {
    evaluate_augment_with_tactics_with_hero(
        meta,
        hero_pick,
        owned_item_ids,
        tactics,
        special_rules,
        current_round,
        stage_stats,
        None,
        ddragon,
    )
}

/// Hero-aware variant of `evaluate_augment_with_tactics`: prefers per-champion per-stage win rates
/// (gated by `MIN_HERO_STAGE_SAMPLES`) for strength/timing verdicts while keeping global million-game
/// stage stats for structural early-skew/availability signals.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_augment_with_tactics_with_hero(
    meta: &AugmentCatalogItem,
    hero_pick: Option<&HexHeroAugmentPick>,
    owned_item_ids: &[u32],
    tactics: Option<&LiveTeamTactics>,
    special_rules: &[SpecialBuildRule],
    current_round: u8,
    stage_stats: Option<&AugmentBigDataStages>,
    hero_stage_stats: Option<&AramkitHeroAugmentProfile>,
    ddragon: &DDragonCatalog,
) -> AugmentTacticalEval {
    let tip = &meta.tooltip;
    let combined = format!("{} {}", meta.name, tip);

    // Check special build rules first (e.g. 装甲冲击 -> 多锁子甲, 攻击附带法伤 -> 界弓 with role gate),
    // and provide role-aware first-item lock hint for 命运之武器 (3081).
    let matched_rule = special_rules
        .iter()
        .find(|r| rule_matches_augment(r, meta) && special_rule_fits_tactics(r, tactics));
    let special_build_hint = matched_rule.map(|r| r.advice.clone()).or_else(|| {
        if is_destiny_weapon_augment(meta.id, &meta.name, tip) {
            let arch = tactics
                .map(|t| t.self_archetype)
                .unwrap_or(KiwiArchetype::Bruiser);
            let prof = tactics
                .map(|t| t.self_damage_profile)
                .unwrap_or(DamageProfile::Hybrid);
            let shields = tactics.map(|t| t.enemy_shield_count).unwrap_or(0);
            let (role_lbl, _, item_names, _) = destiny_weapon_plan(arch, prof, shields);
            Some(format!(
                "首件必锁（不可售出）：{} → {}",
                role_lbl, item_names
            ))
        } else {
            None
        }
    });

    let mut bonus = 0.0_f64;
    let mut reasons: Vec<String> = Vec::new();
    let mut has_conflict = false;
    let mut is_late_trap = false;

    let hero_metric_for_reason = hero_stage_stats.and_then(|s| {
        s.qualified_metric_for_round(current_round)
            .cloned()
            .or_else(|| s.qualified_all_as_metric(current_round))
    });
    if let Some(ref hm) = hero_metric_for_reason {
        if !hm.tier.is_empty() && hm.rank > 0 {
            reasons.push(format!("本命 {} (#{})", hm.tier, hm.rank));
        } else if hm.rank > 0 {
            reasons.push(format!("本命 #{}", hm.rank));
        }
    } else if let Some(hp) = hero_pick {
        if !hp.grade.is_empty() && hp.rank > 0 {
            reasons.push(format!("本命 {} (#{})", hp.grade, hp.rank));
        } else if hp.rank > 0 {
            reasons.push(format!("本命 #{}", hp.rank));
        }
    }

    // Disambiguate defensive Armor/HP stats from offensive % Armor Pen / % Target Max HP damage
    let is_armor_def = combined.contains("装甲冲击")
        || (combined.contains("护甲")
            && !combined.contains("护甲穿透")
            && !combined.contains("削减护甲"));
    let is_hp_def = combined.contains("生命值")
        && !combined.contains("目标最大生命值")
        && !combined.contains("敌人最大生命值")
        && !combined.contains("额外生命值伤害")
        && !combined.contains("最大生命值伤害");

    if let Some(t) = tactics {
        let is_tank_buster = combined.contains("最大生命值")
            || combined.contains("真实伤害")
            || combined.contains("灼烧")
            || combined.contains("护甲穿透")
            || combined.contains("法术穿透")
            || combined.contains("击碎")
            || combined.contains("巨人杀手");
        let is_burst_or_ap = combined.contains("法术强度")
            || combined.contains("技能可以暴击")
            || combined.contains("【技能】可以暴击")
            || combined.contains("终极技能")
            || combined.contains("技能急速")
            || combined.contains("处决");
        let is_aa_crit_as = (combined.contains("攻击速度")
            || combined.contains("普攻")
            || combined.contains("攻击特效"))
            && !combined.contains("技能");
        let is_tank_def = is_armor_def
            || combined.contains("魔法抗性")
            || is_hp_def
            || combined.contains("体型")
            || combined.contains("韧性");
        let is_anti_poke = combined.contains("治疗")
            || combined.contains("护盾")
            || combined.contains("雪球")
            || combined.contains("移动速度")
            || combined.contains("韧性");

        // 1. Enemy frontline counter (2+ tanks/bruisers)
        if t.enemy_tanks + t.enemy_bruisers >= 2 && is_tank_buster && t.self_archetype.is_carry() {
            bonus += 9.0;
            reasons.push(format!("克制敌方 {} 前排", t.enemy_tanks + t.enemy_bruisers));
        }

        // 2. Squishy enemy + Assassin / AP Burst (e.g. AP Malphite!)
        if t.enemy_squishies >= 3 && t.self_archetype == KiwiArchetype::Assassin && is_burst_or_ap {
            bonus += 8.5;
            reasons.push(format!("{}秒杀敌方 {} 脆皮", t.self_archetype_label, t.enemy_squishies));
        }

        // 3. Anti-poke against 2+ 丢子
        if t.enemy_poke >= 2 && is_anti_poke {
            bonus += 6.0;
            reasons.push(format!("抗敌方 {} 丢子消耗", t.enemy_poke));
        }

        // 4. Heavy single-damage type counter
        if t.enemy_ap_count >= 3 && combined.contains("魔法抗性") {
            bonus += 6.5;
            reasons.push(format!("针对敌方 {} 魔伤", t.enemy_ap_count));
        } else if t.enemy_ad_count >= 3 && is_armor_def {
            bonus += 6.5;
            reasons.push(format!("针对敌方 {} 物伤", t.enemy_ad_count));
        }

        // 5. Own team lacks other frontline & player is tank/bruiser
        if t.ally_frontline_count == 0
            && matches!(t.self_archetype, KiwiArchetype::Tank | KiwiArchetype::Bruiser)
            && is_tank_def
        {
            bonus += 6.0;
            reasons.push("我方缺前排·补坦度".to_string());
        }

        // 6. Own live build alignment / conflict detection
        match t.self_archetype {
            KiwiArchetype::Tank => {
                if is_tank_def {
                    bonus += 5.5;
                    if reasons.len() < 2 {
                        reasons.push("契合坦克出装".to_string());
                    }
                } else if (combined.contains("暴击几率") || combined.contains("法术强度"))
                    && !is_tank_def
                {
                    bonus -= 8.5;
                    has_conflict = true;
                    reasons.push("与当前肉装流派冲突".to_string());
                }
            }
            KiwiArchetype::Marksman => {
                if is_aa_crit_as || combined.contains("暴击") || combined.contains("附带") {
                    bonus += 5.0;
                    if reasons.len() < 2 {
                        reasons.push("契合射手持续输出".to_string());
                    }
                }
            }
            KiwiArchetype::PokeMage | KiwiArchetype::Assassin => {
                if t.self_damage_profile == DamageProfile::Ap && is_aa_crit_as && !combined.contains("魔法伤害") {
                    bonus -= 8.0;
                    has_conflict = true;
                    reasons.push("偏物理普攻·与法强流冲突".to_string());
                } else if is_burst_or_ap {
                    bonus += 4.5;
                }
            }
            KiwiArchetype::Enchanter => {
                if combined.contains("治疗") || combined.contains("护盾") || combined.contains("技能急速") {
                    bonus += 6.0;
                    if reasons.len() < 2 {
                        reasons.push("契合软辅治盾".to_string());
                    }
                }
            }
            KiwiArchetype::Bruiser => {
                if is_tank_def || combined.contains("攻击力") || combined.contains("生命偷取") {
                    bonus += 4.0;
                }
            }
        }
    }

    // Owned Heartsteel + HP scaling bonus
    if owned_item_ids.iter().any(|&id| id % 10000 == 3084)
        && (is_hp_def || meta.name.contains("歌利亚"))
    {
        bonus += 5.0;
        reasons.push("联动已购心之钢".to_string());
    }

    // Round-aware timing evaluation driven by 11M+ high-Elo big-data per-stage rankings
    let is_armor_crash = meta.id == 3049 || meta.name.contains("装甲冲击");
    let owned_armor_items = owned_item_ids
        .iter()
        .filter(|&&iid| {
            ddragon
                .get_item(iid)
                .map(|it| it.armor >= 35.0)
                .unwrap_or(false)
        })
        .count();

    let stage_ref = current_round.min(4);
    let hero_cur_stage = hero_stage_stats.and_then(|s| s.qualified_metric_for_round(current_round));
    let global_cur_stage = stage_stats.and_then(|s| s.metric_for_round(current_round));
    let using_hero_stage = hero_cur_stage.is_some();
    let cur_stage = hero_cur_stage.or(global_cur_stage);

    let hero_s1_wr = hero_stage_stats.and_then(|s| s.stage1_win_rate());
    let global_s1_wr = stage_stats.and_then(|s| s.stage1_win_rate());
    let s1_wr = hero_s1_wr.or(global_s1_wr);
    let wr_drop_vs_r1 = match (hero_s1_wr, hero_cur_stage) {
        (Some(w1), Some(cm)) => Some(w1 - cm.win_rate),
        _ => match (global_s1_wr, global_cur_stage) {
            (Some(w1), Some(cm)) if cm.sample_count >= 500 => Some(w1 - cm.win_rate),
            _ => None,
        },
    };
    let bigdata_late_absent = stage_stats
        .map(|s| s.has_early_data() && s.metric_for_round(current_round).is_none())
        .unwrap_or(false);
    let bigdata_early_skew = stage_stats
        .map(|s| s.has_early_data() && s.early_pick_share >= 0.80)
        .unwrap_or(false);
    // When big-data proves strong & high-sample late-stage performance, do not let generic keywords override it
    let min_healthy_samples = if using_hero_stage {
        MIN_HERO_STAGE_SAMPLES
    } else {
        1000
    };
    let bigdata_late_healthy = cur_stage
        .map(|cm| {
            cm.sample_count >= min_healthy_samples
                && cm.win_rate >= 0.495
                && wr_drop_vs_r1.unwrap_or(0.0) < 0.025
        })
        .unwrap_or(false);
    let semantic_early_scaling = (combined.contains("任务：")
        && (combined.contains("层") || combined.contains("击杀") || combined.contains("心之钢")))
        || combined.contains("永久获得")
        || combined.contains("永久提升")
        || combined.contains("提供金币")
        || combined.contains("额外金币")
        || meta.name.contains("叠角龙")
        || meta.name.contains("夺金");

    if current_round >= 3 {
        if bigdata_late_absent {
            is_late_trap = true;
            bonus -= 9.5;
            reasons.insert(
                0,
                format!("第{current_round}轮偏晚：高分段大数据R{stage_ref}极少抓取"),
            );
        } else if let Some(drop) = wr_drop_vs_r1.filter(|&d| d >= 0.035) {
            is_late_trap = true;
            bonus -= 9.5;
            let drop_pct = (drop * 100.0 * 10.0).round() / 10.0;
            if is_armor_crash && owned_armor_items < 2 {
                reasons.insert(
                    0,
                    format!("第{current_round}轮偏晚：高分段胜率较R1跌{drop_pct:.1}%且未叠锁子甲"),
                );
            } else {
                reasons.insert(
                    0,
                    format!("第{current_round}轮偏晚：高分段胜率较R1跌{drop_pct:.1}%"),
                );
            }
        } else if is_armor_crash && owned_armor_items < 2 {
            is_late_trap = true;
            bonus -= 9.5;
            reasons.insert(
                0,
                format!("第{current_round}轮偏晚：装甲冲击需前期叠锁子甲"),
            );
        } else if bigdata_early_skew || (semantic_early_scaling && !bigdata_late_healthy) {
            is_late_trap = true;
            bonus -= 9.0;
            reasons.insert(
                0,
                format!("第{current_round}轮偏晚：前期成长/节奏强化收益大降"),
            );
        }
    } else if current_round == 1 {
        let hero_s1_strong = hero_stage_stats
            .and_then(|s| s.qualified_metric_for_round(1))
            .map(|m| m.tier == "S" || m.win_rate >= 0.54)
            .unwrap_or(false);
        let global_s1_strong = hero_s1_wr.is_none()
            && stage_stats
                .map(|s| {
                    s.best_stage == 1
                        && s.stages[0]
                            .as_ref()
                            .map(|m| m.sample_count >= 500 && (m.tier == "S" || m.win_rate >= 0.54))
                            .unwrap_or(false)
                })
                .unwrap_or(false);
        let s1_not_weak = s1_wr.map(|w| w >= 0.49).unwrap_or(true);
        if hero_s1_strong {
            bonus += 4.0;
            if let Some(w1) = hero_s1_wr {
                reasons.push(format!("本英雄R1强势 ({:.1}%)", w1 * 100.0));
            }
        } else if global_s1_strong {
            bonus += 4.0;
            if let Some(w1) = global_s1_wr {
                reasons.push(format!("高分段R1强势 ({:.1}%)", w1 * 100.0));
            }
        } else if s1_not_weak && (bigdata_early_skew || semantic_early_scaling || is_armor_crash) {
            bonus += 3.5;
            reasons.push("第1轮抓成长/节奏收益最高".to_string());
        }
    }

    // Special rule bonus when rule matches (skip Armor Crash bonus if flagged as late_trap!)
    if let Some(rule) = matched_rule {
        if rule.id == "armor_crash_chain_vest" && !is_late_trap {
            if let Some(t) = tactics {
                if matches!(t.self_archetype, KiwiArchetype::Tank | KiwiArchetype::Bruiser) {
                    bonus += 6.0;
                    reasons.push("可连出锁子甲拉满护甲".to_string());
                }
            }
        } else if rule.id == "onhit_magic_terminus" {
            if let Some(t) = tactics {
                if matches!(t.self_archetype, KiwiArchetype::Marksman | KiwiArchetype::Bruiser) {
                    bonus += 5.0;
                    reasons.push("配界弓吃满双穿".to_string());
                }
            }
        }
    }

    let (verdict, verdict_label) = if is_late_trap {
        ("late_trap", "后期慎抓")
    } else if has_conflict {
        ("conflict", "流派冲突")
    } else if bonus >= 9.0 {
        ("strong", "本局强推")
    } else if bonus >= 4.5 {
        ("good", "契合局势")
    } else {
        ("neutral", "")
    };

    let reason = if !reasons.is_empty() {
        reasons.into_iter().take(2).collect::<Vec<_>>().join(" · ")
    } else {
        let clean: String = tip
            .replace('\n', " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let short: String = clean.chars().take(32).collect();
        if clean.chars().count() > 32 {
            format!("{short}…")
        } else if !short.is_empty() {
            short
        } else {
            "按 101 全局口径展示".to_string()
        }
    };

    AugmentTacticalEval {
        verdict,
        verdict_label,
        context_bonus: bonus,
        reason,
        special_build_hint,
    }
}

fn format_enemy_names(names: &[String]) -> String {
    match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        2 => format!("{}/{}", names[0], names[1]),
        n => format!("{}/{}等{}人", names[0], names[1], n),
    }
}

/// Compute live tactical build advisories for `OverlayBuild` & `OverlayDeath`:
/// 1. User-configured special augment build rules (e.g. 装甲冲击 -> 多锁子甲, 攻击附带法伤 -> 界弓)
/// 2. Automatic augment-family synergy linking for all picked KIWI augments
/// 3. Live / death-audited enemy-equipment counter-builds (penetration, %HP shred, grievous wounds,
///    anti-shield, anti-crit, MR/Armor/CC defense)
pub fn compute_build_advisories(
    tactics: Option<&LiveTeamTactics>,
    owned_item_ids: &[u32],
    picked_augments: &[u32],
    special_rules: &[SpecialBuildRule],
    hex_data: &HexDataSnapshot,
    ddragon: &DDragonCatalog,
    game_time: f64,
) -> Vec<BuildAdvisory> {
    compute_build_advisories_with_audit(
        tactics,
        owned_item_ids,
        picked_augments,
        special_rules,
        hex_data,
        ddragon,
        game_time,
        false,
    )
}

fn arch_key_has_any(arch_key: &str, preds: &[&str]) -> bool {
    let k = arch_key.trim().to_ascii_lowercase();
    preds.iter().any(|&p| {
        k == p
            || k.split(['_', '-', ' ', '/'])
                .any(|tok| tok == p)
    })
}

/// Returns `true` if `self_archetype_label` was already overridden by live off-meta items
/// in `classify_live_player` (e.g. Heartsteel Tank Katarina -> "转肉坦", AP Malphite -> "AP爆发(刺)").
pub fn is_live_item_overridden_label(self_archetype_label: &str) -> bool {
    let note = self_archetype_label
        .split_once('·')
        .map(|(_, r)| r.trim())
        .unwrap_or_else(|| self_archetype_label.trim());
    matches!(
        note,
        "法坦半肉" | "AP爆发(刺)" | "转肉坦" | "半肉流" | "AP消耗" | "穿甲丢子" | "输出法师"
    )
}

pub fn apply_pivoted_archetype_to_tactics(
    tactics: &mut LiveTeamTactics,
    arch_key: &str,
    arch_label: Option<&str>,
    arch_core_items: &[u32],
    ddragon: &DDragonCatalog,
) {
    let orig_profile = tactics.self_damage_profile;
    let mut core_ap_items = 0usize;
    let mut core_ad_items = 0usize;
    for &iid in arch_core_items {
        if let Some(m) = ddragon.get_item(iid) {
            if m.ap >= 40.0 {
                core_ap_items += 1;
            }
            if m.ad >= 25.0 {
                core_ad_items += 1;
            }
        }
    }

    if arch_key_has_any(arch_key, &["utility", "support", "enchanter"]) {
        tactics.self_archetype = KiwiArchetype::Enchanter;
        tactics.self_damage_profile = DamageProfile::Ap;
    } else if arch_key_has_any(arch_key, &["ap", "mage"])
        && !arch_key_has_any(arch_key, &["bruiser", "fighter", "on_hit", "onhit"])
    {
        tactics.self_archetype = KiwiArchetype::PokeMage;
        tactics.self_damage_profile = DamageProfile::Ap;
    } else if arch_key_has_any(arch_key, &["tank"]) {
        tactics.self_archetype = KiwiArchetype::Tank;
        tactics.self_damage_profile = DamageProfile::Tank;
    } else if arch_key_has_any(arch_key, &["crit"]) {
        tactics.self_archetype = KiwiArchetype::Marksman;
        tactics.self_damage_profile = DamageProfile::Ad;
    } else if arch_key_has_any(arch_key, &["on_hit", "onhit"]) {
        tactics.self_archetype = KiwiArchetype::Marksman;
        tactics.self_damage_profile = if core_ap_items > 0 && core_ad_items == 0 {
            DamageProfile::Ap
        } else if core_ap_items > 0
            || matches!(orig_profile, DamageProfile::Ap | DamageProfile::Hybrid)
        {
            DamageProfile::Hybrid
        } else {
            DamageProfile::Ad
        };
    } else if arch_key_has_any(arch_key, &["lethality", "assassin"]) {
        tactics.self_archetype = KiwiArchetype::Assassin;
        tactics.self_damage_profile = DamageProfile::Ad;
    } else if arch_key_has_any(arch_key, &["bruiser", "fighter"]) {
        tactics.self_archetype = KiwiArchetype::Bruiser;
        tactics.self_damage_profile = if core_ap_items > 0 && core_ad_items == 0 {
            DamageProfile::Ap
        } else if core_ap_items > 0 && core_ad_items > 0 {
            DamageProfile::Hybrid
        } else if orig_profile == DamageProfile::Ap && core_ad_items == 0 {
            DamageProfile::Ap
        } else {
            DamageProfile::Ad
        };
    } else if arch_key_has_any(arch_key, &["ad"]) {
        tactics.self_damage_profile = DamageProfile::Ad;
    } else if arch_key_has_any(arch_key, &["hybrid"]) {
        tactics.self_damage_profile = DamageProfile::Hybrid;
    }

    if let Some(lbl) = arch_label.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some((prefix, _)) = tactics.self_archetype_label.split_once('·') {
            tactics.self_archetype_label = format!("{}·{}", prefix.trim(), lbl);
        } else {
            tactics.self_archetype_label = lbl.to_string();
        }
    }
}

/// Authoritative damage-profile lock for stat-conversion augments:
/// - `1205` (物理转魔法: Bonus AD -> AP): player buys AD items, but deals **magic (AP)** damage.
/// - `1206` (魔法转物理: AP -> Bonus AD): player buys AP items, but deals **physical (AD)** damage.
///
/// Must run regardless of whether an archetype pivot occurred, including AFTER buying conversion items.
pub fn apply_stat_conversion_augments_to_tactics(
    tactics: &mut LiveTeamTactics,
    picked_augments: &[u32],
) {
    let has_ad_to_ap = picked_augments.contains(&1205);
    let has_ap_to_ad = picked_augments.contains(&1206);
    match (has_ad_to_ap, has_ap_to_ad) {
        (true, false) => {
            tactics.self_damage_profile = DamageProfile::Ap;
        }
        (false, true) => {
            tactics.self_damage_profile = DamageProfile::Ad;
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
pub fn compute_build_advisories_with_audit(
    tactics: Option<&LiveTeamTactics>,
    owned_item_ids: &[u32],
    picked_augments: &[u32],
    special_rules: &[SpecialBuildRule],
    hex_data: &HexDataSnapshot,
    ddragon: &DDragonCatalog,
    game_time: f64,
    is_dead: bool,
) -> Vec<BuildAdvisory> {
    let mut advisories = Vec::new();
    let owned_base: HashSet<u32> = owned_item_ids.iter().map(|&id| id % 10000).collect();
    let mut covered_aug_ids: HashSet<u32> = HashSet::new();

    // 1. Unified Mechanical Special Augment Build Rules (e.g. Armor Crash -> Chain Vests, On-Hit Magic -> Terminus)
    for rule in special_rules
        .iter()
        .filter(|r| r.enabled && special_rule_fits_tactics(r, tactics))
    {
        let mut matched_aug: Option<(u32, String)> = None;
        for &aid in picked_augments {
            if let Some(meta) = hex_data.catalog.get(&aid) {
                if rule_matches_augment(rule, meta) {
                    matched_aug = Some((aid, meta.name.clone()));
                    break;
                }
            }
        }
        if let Some((aid, aug_name)) = matched_aug {
            covered_aug_ids.insert(aid);
            let (satisfied, title) = if rule.recommended_item_ids == vec![1031] {
                let cv_count = owned_item_ids
                    .iter()
                    .filter(|&&id| id % 10000 == 1031)
                    .count();
                let armor_completed = owned_item_ids
                    .iter()
                    .filter(|&&id| {
                        ddragon
                            .get_item(id)
                            .map(|it| it.gold_total >= 2200 && it.armor >= 35.0)
                            .unwrap_or(false)
                    })
                    .count();
                let total_armor = cv_count + armor_completed;
                let done = total_armor >= 2;
                let lbl = if done {
                    format!("符文联动 · {aug_name} (已齐备)")
                } else {
                    format!("符文联动 · {aug_name} ({}/2)", total_armor.min(2))
                };
                (done, lbl)
            } else {
                let done = rule
                    .recommended_item_ids
                    .iter()
                    .any(|&rid| owned_base.contains(&(rid % 10000)));
                (done, format!("符文联动 · {aug_name}"))
            };

            advisories.push(BuildAdvisory {
                id: format!("rule:{}", rule.id),
                kind: "special".to_string(),
                title,
                detail: rule.advice.clone(),
                item_ids: rule.recommended_item_ids.clone(),
                priority_before_core: rule.priority_before_core && !satisfied,
                satisfied,
                urgency: "high".to_string(),
                trigger_source: "augment".to_string(),
            });
        }
    }

    // 2. Automatic Augment-Family Build Synergy Engine (links remaining picked augments to verified 16.x items)
    let self_profile = tactics
        .map(|t| t.self_damage_profile)
        .unwrap_or(DamageProfile::Hybrid);
    let self_arch = tactics
        .map(|t| t.self_archetype)
        .unwrap_or(KiwiArchetype::Bruiser);

    let mut emitted_families: HashSet<&'static str> = HashSet::new();
    let enemy_shields = tactics.map(|t| t.enemy_shield_count).unwrap_or(0);
    let has_legendary_item = owned_item_ids.iter().any(|&id| {
        ddragon
            .get_item(id)
            .map(|it| !it.tags.iter().any(|t| t == "Boots") && it.gold_total >= 2200)
            .unwrap_or(false)
    });

    for &aid in picked_augments {
        let meta_opt = hex_data.catalog.get(&aid);
        let aug_name = meta_opt
            .map(|m| m.name.as_str())
            .filter(|n| !n.is_empty())
            .unwrap_or(if aid == AUGMENT_DESTINY_WEAPON_ID {
                "命运之武器"
            } else {
                ""
            });
        let aug_tip = meta_opt.map(|m| m.tooltip.as_str()).unwrap_or("");

        // Highest-priority permanent lock rule: 命运之武器 (3081)
        if is_destiny_weapon_augment(aid, aug_name, aug_tip)
            && emitted_families.insert("destiny_weapon")
        {
            let (role_lbl, items, item_names, reason) =
                destiny_weapon_plan(self_arch, self_profile, enemy_shields);
            let matched_recommended = items.iter().any(|&rid| owned_base.contains(&(rid % 10000)));
            let locked = has_legendary_item || matched_recommended;
            let detail = if locked {
                format!("首件传说装已永久绑定为命运之武器（不可售出）；{role_lbl}最优锁件：{item_names}")
            } else {
                format!("第一件传说装永久绑定且不可售出，务必先买对！{reason}")
            };
            let adv = BuildAdvisory {
                id: "aug:destiny_weapon".to_string(),
                kind: "destiny_weapon".to_string(),
                title: format!("命运之武器 · {}首件必锁「{}」", role_lbl, item_names),
                detail,
                item_ids: items,
                priority_before_core: !locked,
                satisfied: locked,
                urgency: if locked { "info" } else { "high" }.to_string(),
                trigger_source: "augment".to_string(),
            };
            advisories.push(adv);
            continue;
        }

        // 2b. Live 16.24-verified Upgrade / Quest / Conversion build-altering augments (exact IDs)
        let exact_alter: Option<(&'static str, &'static str, Vec<u32>, String, bool)> = match aid {
            // --- 9 Verified Upgrade Augments ---
            3150 => Some((
                "upg_stormsurge",
                "升级必出 · 风暴狂涌",
                vec![4646],
                "「升级：风暴狂涌」风啸改为范围AOE引爆+最大生命值魔伤，优先补风暴狂涌吃满升级".to_string(),
                true,
            )),
            1336 => Some((
                "upg_ie",
                "升级必出 · 无尽之刃",
                vec![3031],
                "「升级：无尽之刃」已送暴击率与500G，买出无尽后暴击追加高额暴伤，优先堆暴击率".to_string(),
                true,
            )),
            2157 => Some((
                "upg_dd",
                "升级必出 · 死亡之舞",
                vec![6333],
                "「升级：死亡之舞」击杀立刻回复125%额外AD生命值，战士/刺客核心续航必出".to_string(),
                true,
            )),
            1320 => Some((
                "upg_collector",
                "升级必出 · 收集者",
                vec![6676],
                "「升级：收集者」提高处决斩杀线并额外产金币，早出收集者快速滚雪球".to_string(),
                true,
            )),
            1318 => Some((
                "upg_zhonya",
                "升级必出 · 中娅沙漏",
                vec![3157],
                "「升级：中娅」大幅减CD且金身期间可自由移动，法系/进场英雄强烈推荐必出".to_string(),
                true,
            )),
            1996 => {
                let sheen_items = match (self_arch, self_profile) {
                    (_, DamageProfile::Ap) => vec![3100],          // 巫妖之祸
                    (KiwiArchetype::Tank, _) => vec![6662, 3078],  // 冰脉护手 / 三相
                    (KiwiArchetype::Marksman, _) => vec![3508, 3078], // 夺萃之镰 / 三相
                    _ => vec![3078, 6662],                         // 三相 / 冰拳
                };
                Some((
                    "upg_sheen",
                    "升级必出 · 咒刃耀光装",
                    sheen_items,
                    "「升级：耀光」咒刃附加额外最大生命值伤害并回血，优先补对应耀光成装".to_string(),
                    true,
                ))
            }
            1319 => Some((
                "upg_immolate",
                "升级必出 · 璀璨回响 / 日炎",
                vec![6664, 3068],
                "「升级：献祭」灼烧敌方英雄持续产金币，优先补璀璨回响或日炎圣盾滚经济".to_string(),
                true,
            )),
            2140 => Some((
                "upg_ravenous",
                "升级必出 · 贪欲九头蛇",
                vec![3074],
                "「升级：贪欲九头蛇」强化范围清线与吸血爆发，物理战士/刺客优先出贪欲九头蛇".to_string(),
                true,
            )),
            2143 => Some((
                "upg_sundered",
                "升级必出 · 焚天",
                vec![6610],
                "「升级：焚天」大幅强化进场首刀暴击与回复，战士核心优先补焚天".to_string(),
                true,
            )),
            1379 => Some((
                "upg_blossoming",
                "升级必出 · 花晓之剑",
                vec![4011],
                "「升级：花晓之剑」大幅提升攻速与花晓之剑群奶量，软辅优先出花晓之剑".to_string(),
                true,
            )),
            // --- 5 Verified Quest / Mechanic Augments ---
            1156 => Some((
                "quest_wooglet",
                "任务必合 · 大帽 + 中娅",
                vec![3089, 3157],
                "「沃格勒特的巫师帽」已送无用大棒，买齐死亡之帽+中娅沙漏立刻合成神级沃格勒特帽".to_string(),
                true,
            )),
            1361 => Some((
                "quest_icathia",
                "任务必合 · 日炎 + 璀璨回响",
                vec![3068, 6664],
                "「艾卡西亚的陷落」已送熔渣，买齐日炎圣盾+璀璨回响立刻合成为神装虚空献祭".to_string(),
                true,
            )),
            2141 => Some((
                "quest_hydra",
                "任务必合 · 三九头蛇",
                vec![3748, 3074, 6698],
                "「终极九头蛇」每件九头蛇送提亚马特，凑齐巨型+贪欲+亵渎九头蛇合成终极九头蛇".to_string(),
                true,
            )),
            1154 => Some((
                "quest_urf",
                "任务提醒 · 海牛阿福的勇士",
                vec![],
                "前期多蹭参与击杀完成任务白拿神装「金铲铲」，注意预留1个空装备栏".to_string(),
                false,
            )),
            1337 => Some((
                "quest_king",
                "机制提醒 · 尊我为王",
                vec![],
                "买出第一件核心传说装后，立刻乘坐敌方传送门即可加冕升级该装并白嫖1枚棱彩符文！".to_string(),
                false,
            )),
            // --- 7 Verified Stat-Conversion Augments ---
            1205 => Some((
                "conv_ad_to_ap",
                "属性反转 · 物理转魔法",
                vec![3004, 3161],
                "额外攻击力高倍率转为法强，推荐魔宗 + 朔极之矛等高AD装反哺巨额法强".to_string(),
                true,
            )),
            1206 => Some((
                "conv_ap_to_ad",
                "属性反转 · 魔法转物理",
                vec![3089, 4645, 3115],
                "法术强度高倍率转为额外攻击力，可出大帽/影焰/纳什之牙换取极高AD爆发".to_string(),
                true,
            )),
            2018 => {
                let items = if self_profile == DamageProfile::Ap {
                    vec![3115, 3124]
                } else {
                    vec![3085, 3046, 3124]
                };
                Some((
                    "conv_as_to_ah",
                    "攻速转急速 · 纯粹主义者",
                    items,
                    "所有攻击速度转化为技能急速，高攻速装备（纳什/飓风/绿叉）可换海量技能CD".to_string(),
                    false,
                ))
            }
            3018 => Some((
                "conv_as_to_critdmg",
                "攻速转暴伤 · 大腕",
                vec![3031, 3046, 3085],
                "攻击速度转化为暴击伤害，优先无尽之刃 + 绿叉/飓风拉满暴击与暴伤倍率".to_string(),
                true,
            )),
            3059 => Some((
                "conv_mana_to_ap",
                "法力转法强 · 没法力没问题",
                vec![3003, 6657, 2503],
                "装备法力值全部转为法强并放大总法强，优先大天使 + 时光之杖 + 黯炎火炬叠蓝量".to_string(),
                true,
            )),
            3063 => Some((
                "conv_hp_to_leth",
                "生命转穿甲 · 溺水之赠礼",
                vec![3071, 3053, 2501],
                "额外生命值转化为穿甲，优先黑切 + 血手 + 霸王血铠走半肉高穿甲路线".to_string(),
                false,
            )),
            3058 => Some((
                "conv_ad_to_as",
                "攻击转攻速 · 嗡嗡怪兽",
                vec![3072, 3031, 3004],
                "攻击力转化为攻速并附带魔法特效，直接堆饮血/无尽/魔宗等高AD大件白嫖极高攻速".to_string(),
                false,
            )),
            1030 => Some((
                "ap_to_haste",
                "法强转急速 · 尤里卡",
                vec![3089, 4645, 2503],
                "「尤里卡」按法强转化大量技能急速，优先大帽/影焰/黯炎火炬堆高法强拉满CD".to_string(),
                false,
            )),
            _ => None,
        };

        if let Some((fam, title, items, detail, prio)) = exact_alter {
            if emitted_families.insert(fam) {
                let (satisfied, display_title) = if items.is_empty() {
                    (false, title.to_string())
                } else if aid == 1156 {
                    // Wooglet's quest requires BOTH Deathcap (3089) AND Zhonya's (3157),
                    // or already combined into Wooglet's Witchcap (3090 / name match).
                    let done = owned_base.contains(&3090)
                        || (owned_base.contains(&3089) && owned_base.contains(&3157))
                        || owned_item_ids.iter().any(|&id| {
                            ddragon
                                .get_item(id)
                                .map(|m| m.name.contains("沃格勒特"))
                                .unwrap_or(false)
                        });
                    let have = [3089u32, 3157]
                        .iter()
                        .filter(|id| owned_base.contains(id))
                        .count();
                    let t = if done {
                        format!("{title} (已合成)")
                    } else {
                        format!("{title} ({have}/2)")
                    };
                    (done, t)
                } else if aid == 2141 {
                    // Ultimate Hydra quest requires all 3 Hydras or already transformed reward
                    let done = items.iter().all(|&rid| owned_base.contains(&(rid % 10000)))
                        || owned_item_ids.iter().any(|&id| {
                            ddragon
                                .get_item(id)
                                .map(|m| m.name.contains("终极九头蛇"))
                                .unwrap_or(false)
                        });
                    let have = items
                        .iter()
                        .filter(|&&rid| owned_base.contains(&(rid % 10000)))
                        .count();
                    let t = if done {
                        format!("{title} (已合成)")
                    } else {
                        format!("{title} ({have}/{})", items.len())
                    };
                    (done, t)
                } else if aid == 1361 {
                    // Fall of Icathia quest requires BOTH Sunfire (3068) AND Hollow Radiance (6664),
                    // or already combined into Void Immolation (223069 / name match).
                    let done = owned_base.contains(&3069)
                        || (owned_base.contains(&3068) && owned_base.contains(&6664))
                        || owned_item_ids.iter().any(|&id| {
                            ddragon
                                .get_item(id)
                                .map(|m| m.name.contains("虚空献祭"))
                                .unwrap_or(false)
                        });
                    let have = [3068u32, 6664]
                        .iter()
                        .filter(|id| owned_base.contains(id))
                        .count();
                    let t = if done {
                        format!("{title} (已合成)")
                    } else {
                        format!("{title} ({have}/2)")
                    };
                    (done, t)
                } else {
                    (
                        items.iter().any(|&rid| owned_base.contains(&(rid % 10000))),
                        title.to_string(),
                    )
                };
                advisories.push(BuildAdvisory {
                    id: format!("aug:{fam}"),
                    kind: "augment_synergy".to_string(),
                    title: display_title,
                    detail,
                    item_ids: items,
                    priority_before_core: prio && !satisfied,
                    satisfied,
                    urgency: "high".to_string(),
                    trigger_source: "augment".to_string(),
                });
                continue;
            }
        }

        // Only skip Step 2c generic keyword families when already handled by Step 1 special_rules
        if covered_aug_ids.contains(&aid) {
            continue;
        }

        let Some(meta) = meta_opt else {
            continue;
        };
        let combined = format!("{} {}", meta.name, meta.tooltip);

        let syn: Option<(&'static str, Vec<u32>, String)> = if (meta.name.contains("珠光护手")
            || meta.name.contains("易损")
            || combined.contains("技能可以暴击")
            || combined.contains("【技能】可以暴击"))
            && emitted_families.insert("spell_crit")
        {
            let items = if self_profile == DamageProfile::Ap {
                vec![3031, 4645] // 无尽之刃 + 影焰
            } else {
                vec![3031, 3036] // 无尽之刃 + 多米尼克
            };
            Some((
                "spell_crit",
                items,
                format!("「{}」技能吃暴击收益，补无尽之刃/影焰放大爆发", meta.name),
            ))
        } else if (meta.name.contains("歌利亚")
            || meta.name.contains("星界躯体")
            || meta.name.contains("坦克引擎")
            || meta.name.contains("钢化你心")
            || meta.name.contains("叠角龙"))
            && emitted_families.insert("hp_scale")
        {
            let items = match self_profile {
                DamageProfile::Ap => vec![4633, 3084, 3083], // 裂隙制造者 + 心之钢 + 狂徒
                DamageProfile::Ad => vec![3084, 2501, 3083], // 心之钢 + 霸王血铠 + 狂徒
                _ => vec![3084, 2502, 2501],                 // 心之钢 + 无终恨意 + 霸王血铠
            };
            Some((
                "hp_scale",
                items,
                format!("「{}」按最大生命值缩放，联动心之钢/血铠/裂隙收益极高", meta.name),
            ))
        } else if (meta.name.contains("炼狱导管")
            || meta.name.contains("溢流")
            || meta.name.contains("大法师")
            || combined.contains("施加灼烧"))
            && emitted_families.insert("burn_haste")
        {
            Some((
                "burn_haste",
                vec![6653, 2503, 3116], // 兰德里 + 黯炎火炬 + 冰杖
                format!("「{}」高频触发技能/灼烧，推荐兰德里 + 黯炎火炬 + 冰杖", meta.name),
            ))
        } else if (meta.name.contains("双刀流")
            || meta.name.contains("台风")
            || meta.name.contains("神射法师")
            || combined.contains("攻击特效"))
            && emitted_families.insert("onhit_as")
        {
            Some((
                "onhit_as",
                vec![3302, 3153, 3124], // 界弓 + 破败 + 羊刀
                format!("「{}」高频触发攻击特效，联动界弓 / 破败 / 鬼索", meta.name),
            ))
        } else if (meta.name.contains("强力护盾")
            || meta.name.contains("加固护盾")
            || meta.name.contains("会心治疗"))
            && emitted_families.insert("heal_shield")
        {
            let items = if self_arch == KiwiArchetype::Enchanter {
                vec![6617, 6621, 3107] // 月石 + 黎明核心 + 救赎
            } else {
                vec![3065, 2502] // 振奋盔甲 + 无终恨意
            };
            Some((
                "heal_shield",
                items,
                format!("「{}」强化治盾循环，联动对应治盾/振奋装备", meta.name),
            ))
        } else if (meta.name.contains("终极刷新") || meta.name.contains("精雕细琢"))
            && emitted_families.insert("ult_item_haste")
        {
            let items = match self_profile {
                DamageProfile::Ap => vec![3118, 3157], // 残疫 + 中娅
                DamageProfile::Ad => vec![3161, 6692], // 朔极之矛 + 星蚀
                _ => vec![3084, 2502],                 // 心之钢 + 无终恨意
            };
            Some((
                "ult_item_haste",
                items,
                format!("「{}」高额技能/装备急速，优先带强力主动或冷却触发装", meta.name),
            ))
        } else if (meta.name.contains("逃跑计划")
            || meta.name.contains("练腿日")
            || meta.name.contains("踢踏舞")
            || meta.name.contains("快步"))
            && emitted_families.insert("move_speed")
        {
            let items = match self_profile {
                DamageProfile::Ad => vec![3046, 3742], // 幻影之舞 + 亡板
                _ => vec![3742, 4401],                 // 亡者的板甲 + 自然之力
            };
            Some((
                "move_speed",
                items,
                format!("「{}」拉满机动性，配合移速装风筝/追击滚雪球", meta.name),
            ))
        } else {
            None
        };

        if let Some((fam, items, detail)) = syn {
            let satisfied = items.iter().any(|&rid| owned_base.contains(&(rid % 10000)));
            advisories.push(BuildAdvisory {
                id: format!("aug:{fam}"),
                kind: "augment_synergy".to_string(),
                title: format!("符文联动 · {}", meta.name),
                detail,
                item_ids: items,
                priority_before_core: false,
                satisfied,
                urgency: "high".to_string(),
                trigger_source: "augment".to_string(),
            });
        }
    }

    let Some(t) = tactics else {
        return advisories;
    };

    let trigger_src = if is_dead {
        "death_audit".to_string()
    } else {
        "enemy_items".to_string()
    };

    let completed_items = owned_item_ids
        .iter()
        .filter(|&&id| {
            ddragon
                .get_item(id)
                .map(|it| it.gold_total >= 2200)
                .unwrap_or(false)
        })
        .count();

    let has_armor_pen = owned_item_ids.iter().any(|&id| {
        ddragon
            .get_item(id)
            .map(|it| it.has_pct_armor_pen)
            .unwrap_or(false)
    });
    let has_magic_pen = owned_item_ids.iter().any(|&id| {
        ddragon
            .get_item(id)
            .map(|it| it.has_pct_magic_pen)
            .unwrap_or(false)
    });
    let has_gw = owned_item_ids.iter().any(|&id| {
        ddragon
            .get_item(id)
            .map(|it| it.has_grievous_wounds)
            .unwrap_or(false)
    });
    let has_mr_def = owned_item_ids.iter().any(|&id| {
        ddragon
            .get_item(id)
            .map(|it| it.gold_total >= 2200 && it.mr >= 40.0)
            .unwrap_or(false)
    });
    let has_armor_def = owned_item_ids.iter().any(|&id| {
        ddragon
            .get_item(id)
            .map(|it| it.gold_total >= 2200 && it.armor >= 40.0)
            .unwrap_or(false)
    });
    let has_tenacity_or_cc_def = owned_item_ids.iter().any(|&id| {
        let base = id % 10000;
        base == 3111
            || base == 3102
            || base == 3139
            || ddragon
                .get_item(id)
                .map(|it| it.has_tenacity_or_qss)
                .unwrap_or(false)
    });

    // 3. Real-Time Penetration Counter-Build (triggers immediately when enemies stack Armor/MR, or mid-game vs 2+ frontline)
    let enemy_frontline = t.enemy_tanks + t.enemy_bruisers;
    let mid_game_ready = completed_items >= 1 || game_time >= 360.0 || is_dead;
    if t.self_archetype.is_carry() {
        match t.self_damage_profile {
            DamageProfile::Ad
                if !has_armor_pen
                    && (t.enemy_stacked_armor >= 1 || (enemy_frontline >= 2 && mid_game_ready)) =>
            {
                let who = format_enemy_names(&t.enemy_armor_names);
                let reason = if !who.is_empty() {
                    format!("敌方 {who} 已叠护甲，建议尽早补百分比物穿")
                } else {
                    format!("敌方 {enemy_frontline} 名坦克/战士前排，需补百分比物穿")
                };
                advisories.push(BuildAdvisory {
                    id: "pen:ad".to_string(),
                    kind: "penetration".to_string(),
                    title: "针对叠甲 · 补物穿".to_string(),
                    detail: reason,
                    item_ids: vec![3036, 3033, 6694],
                    priority_before_core: false,
                    satisfied: false,
                    urgency: if t.enemy_stacked_armor >= 1 { "high" } else { "medium" }.to_string(),
                    trigger_source: trigger_src.clone(),
                });
            }
            DamageProfile::Ap
                if !has_magic_pen
                    && (t.enemy_stacked_mr >= 1 || (enemy_frontline >= 2 && mid_game_ready)) =>
            {
                let who = format_enemy_names(&t.enemy_mr_names);
                let reason = if !who.is_empty() {
                    format!("敌方 {who} 已叠魔抗，建议尽快补百分比法穿")
                } else {
                    format!("敌方 {enemy_frontline} 名前排，中后期补法穿打动前排")
                };
                advisories.push(BuildAdvisory {
                    id: "pen:ap".to_string(),
                    kind: "penetration".to_string(),
                    title: "针对魔抗 · 补法穿".to_string(),
                    detail: reason,
                    item_ids: vec![3135, 3137, 8010],
                    priority_before_core: false,
                    satisfied: false,
                    urgency: if t.enemy_stacked_mr >= 1 { "high" } else { "medium" }.to_string(),
                    trigger_source: trigger_src.clone(),
                });
            }
            DamageProfile::Hybrid
                if (!has_armor_pen || !has_magic_pen)
                    && (t.enemy_stacked_armor >= 1
                        || t.enemy_stacked_mr >= 1
                        || (enemy_frontline >= 2 && mid_game_ready)) =>
            {
                advisories.push(BuildAdvisory {
                    id: "pen:hybrid".to_string(),
                    kind: "penetration".to_string(),
                    title: "针对双抗 · 补双穿".to_string(),
                    detail: "敌方前排/双抗已起，推荐「界弓」兼顾攻速与双穿".to_string(),
                    item_ids: vec![3302, 3135],
                    priority_before_core: false,
                    satisfied: false,
                    urgency: "high".to_string(),
                    trigger_source: trigger_src.clone(),
                });
            }
            _ => {}
        }
    }

    // 4. % Max-HP Shred against HP / Heartsteel stackers
    if t.enemy_hp_stackers >= 2 && t.self_archetype.is_carry() {
        match t.self_damage_profile {
            DamageProfile::Ap if !owned_base.contains(&6653) => {
                advisories.push(BuildAdvisory {
                    id: "shred:hp_ap".to_string(),
                    kind: "hp_shred".to_string(),
                    title: "针对堆血 · 兰德里灼烧".to_string(),
                    detail: format!("敌方 {} 人高血量/心之钢，补兰德里打百分比灼烧", t.enemy_hp_stackers),
                    item_ids: vec![6653, 8010],
                    priority_before_core: false,
                    satisfied: false,
                    urgency: "medium".to_string(),
                    trigger_source: trigger_src.clone(),
                });
            }
            DamageProfile::Ad if !owned_base.contains(&3153) => {
                advisories.push(BuildAdvisory {
                    id: "shred:hp_ad".to_string(),
                    kind: "hp_shred".to_string(),
                    title: "针对堆血 · 破败切肉".to_string(),
                    detail: format!("敌方 {} 人高血量/心之钢，破败百分比当前生命伤害极高", t.enemy_hp_stackers),
                    item_ids: vec![3153, 3036],
                    priority_before_core: false,
                    satisfied: false,
                    urgency: "medium".to_string(),
                    trigger_source: trigger_src.clone(),
                });
            }
            _ => {}
        }
    }

    // 5. Grievous Wounds against high healing / lifesteal / enchanters
    let sustain_count = t.enemy_sustain_count.max(t.enemy_enchanters);
    if !has_gw && sustain_count >= 2 && (completed_items >= 1 || is_dead || game_time >= 240.0) {
        let gw_items = match t.self_damage_profile {
            DamageProfile::Ad => vec![3033, 6609],
            DamageProfile::Ap => vec![3165],
            DamageProfile::Tank => vec![3075],
            DamageProfile::Hybrid => vec![3033, 3165],
        };
        let who = format_enemy_names(&t.enemy_sustain_names);
        let detail = if !who.is_empty() {
            format!("敌方 {who} 回复/吸血强，优先 800G 小重伤再合成")
        } else {
            format!("敌方 {sustain_count} 名高回复/软辅，建议尽早补重伤")
        };
        advisories.push(BuildAdvisory {
            id: "gw:sustain".to_string(),
            kind: "grievous".to_string(),
            title: "针对回复 · 补重伤".to_string(),
            detail,
            item_ids: gw_items,
            priority_before_core: false,
            satisfied: false,
            urgency: if sustain_count >= 3 { "high" } else { "medium" }.to_string(),
            trigger_source: trigger_src.clone(),
        });
    }

    // 6. Anti-Shield counter-build (巨蛇之牙 / 影焰)
    if t.enemy_shield_count >= 2 && t.self_archetype.is_carry() && (completed_items >= 1 || is_dead) {
        match t.self_damage_profile {
            DamageProfile::Ad if !owned_base.contains(&6695) => {
                let who = format_enemy_names(&t.enemy_shield_names);
                advisories.push(BuildAdvisory {
                    id: "shield:ad".to_string(),
                    kind: "anti_shield".to_string(),
                    title: "针对多盾 · 巨蛇之牙".to_string(),
                    detail: format!("敌方 {} 护盾极厚，巨蛇之牙直接削盾 50%", if who.is_empty() { format!("{}人", t.enemy_shield_count) } else { who }),
                    item_ids: vec![6695],
                    priority_before_core: false,
                    satisfied: false,
                    urgency: "medium".to_string(),
                    trigger_source: trigger_src.clone(),
                });
            }
            DamageProfile::Ap if !owned_base.contains(&4645) => {
                let who = format_enemy_names(&t.enemy_shield_names);
                advisories.push(BuildAdvisory {
                    id: "shield:ap".to_string(),
                    kind: "anti_shield".to_string(),
                    title: "针对多盾 · 影焰破盾".to_string(),
                    detail: format!("敌方 {} 护盾较多，补影焰提升爆发穿盾", if who.is_empty() { format!("{}人", t.enemy_shield_count) } else { who }),
                    item_ids: vec![4645],
                    priority_before_core: false,
                    satisfied: false,
                    urgency: "info".to_string(),
                    trigger_source: trigger_src.clone(),
                });
            }
            _ => {}
        }
    }

    // 7. Targeted Defensive Counter-Builds (Heavy AP / Crit / AD / Hard CC)
    if t.enemy_ap_count >= 3 && !has_mr_def {
        let (items, note) = match t.self_archetype {
            KiwiArchetype::Tank => (vec![4401, 2504, 3065], "敌方多魔伤，补自然之力 / 败魔 / 振奋拉满魔抗"),
            KiwiArchetype::Bruiser | KiwiArchetype::Marksman => {
                (vec![3156, 3091], "敌方多魔伤，补饮魔刀 / 智慧末刃防被一套秒")
            }
            _ => (vec![3102], "敌方多魔伤，补女妖面纱挡关键先手消耗"),
        };
        advisories.push(BuildAdvisory {
            id: "def:mr".to_string(),
            kind: "defense".to_string(),
            title: format!("针对 {} 魔伤 · 补魔抗", t.enemy_ap_count),
            detail: note.to_string(),
            item_ids: items,
            priority_before_core: false,
            satisfied: false,
            urgency: "high".to_string(),
            trigger_source: trigger_src.clone(),
        });
    } else if t.enemy_crit_count >= 2 && !owned_base.contains(&3143) && !has_armor_def {
        let who = format_enemy_names(&t.enemy_crit_names);
        let (items, note) = match t.self_archetype {
            KiwiArchetype::Tank | KiwiArchetype::Bruiser => (
                vec![3143, 3110],
                format!("敌方 {who} 已出暴击，兰顿之兆减免暴击伤害性价比最高"),
            ),
            KiwiArchetype::PokeMage | KiwiArchetype::Assassin | KiwiArchetype::Enchanter
                if t.self_damage_profile == DamageProfile::Ap =>
            {
                (vec![3157], format!("敌方 {who} 暴击成型，补中娅沙漏保命"))
            }
            _ => (vec![6333, 3026], format!("敌方 {who} 暴击成型，补死亡之舞 / 复活甲防秒")),
        };
        advisories.push(BuildAdvisory {
            id: "def:crit".to_string(),
            kind: "defense".to_string(),
            title: "针对暴击 · 补防暴甲".to_string(),
            detail: note,
            item_ids: items,
            priority_before_core: false,
            satisfied: false,
            urgency: "high".to_string(),
            trigger_source: trigger_src.clone(),
        });
    } else if t.enemy_ad_count >= 3 && !has_armor_def {
        let (items, note) = match t.self_archetype {
            KiwiArchetype::Tank => (vec![3110, 3075, 3742], "敌方多物伤，补冰霜之心 / 反甲 / 亡板抗伤"),
            KiwiArchetype::Bruiser => (vec![6333, 3053], "敌方多物伤，补死亡之舞 / 血手扛集火"),
            _ if t.self_damage_profile == DamageProfile::Ap => {
                (vec![3157], "敌方多物伤突进，补中娅沙漏规避爆发")
            }
            _ => (vec![3026, 6333], "敌方多物伤，补守护天使 / 死亡之舞"),
        };
        advisories.push(BuildAdvisory {
            id: "def:armor".to_string(),
            kind: "defense".to_string(),
            title: format!("针对 {} 物伤 · 补护甲", t.enemy_ad_count),
            detail: note.to_string(),
            item_ids: items,
            priority_before_core: false,
            satisfied: false,
            urgency: "medium".to_string(),
            trigger_source: trigger_src.clone(),
        });
    }

    if t.enemy_cc_count >= 3 && !has_tenacity_or_cc_def {
        let items = match t.self_damage_profile {
            DamageProfile::Ap => vec![3111, 3102],
            DamageProfile::Ad => vec![3111, 3139],
            _ => vec![3111],
        };
        advisories.push(BuildAdvisory {
            id: "def:cc".to_string(),
            kind: "defense".to_string(),
            title: format!("针对 {} 强控 · 补韧性/解控", t.enemy_cc_count),
            detail: "敌方硬控极多，推荐水银之靴（或女妖/水银弯刀）防止进场暴毙".to_string(),
            item_ids: items,
            priority_before_core: false,
            satisfied: false,
            urgency: "medium".to_string(),
            trigger_source: trigger_src,
        });
    }

    // Order: unsatisfied before satisfied -> priority_before_core -> augment synergies -> high urgency
    advisories.sort_by_key(|a| {
        let urg = match a.urgency.as_str() {
            "high" => 0u8,
            "medium" => 1,
            _ => 2,
        };
        let kind_rank = match a.kind.as_str() {
            "destiny_weapon" => 0u8,
            "special" => 1,
            "augment_synergy" => 2,
            "penetration" => 3,
            "grievous" => 4,
            "defense" => 5,
            "hp_shred" => 6,
            "anti_shield" => 7,
            _ => 8,
        };
        (a.satisfied, !a.priority_before_core, urg, kind_rank)
    });

    advisories
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::default_special_build_rules;
    use crate::sources::ddragon::{ChampionMeta, ItemMeta};

    fn mk_champ(id: i64, name: &str, tags: &[&str]) -> ChampionMeta {
        ChampionMeta {
            id,
            key: name.into(),
            name: name.into(),
            title: name.into(),
            tags: tags.iter().map(|s| s.to_string()).collect(),
            icon_url: String::new(),
            ..Default::default()
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn mk_item(
        id: u32,
        name: &str,
        gold: u32,
        ap: f64,
        ad: f64,
        hp: f64,
        armor: f64,
        mr: f64,
        pen_ad: bool,
        pen_ap: bool,
    ) -> ItemMeta {
        ItemMeta {
            id,
            name: name.into(),
            gold_total: gold,
            ad,
            ap,
            armor,
            mr,
            hp,
            has_pct_armor_pen: pen_ad,
            has_pct_magic_pen: pen_ap,
            ..Default::default()
        }
    }

    fn sample_ddragon() -> DDragonCatalog {
        let mut dd = DDragonCatalog::default();
        dd.champions.insert(54, mk_champ(54, "熔岩巨兽", &["Tank", "Fighter"]));
        dd.champions.insert(111, mk_champ(111, "深海泰坦", &["Tank", "Support"]));
        dd.champions.insert(101, mk_champ(101, "远古巫灵", &["Mage"]));
        dd.champions.insert(222, mk_champ(222, "暴走萝莉", &["Marksman"]));
        dd.champions.insert(238, mk_champ(238, "影流之主", &["Assassin"]));
        dd.items.insert(1031, mk_item(1031, "锁子甲", 800, 0.0, 0.0, 0.0, 40.0, 0.0, false, false));
        dd.items.insert(3084, mk_item(3084, "心之钢", 3000, 0.0, 0.0, 900.0, 0.0, 0.0, false, false));
        dd.items.insert(3075, mk_item(3075, "荆棘之甲", 2450, 0.0, 0.0, 150.0, 75.0, 0.0, false, false));
        dd.items.insert(4646, mk_item(4646, "风暴狂涌", 2800, 90.0, 0.0, 0.0, 0.0, 0.0, false, false));
        dd.items.insert(3089, mk_item(3089, "灭世者的死亡之帽", 3600, 130.0, 0.0, 0.0, 0.0, 0.0, false, false));
        dd.items.insert(
            3031,
            ItemMeta {
                crit: 0.25,
                ..mk_item(3031, "无尽之刃", 3600, 0.0, 70.0, 0.0, 0.0, 0.0, false, false)
            },
        );
        dd.items.insert(3036, mk_item(3036, "多米尼克领主的致意", 3300, 0.0, 35.0, 0.0, 0.0, 0.0, true, false));
        dd.items.insert(3302, mk_item(3302, "界弓", 3000, 0.0, 30.0, 0.0, 0.0, 0.0, true, true));
        dd
    }

    #[test]
    fn distinguishes_ap_malphite_as_assassin_vs_tank_malphite_as_tank() {
        let dd = sample_ddragon();
        let (ap_malph, _, _) = classify_live_player(54, "熔岩巨兽", &[4646, 3089], &dd);
        assert_eq!(ap_malph.archetype, KiwiArchetype::Assassin);
        assert_eq!(ap_malph.damage_profile, DamageProfile::Ap);

        let (tank_malph, stacked_armor, _) = classify_live_player(54, "熔岩巨兽", &[3084, 3075], &dd);
        assert_eq!(tank_malph.archetype, KiwiArchetype::Tank);
        assert!(stacked_armor);
    }

    #[test]
    fn summarizes_two_tanks_one_poke_one_adc_one_assassin_and_triggers_pen_and_special_rules() {
        let dd = sample_ddragon();
        let mk_p = |name: &str, champ: &str, team: &str, items: Vec<u32>| LiveClientPlayerState {
            riot_id: name.into(),
            game_name: name.into(),
            tag_line: String::new(),
            champion_name: champ.into(),
            team: team.into(),
            level: 11,
            is_dead: false,
            respawn_timer: 0.0,
            kills: 3,
            deaths: 2,
            assists: 5,
            creep_score: 20,
            item_ids: items,
        };
        let players = vec![
            mk_p("Me", "暴走萝莉", "ORDER", vec![3031, 3031]),
            mk_p("E1", "熔岩巨兽", "CHAOS", vec![3084, 3075]),
            mk_p("E2", "深海泰坦", "CHAOS", vec![3084]),
            mk_p("E3", "远古巫灵", "CHAOS", vec![4646]),
            mk_p("E4", "暴走萝莉", "CHAOS", vec![3031]),
            mk_p("E5", "影流之主", "CHAOS", vec![3031]),
        ];

        let tactics = analyze_live_team_tactics(
            &players,
            "Me",
            222,
            "暴走萝莉",
            &[3031, 3031],
            &dd,
        )
        .expect("tactics");
        assert_eq!(tactics.enemy_summary, "2坦 1丢子 1射 1刺");
        assert_eq!(tactics.enemy_tanks, 2);

        let mut hex = HexDataSnapshot::default();
        hex.catalog.insert(
            3049,
            AugmentCatalogItem {
                id: 3049,
                name: "装甲冲击".into(),
                name_en: "ArmorCrash".into(),
                level: "kGold".into(),
                level_zh: "黄金".into(),
                tooltip: "施放技能后下一次普攻造成额外物理伤害".into(),
                icon_url: String::new(),
                small_icon_url: String::new(),
            },
        );
        hex.catalog.insert(
            1051,
            AugmentCatalogItem {
                id: 1051,
                name: "点亮他们！".into(),
                name_en: "LightEmUp".into(),
                level: "kSilver".into(),
                level_zh: "白银".into(),
                tooltip: "每第4次攻击发射4个飞弹以造成魔法伤害。".into(),
                icon_url: String::new(),
                small_icon_url: String::new(),
            },
        );

        let rules = default_special_build_rules();
        let advs = compute_build_advisories(
            Some(&tactics),
            &[3031, 3031],
            &[3049, 1051],
            &rules,
            &hex,
            &dd,
            500.0,
        );

        assert!(advs.iter().any(|a| a.id == "rule:armor_crash_chain_vest" && a.priority_before_core));
        assert!(advs.iter().any(|a| a.id == "rule:onhit_magic_terminus" && a.item_ids == vec![3302]));
        assert!(advs.iter().any(|a| a.id == "pen:ad"));

        // Once player buys Dominik (3036), AD pen reminder disappears!
        let advs_after_pen = compute_build_advisories(
            Some(&tactics),
            &[3031, 3031, 3036],
            &[],
            &rules,
            &hex,
            &dd,
            500.0,
        );
        assert!(!advs_after_pen.iter().any(|a| a.id == "pen:ad"));
    }

    #[test]
    fn round_aware_flags_armor_crash_and_early_stackers_as_late_trap_after_round_3() {
        use crate::sources::aramkit::StageAugmentMetric;

        let dd = sample_ddragon();
        let rules = default_special_build_rules();
        let armor_crash = AugmentCatalogItem {
            id: 3049,
            name: "装甲冲击".into(),
            name_en: "ArmorCrash".into(),
            level: "kGold".into(),
            level_zh: "黄金".into(),
            tooltip: "施放技能后，你的下一次普通攻击会对附近敌人造成额外物理伤害。".into(),
            icon_url: String::new(),
            small_icon_url: String::new(),
        };
        let steel_heart = AugmentCatalogItem {
            id: 1152,
            name: "钢化你心".into(),
            name_en: "SteelYourHeart".into(),
            level: "kGold".into(),
            level_zh: "黄金".into(),
            tooltip: "任务：持有【心之钢】且层数在300层或以上。".into(),
            icon_url: String::new(),
            small_icon_url: String::new(),
        };
        let ac_bigdata = AugmentBigDataStages {
            augment_id: 3049,
            stages: [
                Some(StageAugmentMetric { stage: 1, rank: 20, tier: "S".into(), sample_count: 80000, win_rate: 0.5652, pick_rate: 0.0067 }),
                Some(StageAugmentMetric { stage: 2, rank: 35, tier: "S".into(), sample_count: 42000, win_rate: 0.5317, pick_rate: 0.0036 }),
                Some(StageAugmentMetric { stage: 3, rank: 60, tier: "A".into(), sample_count: 44000, win_rate: 0.5162, pick_rate: 0.0039 }),
                Some(StageAugmentMetric { stage: 4, rank: 70, tier: "A".into(), sample_count: 38000, win_rate: 0.5080, pick_rate: 0.0038 }),
            ],
            early_pick_share: 0.57,
            best_stage: 1,
        };
        let sh_bigdata = AugmentBigDataStages {
            augment_id: 1152,
            stages: [
                Some(StageAugmentMetric { stage: 1, rank: 40, tier: "A".into(), sample_count: 140000, win_rate: 0.5198, pick_rate: 0.0131 }),
                Some(StageAugmentMetric { stage: 2, rank: 45, tier: "A".into(), sample_count: 80000, win_rate: 0.5195, pick_rate: 0.0075 }),
                None,
                None,
            ],
            early_pick_share: 1.0,
            best_stage: 1,
        };

        // Round 1 -> favored with high-Elo R1 stats!
        let r1_ac = evaluate_augment_with_tactics(
            &armor_crash,
            None,
            &[],
            None,
            &rules,
            1,
            Some(&ac_bigdata),
            &dd,
        );
        assert_ne!(r1_ac.verdict, "late_trap");
        assert!(r1_ac.context_bonus > 0.0);

        // Round 3 Armor Crash (56.5% -> 51.6%, -4.9% drop!) -> late_trap!
        let r3_ac = evaluate_augment_with_tactics(
            &armor_crash,
            None,
            &[3084],
            None,
            &rules,
            3,
            Some(&ac_bigdata),
            &dd,
        );
        assert_eq!(r3_ac.verdict, "late_trap");
        assert_eq!(r3_ac.verdict_label, "后期慎抓");
        assert!(r3_ac.reason.contains("跌4.9%"));

        // Round 3 Steel Your Heart (absent in high-Elo S3/S4!) -> late_trap!
        let r3_sh = evaluate_augment_with_tactics(
            &steel_heart,
            None,
            &[],
            None,
            &rules,
            3,
            Some(&sh_bigdata),
            &dd,
        );
        assert_eq!(r3_sh.verdict, "late_trap");
        assert!(r3_sh.reason.contains("极少抓取"));
    }

    #[test]
    fn death_audit_and_augment_synergy_recommend_counter_items_from_live_enemy_gear() {
        let mut dd = DDragonCatalog::default();
        dd.champions.insert(27, mk_champ(27, "炼金术士", &["Tank", "Fighter"]));
        dd.champions.insert(36, mk_champ(36, "祖安狂人", &["Tank", "Fighter"]));
        dd.champions.insert(111, mk_champ(111, "深海泰坦", &["Tank", "Support"]));
        dd.champions.insert(222, mk_champ(222, "暴走萝莉", &["Marksman"]));
        dd.champions.insert(51, mk_champ(51, "皮城女警", &["Marksman"]));
        dd.champions.insert(16, mk_champ(16, "众星之子", &["Support", "Mage"]));

        // Enemy items: Crit items (IE 3031), Armor items (Thornmail 3075), MR items (FoN 4401), Heartsteel (3084)
        dd.items.insert(3031, ItemMeta { id: 3031, name: "无尽之刃".into(), gold_total: 3500, ad: 70.0, crit: 0.25, ..Default::default() });
        dd.items.insert(3075, mk_item(3075, "荆棘之甲", 2450, 0.0, 0.0, 150.0, 75.0, 0.0, false, false));
        dd.items.insert(4401, mk_item(4401, "自然之力", 2800, 0.0, 0.0, 400.0, 0.0, 55.0, false, false));
        dd.items.insert(3084, mk_item(3084, "心之钢", 3000, 0.0, 0.0, 900.0, 0.0, 0.0, false, false));
        dd.items.insert(3116, mk_item(3116, "瑞莱的冰晶节杖", 2600, 65.0, 0.0, 400.0, 0.0, 0.0, false, false));

        let players = vec![
            LiveClientPlayerState {
                riot_id: "Me#1".into(), game_name: "Me".into(), tag_line: "1".into(),
                champion_name: "炼金术士".into(), team: "ORDER".into(), level: 10,
                is_dead: true, respawn_timer: 18.0, kills: 2, deaths: 3, assists: 5, creep_score: 40,
                item_ids: vec![3116],
            },
            LiveClientPlayerState {
                riot_id: "E1#1".into(), game_name: "E1".into(), tag_line: "1".into(),
                champion_name: "祖安狂人".into(), team: "CHAOS".into(), level: 11,
                is_dead: false, respawn_timer: 0.0, kills: 3, deaths: 1, assists: 4, creep_score: 50,
                item_ids: vec![3084, 4401],
            },
            LiveClientPlayerState {
                riot_id: "E2#1".into(), game_name: "E2".into(), tag_line: "1".into(),
                champion_name: "暴走萝莉".into(), team: "CHAOS".into(), level: 11,
                is_dead: false, respawn_timer: 0.0, kills: 6, deaths: 1, assists: 3, creep_score: 60,
                item_ids: vec![3031],
            },
            LiveClientPlayerState {
                riot_id: "E3#1".into(), game_name: "E3".into(), tag_line: "1".into(),
                champion_name: "皮城女警".into(), team: "CHAOS".into(), level: 11,
                is_dead: false, respawn_timer: 0.0, kills: 4, deaths: 2, assists: 5, creep_score: 55,
                item_ids: vec![3031],
            },
            LiveClientPlayerState {
                riot_id: "E4#1".into(), game_name: "E4".into(), tag_line: "1".into(),
                champion_name: "众星之子".into(), team: "CHAOS".into(), level: 10,
                is_dead: false, respawn_timer: 0.0, kills: 0, deaths: 2, assists: 11, creep_score: 10,
                item_ids: vec![],
            },
        ];

        let tactics = analyze_live_team_tactics(&players, "Me#1", 27, "炼金术士", &[3116], &dd)
            .expect("live tactics");
        assert_eq!(tactics.enemy_crit_count, 2);
        assert_eq!(tactics.enemy_sustain_count, 2);
        assert_eq!(tactics.enemy_stacked_mr, 1);
        assert!(tactics.threat_tags.iter().any(|t| t.contains("暴击")));

        let mut hex = HexDataSnapshot::default();
        hex.catalog.insert(
            1022,
            AugmentCatalogItem {
                id: 1022,
                name: "歌利亚巨人".into(),
                name_en: "Goliath".into(),
                level: "kPrismatic".into(),
                level_zh: "棱彩".into(),
                tooltip: "变大并获得额外最大生命值".into(),
                icon_url: String::new(),
                small_icon_url: String::new(),
            },
        );

        let advs = compute_build_advisories_with_audit(
            Some(&tactics),
            &[3116],
            &[1022],
            &default_special_build_rules(),
            &hex,
            &dd,
            450.0,
            true,
        );
        // Must surface augment synergy for 歌利亚巨人 AND death-audit counter-builds (anti-crit Randuin + GW)
        assert!(advs.iter().any(|a| a.kind == "augment_synergy" && a.title.contains("歌利亚")));
        assert!(advs.iter().any(|a| a.id == "def:crit" && a.trigger_source == "death_audit" && a.item_ids.contains(&3143)));
        assert!(advs.iter().any(|a| a.kind == "grievous" && a.trigger_source == "death_audit"));
    }

    #[test]
    fn destiny_weapon_recommends_exact_role_first_items_and_locks_after_legendary() {
        assert_eq!(
            destiny_weapon_plan(KiwiArchetype::Marksman, DamageProfile::Ad, 0).1,
            vec![3153]
        );
        assert_eq!(
            destiny_weapon_plan(KiwiArchetype::Bruiser, DamageProfile::Ad, 0).1,
            vec![2517, 6695]
        );
        assert_eq!(
            destiny_weapon_plan(KiwiArchetype::Assassin, DamageProfile::Ad, 2).1,
            vec![6695, 2517]
        );
        assert_eq!(
            destiny_weapon_plan(KiwiArchetype::PokeMage, DamageProfile::Ap, 0).1,
            vec![4646]
        );
        assert_eq!(
            destiny_weapon_plan(KiwiArchetype::Tank, DamageProfile::Tank, 0).1,
            vec![3084]
        );
        assert_eq!(
            destiny_weapon_plan(KiwiArchetype::Enchanter, DamageProfile::Ap, 0).1,
            vec![6621]
        );

        let dd = sample_ddragon();
        let hex = HexDataSnapshot::default();
        let tactics = LiveTeamTactics {
            ally_summary: String::new(),
            enemy_summary: String::new(),
            enemy_damage_hint: String::new(),
            self_archetype: KiwiArchetype::Marksman,
            self_damage_profile: DamageProfile::Ad,
            self_archetype_label: String::new(),
            enemy_tanks: 0,
            enemy_bruisers: 0,
            enemy_squishies: 0,
            enemy_poke: 0,
            enemy_enchanters: 0,
            enemy_ap_count: 0,
            enemy_ad_count: 0,
            enemy_stacked_armor: 0,
            enemy_stacked_mr: 0,
            ally_frontline_count: 0,
            enemy_sustain_count: 0,
            enemy_hp_stackers: 0,
            enemy_shield_count: 0,
            enemy_crit_count: 0,
            enemy_cc_count: 0,
            enemy_armor_names: Vec::new(),
            enemy_mr_names: Vec::new(),
            enemy_sustain_names: Vec::new(),
            enemy_shield_names: Vec::new(),
            enemy_crit_names: Vec::new(),
            threat_tags: Vec::new(),
        };
        // Before buying any legendary item -> pinned first, unsatisfied, recommends 3153 BotRK
        let before = compute_build_advisories_with_audit(
            Some(&tactics),
            &[3006], // boots only
            &[AUGMENT_DESTINY_WEAPON_ID],
            &[],
            &hex,
            &dd,
            120.0,
            false,
        );
        assert_eq!(before[0].kind, "destiny_weapon");
        assert_eq!(before[0].item_ids, vec![3153]);
        assert!(before[0].priority_before_core);
        assert!(!before[0].satisfied);

        // After buying first legendary -> marks locked / satisfied
        let after = compute_build_advisories_with_audit(
            Some(&tactics),
            &[3006, 3031],
            &[AUGMENT_DESTINY_WEAPON_ID],
            &[],
            &hex,
            &dd,
            300.0,
            false,
        );
        assert_eq!(after[0].kind, "destiny_weapon");
        assert!(after[0].satisfied);
        assert!(!after[0].priority_before_core);
    }

    #[test]
    fn verified_1624_upgrade_quest_and_conversion_augments_emit_exact_advisories() {
        let dd = sample_ddragon();
        let hex = HexDataSnapshot::default();
        let tactics = LiveTeamTactics {
            ally_summary: String::new(),
            enemy_summary: String::new(),
            enemy_damage_hint: String::new(),
            self_archetype: KiwiArchetype::PokeMage,
            self_damage_profile: DamageProfile::Ap,
            self_archetype_label: String::new(),
            enemy_tanks: 0,
            enemy_bruisers: 0,
            enemy_squishies: 0,
            enemy_poke: 0,
            enemy_enchanters: 0,
            enemy_ap_count: 0,
            enemy_ad_count: 0,
            enemy_stacked_armor: 0,
            enemy_stacked_mr: 0,
            ally_frontline_count: 0,
            enemy_sustain_count: 0,
            enemy_hp_stackers: 0,
            enemy_shield_count: 0,
            enemy_crit_count: 0,
            enemy_cc_count: 0,
            enemy_armor_names: Vec::new(),
            enemy_mr_names: Vec::new(),
            enemy_sustain_names: Vec::new(),
            enemy_shield_names: Vec::new(),
            enemy_crit_names: Vec::new(),
            threat_tags: Vec::new(),
        };

        let advs = compute_build_advisories_with_audit(
            Some(&tactics),
            &[],
            &[3150, 1156, 1205, 3018],
            &[],
            &hex,
            &dd,
            240.0,
            false,
        );
        assert!(advs.iter().any(|a| a.id == "aug:upg_stormsurge" && a.item_ids == vec![4646]));
        assert!(advs.iter().any(|a| a.id == "aug:quest_wooglet" && a.item_ids == vec![3089, 3157] && !a.satisfied));
        assert!(advs.iter().any(|a| a.id == "aug:conv_ad_to_ap" && a.item_ids == vec![3004, 3161]));
        assert!(advs.iter().any(|a| a.id == "aug:conv_as_to_critdmg" && a.item_ids.contains(&3031)));
    }

    #[test]
    fn p0_regressions_destiny_sort_ad_poke_3058_and_multi_item_quests() {
        let dd = sample_ddragon();
        let mut hex = HexDataSnapshot::default();
        hex.catalog.insert(
            3058,
            crate::sources::hex101::AugmentCatalogItem {
                id: 3058,
                name: "嗡嗡怪兽".into(),
                name_en: "Bzz".into(),
                level: "kPrismatic".into(),
                level_zh: "棱彩".into(),
                tooltip: "攻击附带魔法伤害".into(),
                icon_url: String::new(),
                small_icon_url: String::new(),
            },
        );
        let ad_poke = LiveTeamTactics {
            ally_summary: String::new(),
            enemy_summary: String::new(),
            enemy_damage_hint: String::new(),
            self_archetype: KiwiArchetype::PokeMage,
            self_damage_profile: DamageProfile::Ad,
            self_archetype_label: String::new(),
            enemy_tanks: 0,
            enemy_bruisers: 0,
            enemy_squishies: 0,
            enemy_poke: 0,
            enemy_enchanters: 0,
            enemy_ap_count: 0,
            enemy_ad_count: 0,
            enemy_stacked_armor: 0,
            enemy_stacked_mr: 0,
            ally_frontline_count: 0,
            enemy_sustain_count: 0,
            enemy_hp_stackers: 0,
            enemy_shield_count: 0,
            enemy_crit_count: 0,
            enemy_cc_count: 0,
            enemy_armor_names: Vec::new(),
            enemy_mr_names: Vec::new(),
            enemy_sustain_names: Vec::new(),
            enemy_shield_names: Vec::new(),
            enemy_crit_names: Vec::new(),
            threat_tags: Vec::new(),
        };

        let advs = compute_build_advisories_with_audit(
            Some(&ad_poke),
            &[],
            &[3150, 3081, 3058],
            &default_special_build_rules(),
            &hex,
            &dd,
            120.0,
            false,
        );
        assert_eq!(advs[0].kind, "destiny_weapon", "destiny_weapon must remain rank 0");
        assert!(!advs[0].item_ids.contains(&4646), "AD PokeMage must not recommend AP Stormsurge");
        assert!(advs[0].item_ids.contains(&2517), "AD PokeMage should recommend AD Destiny Weapon");
        assert!(advs.iter().any(|a| a.id == "aug:conv_ad_to_as"), "3058 must not be swallowed by special_rules");

        let one_hydra = compute_build_advisories_with_audit(
            Some(&ad_poke),
            &[3074],
            &[2141],
            &[],
            &hex,
            &dd,
            200.0,
            false,
        );
        assert!(!one_hydra[0].satisfied, "1 hydra must not satisfy Ultimate Hydra quest");

        let all_hydras = compute_build_advisories_with_audit(
            Some(&ad_poke),
            &[3748, 3074, 6698],
            &[2141],
            &[],
            &hex,
            &dd,
            400.0,
            false,
        );
        assert!(all_hydras[0].satisfied, "all 3 hydras should satisfy Ultimate Hydra quest");

        let wooglet_done = compute_build_advisories_with_audit(
            Some(&ad_poke),
            &[3090],
            &[1156],
            &[],
            &hex,
            &dd,
            400.0,
            false,
        );
        assert!(wooglet_done[0].satisfied, "finished Wooglet 3090 must remain satisfied");
    }

    #[test]
    fn eureka_icathia_blossoming_and_pivoted_archetype_align_advisories() {
        let mut dd = DDragonCatalog::default();
        dd.items.insert(
            223069,
            ItemMeta {
                id: 223069,
                name: "虚空献祭".into(),
                gold_total: 3000,
                hp: 600.0,
                ..Default::default()
            },
        );
        let mut hex = HexDataSnapshot::default();
        hex.catalog.insert(
            1030,
            AugmentCatalogItem {
                id: 1030,
                name: "尤里卡".into(),
                name_en: "Eureka".into(),
                level: "kPrismatic".into(),
                level_zh: "棱彩".into(),
                tooltip: "获得相当于法术强度的技能急速。".into(),
                icon_url: String::new(),
                small_icon_url: String::new(),
            },
        );
        hex.catalog.insert(
            1048,
            AugmentCatalogItem {
                id: 1048,
                name: "珠光护手".into(),
                name_en: "Jeweled Gauntlet".into(),
                level: "kPrismatic".into(),
                level_zh: "棱彩".into(),
                tooltip: "你的技能可以造成暴击。".into(),
                icon_url: String::new(),
                small_icon_url: String::new(),
            },
        );

        // 1. Eureka (1030) recommends high-AP items (Deathcap/Shadowflame/Blackfire), NOT Rylai's (3116)
        let adv_eureka = compute_build_advisories_with_audit(
            None,
            &[],
            &[1030],
            &[],
            &hex,
            &dd,
            60.0,
            false,
        );
        let eureka = adv_eureka
            .iter()
            .find(|a| a.id == "aug:ap_to_haste")
            .expect("eureka advisory");
        assert!(eureka.item_ids.contains(&3089));
        assert!(!eureka.item_ids.contains(&3116));

        // 2. Fall of Icathia (1361) stays unsatisfied with only Sunfire (3068), satisfied with Void Immolation (223069)
        let adv_icathia_partial = compute_build_advisories_with_audit(
            None,
            &[3068],
            &[1361],
            &[],
            &hex,
            &dd,
            200.0,
            false,
        );
        let ic_partial = adv_icathia_partial
            .iter()
            .find(|a| a.id == "aug:quest_icathia")
            .expect("icathia partial");
        assert!(!ic_partial.satisfied && ic_partial.priority_before_core);
        let adv_icathia_done = compute_build_advisories_with_audit(
            None,
            &[223069],
            &[1361],
            &[],
            &hex,
            &dd,
            400.0,
            false,
        );
        let ic_done = adv_icathia_done
            .iter()
            .find(|a| a.id == "aug:quest_icathia")
            .expect("icathia done");
        assert!(ic_done.satisfied && !ic_done.priority_before_core);

        // 3. Upgrade: Sword of Blossoming Dawn (1379) recommends 4011 with priority_before_core
        let adv_blossom = compute_build_advisories_with_audit(
            None,
            &[],
            &[1379],
            &[],
            &hex,
            &dd,
            60.0,
            false,
        );
        let bl = adv_blossom
            .iter()
            .find(|a| a.id == "aug:upg_blossoming")
            .expect("blossom advisory");
        assert_eq!(bl.item_ids, vec![4011]);
        assert!(bl.priority_before_core);

        // 4. Pivoted AP Malphite (Tank -> AP via Jeweled Gauntlet) aligns tactics to AP so spell_crit suggests Shadowflame (4645), not LDR (3036)
        let mut malph_tactics = LiveTeamTactics {
            ally_summary: String::new(),
            enemy_summary: String::new(),
            enemy_damage_hint: String::new(),
            self_archetype: KiwiArchetype::Tank,
            self_damage_profile: DamageProfile::Tank,
            self_archetype_label: "熔岩巨兽·坦克前排".to_string(),
            enemy_tanks: 0,
            enemy_bruisers: 0,
            enemy_squishies: 0,
            enemy_poke: 0,
            enemy_enchanters: 0,
            enemy_ap_count: 0,
            enemy_ad_count: 0,
            enemy_stacked_armor: 0,
            enemy_stacked_mr: 0,
            ally_frontline_count: 0,
            enemy_sustain_count: 0,
            enemy_hp_stackers: 0,
            enemy_shield_count: 0,
            enemy_crit_count: 0,
            enemy_cc_count: 0,
            enemy_armor_names: Vec::new(),
            enemy_mr_names: Vec::new(),
            enemy_sustain_names: Vec::new(),
            enemy_shield_names: Vec::new(),
            enemy_crit_names: Vec::new(),
            threat_tags: Vec::new(),
        };
        apply_pivoted_archetype_to_tactics(&mut malph_tactics, "ap", Some("法术流"), &[3118, 4645], &dd);
        assert_eq!(malph_tactics.self_damage_profile, DamageProfile::Ap);
        assert_eq!(malph_tactics.self_archetype_label, "熔岩巨兽·法术流");
        let adv_jg = compute_build_advisories_with_audit(
            Some(&malph_tactics),
            &[],
            &[1048],
            &[],
            &hex,
            &dd,
            60.0,
            false,
        );
        let jg = adv_jg
            .iter()
            .find(|a| a.id == "aug:spell_crit")
            .expect("spell_crit advisory");
        assert!(jg.item_ids.contains(&4645));
        assert!(!jg.item_ids.contains(&3036));

        // 5. Stat-conversion augments lock true outgoing damage profile even after buying converted items
        let mut conv_tactics = malph_tactics.clone();
        conv_tactics.self_damage_profile = DamageProfile::Ad;
        apply_stat_conversion_augments_to_tactics(&mut conv_tactics, &[1205]);
        assert_eq!(conv_tactics.self_damage_profile, DamageProfile::Ap);
        apply_stat_conversion_augments_to_tactics(&mut conv_tactics, &[1206]);
        assert_eq!(conv_tactics.self_damage_profile, DamageProfile::Ad);

        // 6. AP Bruiser & AP/Hybrid On-Hit preserve AP/Hybrid damage profiles instead of forcing Ad
        dd.items.insert(
            4633,
            ItemMeta {
                id: 4633,
                name: "峡谷制造者".into(),
                gold_total: 3100,
                ap: 70.0,
                hp: 350.0,
                ..Default::default()
            },
        );
        dd.items.insert(
            3115,
            ItemMeta {
                id: 3115,
                name: "纳什之牙".into(),
                gold_total: 2900,
                ap: 80.0,
                ..Default::default()
            },
        );
        dd.items.insert(
            3124,
            ItemMeta {
                id: 3124,
                name: "鬼索的狂暴之刃".into(),
                gold_total: 3000,
                ap: 30.0,
                ad: 30.0,
                ..Default::default()
            },
        );
        let mut ap_bruiser = malph_tactics.clone();
        ap_bruiser.self_damage_profile = DamageProfile::Ap;
        apply_pivoted_archetype_to_tactics(&mut ap_bruiser, "bruiser", Some("战士流"), &[4633], &dd);
        assert_eq!(ap_bruiser.self_archetype, KiwiArchetype::Bruiser);
        assert_eq!(ap_bruiser.self_damage_profile, DamageProfile::Ap);

        let mut ap_onhit = malph_tactics.clone();
        ap_onhit.self_damage_profile = DamageProfile::Ap;
        apply_pivoted_archetype_to_tactics(&mut ap_onhit, "on_hit", Some("特效流"), &[3115, 3124], &dd);
        assert_eq!(ap_onhit.self_archetype, KiwiArchetype::Marksman);
        assert_eq!(ap_onhit.self_damage_profile, DamageProfile::Hybrid);
    }

    #[test]
    fn seraphine_defaults_to_poke_mage_prior_and_live_override_helper_matches() {
        let dd = DDragonCatalog::default();
        let (sera, _, _) = classify_live_player(147, "萨勒芬妮", &[], &dd);
        assert_eq!(sera.archetype, KiwiArchetype::PokeMage);
        assert_eq!(sera.damage_profile, DamageProfile::Ap);
        let (jayce, _, _) = classify_live_player(126, "杰斯", &[], &dd);
        assert_eq!(jayce.archetype, KiwiArchetype::PokeMage);
        assert_eq!(jayce.damage_profile, DamageProfile::Ad);
        assert!(!is_live_item_overridden_label(&format!("萨勒芬妮·{}", sera.build_note)));
        assert!(is_live_item_overridden_label("卡特琳娜·转肉坦"));
        assert!(is_live_item_overridden_label("墨菲特·AP爆发(刺)"));
        assert!(!is_live_item_overridden_label("卡尔玛·软辅功能"));
    }

    #[test]
    fn terminus_role_gate_blocks_pure_ap_and_group_filter_mutes_selected_rules() {
        let rules = default_special_build_rules();
        let terminus_rule = rules
            .iter()
            .find(|r| r.id == "onhit_magic_terminus")
            .expect("onhit_magic_terminus rule exists");

        let make_tactics = |arch: KiwiArchetype, prof: DamageProfile| LiveTeamTactics {
            ally_summary: String::new(),
            enemy_summary: String::new(),
            enemy_damage_hint: String::new(),
            self_archetype: arch,
            self_damage_profile: prof,
            self_archetype_label: String::new(),
            enemy_tanks: 0,
            enemy_bruisers: 0,
            enemy_squishies: 0,
            enemy_poke: 0,
            enemy_enchanters: 0,
            enemy_ap_count: 0,
            enemy_ad_count: 0,
            enemy_stacked_armor: 0,
            enemy_stacked_mr: 0,
            ally_frontline_count: 0,
            enemy_sustain_count: 0,
            enemy_hp_stackers: 0,
            enemy_shield_count: 0,
            enemy_crit_count: 0,
            enemy_cc_count: 0,
            enemy_armor_names: Vec::new(),
            enemy_mr_names: Vec::new(),
            enemy_sustain_names: Vec::new(),
            enemy_shield_names: Vec::new(),
            enemy_crit_names: Vec::new(),
            threat_tags: Vec::new(),
        };

        let ap_poke = make_tactics(KiwiArchetype::PokeMage, DamageProfile::Ap);
        let enchanter = make_tactics(KiwiArchetype::Enchanter, DamageProfile::Ap);
        let pure_tank = make_tactics(KiwiArchetype::Tank, DamageProfile::Tank);
        let adc = make_tactics(KiwiArchetype::Marksman, DamageProfile::Ad);
        let bruiser = make_tactics(KiwiArchetype::Bruiser, DamageProfile::Hybrid);

        assert!(!special_rule_fits_tactics(terminus_rule, Some(&ap_poke)));
        assert!(!special_rule_fits_tactics(terminus_rule, Some(&enchanter)));
        assert!(!special_rule_fits_tactics(terminus_rule, Some(&pure_tank)));
        assert!(special_rule_fits_tactics(terminus_rule, Some(&adc)));
        assert!(special_rule_fits_tactics(terminus_rule, Some(&bruiser)));

        // Group filter & quest progress formatting
        let mut hex = HexDataSnapshot::default();
        hex.catalog.insert(
            1156,
            AugmentCatalogItem {
                id: 1156,
                name: "沃格勒特的巫师帽".to_string(),
                name_en: String::new(),
                level: String::new(),
                level_zh: String::new(),
                tooltip: String::new(),
                icon_url: String::new(),
                small_icon_url: String::new(),
            },
        );
        hex.catalog.insert(
            3049,
            AugmentCatalogItem {
                id: 3049,
                name: "装甲冲击".to_string(),
                name_en: String::new(),
                level: String::new(),
                level_zh: String::new(),
                tooltip: String::new(),
                icon_url: String::new(),
                small_icon_url: String::new(),
            },
        );
        let dd = DDragonCatalog::default();
        let advs = compute_build_advisories_with_audit(
            Some(&ap_poke),
            &[3089, 1031],
            &[1156, 3049],
            &rules,
            &hex,
            &dd,
            240.0,
            false,
        );
        let wooglet = advs.iter().find(|a| a.id == "aug:quest_wooglet").unwrap();
        assert!(wooglet.title.contains("(1/2)"), "got {}", wooglet.title);
        let armor = advs
            .iter()
            .find(|a| a.id == "rule:armor_crash_chain_vest")
            .unwrap();
        assert!(armor.title.contains("(1/2)"), "got {}", armor.title);

        let muted = filter_advisories_by_disabled_groups(
            advs,
            &["mech_armor_crash".to_string()],
        );
        assert!(muted.iter().all(|a| a.id != "rule:armor_crash_chain_vest"));
        assert!(muted.iter().any(|a| a.id == "aug:quest_wooglet"));
        assert_eq!(builtin_tactical_rule_catalog().len(), 8);
    }
}
