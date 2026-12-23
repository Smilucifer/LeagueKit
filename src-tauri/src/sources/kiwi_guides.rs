//! Curated high-Elo KIWI (Hextech ARAM) hero guides + global high-Elo merge + anti-Luden filter.
//!
//! 3-layer precedence for skill order & core builds:
//! 1. Curated high-Elo KIWI consensus (`data/kiwi-guides.json`, compiled into the binary)
//! 2. Global high-Elo `aramkit` stats (`pick_rate >= 5% && sample_count >= 300`, sorted by `win_rate`,
//!    with automatic Anti-Luden demotion unless Luden's beats the best non-Luden build by > 1.5%)
//! 3. 101 fallback (also passed through the Anti-Luden filter; preserves 101 augments/starter/boots/6-item pool)

use crate::sources::aramkit::AramkitHeroHighElo;
use crate::sources::ddragon::DDragonCatalog;
use crate::sources::hex101::{
    HeroKiwiGuideSummary, HexAugmentCombo, HexBuildArchetype, HexBuildItemRow, HexHeroAugmentPick,
    HexHeroBuildDetail, HexSkillPlan, HexSummonerPair,
};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

const RAW_GUIDES_JSON: &str = include_str!("../../data/kiwi-guides.json");

/// Luden's Companion / 卢登的回声 (base ID 6655) — notorious ARAM/KIWI pick-rate trap for most mages.
pub const ITEM_LUDEN_COMPANION: u32 = 6655;
/// Luden's must beat the best non-Luden build by strictly more than +1.5% win rate to stay #1
/// (keeps genuine single-target burst outliers like Xerath/Nidalee/LeBlanc/Zoe while clearing 30+ traps).
const LUDEN_KEEP_WINRATE_MARGIN: f64 = 0.015;
/// Minimum sample count & pick rate for high-Elo skill orders so 0.x% noise never ranks #1.
const MIN_SKILL_SAMPLES: u64 = 300;
const MIN_SKILL_PICK_RATE: f64 = 0.05;
/// Minimum sample count for high-Elo build profiles.
const MIN_BUILD_SAMPLES: u64 = 300;
/// Single source of truth for dual-augment synergy combo gating & Empirical-Bayes shrinkage.
pub const MIN_COMBO_SAMPLES: u64 = 100;
pub const MIN_COMBO_SHRUNK_WR: f64 = 0.555;
pub const STRONG_COMBO_SHRUNK_WR: f64 = 0.58;
const COMBO_SHRINK_PRIOR_N: f64 = 120.0;

/// Empirical-Bayes shrunk win rate toward 50% baseline so 55-game 74% outliers never outrank
/// 3,000-game 60% proven synergies.
pub fn shrunk_combo_win_rate(win_rate: f64, sample_count: u64) -> f64 {
    let n = sample_count as f64;
    (win_rate * n + 0.50 * COMBO_SHRINK_PRIOR_N) / (n + COMBO_SHRINK_PRIOR_N)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuratedHeroGuide {
    #[serde(default)]
    pub champion_name: String,
    #[serde(default)]
    pub skill_order: Vec<String>,
    #[serde(default)]
    pub skill_reason: Option<String>,
    #[serde(default)]
    pub play_tip: Option<String>,
    #[serde(default)]
    pub avoid_tip: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GuidesFile {
    #[serde(default)]
    guides: HashMap<String, CuratedHeroGuide>,
}

fn guides_map() -> &'static HashMap<i64, CuratedHeroGuide> {
    static MAP: OnceLock<HashMap<i64, CuratedHeroGuide>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut out = HashMap::new();
        if let Ok(parsed) = serde_json::from_str::<GuidesFile>(RAW_GUIDES_JSON) {
            for (k, v) in parsed.guides {
                if let Ok(id) = k.parse::<i64>() {
                    out.insert(id, v);
                }
            }
        }
        out
    })
}

pub fn curated_guide_for(champion_id: i64) -> Option<&'static CuratedHeroGuide> {
    guides_map().get(&champion_id)
}

/// Format `["E", "Q", "W"]` -> `"主E副Q"`.
pub fn format_skill_main_label(order: &[String]) -> String {
    match (order.first(), order.get(1)) {
        (Some(first), Some(second)) if !first.is_empty() && !second.is_empty() => {
            format!("主{}副{}", first.trim(), second.trim())
        }
        (Some(first), _) if !first.is_empty() => format!("主{}", first.trim()),
        _ => String::new(),
    }
}

fn row_has_luden(row: &HexBuildItemRow) -> bool {
    row.item_ids
        .iter()
        .any(|&id| id % 10000 == ITEM_LUDEN_COMPANION)
}

/// Reorder build rows by win_rate descending while demoting Luden's Companion (6655) unless
/// Luden's beats the best non-Luden build by strictly more than `LUDEN_KEEP_WINRATE_MARGIN`.
/// Returns `true` if Luden's was demoted or moved behind a non-Luden build.
pub fn apply_anti_luden_reorder(rows: &mut Vec<HexBuildItemRow>) -> bool {
    if rows.is_empty() {
        return false;
    }
    let original_top_had_luden = row_has_luden(&rows[0]);

    let mut non_luden: Vec<HexBuildItemRow> = Vec::new();
    let mut with_luden: Vec<HexBuildItemRow> = Vec::new();
    for r in rows.drain(..) {
        if row_has_luden(&r) {
            with_luden.push(r);
        } else {
            non_luden.push(r);
        }
    }

    let cmp_wr = |a: &HexBuildItemRow, b: &HexBuildItemRow| {
        b.win_rate
            .unwrap_or(0.0)
            .total_cmp(&a.win_rate.unwrap_or(0.0))
            .then_with(|| {
                b.pick_rate
                    .unwrap_or(0.0)
                    .total_cmp(&a.pick_rate.unwrap_or(0.0))
            })
    };
    non_luden.sort_by(cmp_wr);
    with_luden.sort_by(cmp_wr);

    if non_luden.is_empty() {
        *rows = with_luden;
        return false;
    }
    if with_luden.is_empty() {
        *rows = non_luden;
        return false;
    }

    let best_non_wr = non_luden[0].win_rate.unwrap_or(0.0);
    let best_luden_wr = with_luden[0].win_rate.unwrap_or(0.0);
    let luden_strongly_better = (best_luden_wr > 0.0 && best_non_wr <= 0.0)
        || (best_luden_wr > 0.0
            && best_non_wr > 0.0
            && (best_luden_wr - best_non_wr) > LUDEN_KEEP_WINRATE_MARGIN);

    if luden_strongly_better {
        // Genuine single-target burst outlier (e.g. Xerath, Nidalee, LeBlanc, Zoe)
        let mut combined = with_luden;
        combined.extend(non_luden);
        combined.sort_by(cmp_wr);
        *rows = combined;
        false
    } else {
        // Demote Luden's below non-Luden builds; only flag `luden_filtered = true` if Luden was
        // actually demoted from above at least one non-Luden build (not already dead last).
        let worst_non_wr = non_luden
            .last()
            .and_then(|r| r.win_rate)
            .unwrap_or(0.0);
        let actually_demoted = original_top_had_luden
            || (best_luden_wr > 0.0 && best_luden_wr > worst_non_wr);
        let mut combined = non_luden;
        combined.extend(with_luden);
        *rows = combined;
        actually_demoted
    }
}

fn archetype_label_zh(key: &str) -> String {
    match key.trim().to_ascii_lowercase().as_str() {
        "ap" | "mage" => "法术流".to_string(),
        "crit" => "暴击流".to_string(),
        "on_hit" | "onhit" => "特效流".to_string(),
        "hybrid" => "双修流".to_string(),
        "lethality" | "assassin" => "穿甲流".to_string(),
        "tank" => "纯肉流".to_string(),
        "bruiser" | "fighter" => "战士流".to_string(),
        "utility" | "support" | "enchanter" => "软辅流".to_string(),
        "ad" => "物理流".to_string(),
        other if !other.is_empty() => other.to_string(),
        _ => "常规流".to_string(),
    }
}

const ARCH_BOOT_BASE_IDS: &[u32] = &[
    1001, 2422, 3005, 3006, 3009, 3010, 3013, 3020, 3047, 3111, 3117, 3158,
];
const ARCH_ENCHANTER_CORE_IDS: &[u32] = &[
    6617, // 月石再生器
    2526, // 耳语头环
    6616, // 流水法杖
    3504, // 炽热香炉
    6621, // 黎明核心
    3107, // 救赎
    3222, // 米凯尔的祝福
    6620, // 海力亚的回响
    4005, // 帝国指令
    2065, // 舒瑞娅的战歌
    3109, // 骑士之誓
    3190, // 钢铁烈阳之匣
    4011, // 花晓之剑
];
const ARCH_ON_HIT_CORE_IDS: &[u32] = &[
    3153, // 破败王者之刃
    3124, // 鬼索的狂暴之刃
    3091, // 智慧末刃
    3302, // 界弓
    6672, // 海妖杀手
    3115, // 纳什之牙
];
const ARCH_LETHALITY_CORE_IDS: &[u32] = &[
    3142, // 幽梦之灵
    6696, // 公理圆弧
    3814, // 夜之锋刃
    6701, // 机会
    6697, // 傲慢
    6695, // 巨蛇之牙
    6694, // 赛瑞尔达的怨恨
    3179, // 黯影阔剑
    6698, // 亵渎九头蛇
];

pub(crate) fn arch_matches_any(arch_key: &str, preds: &[&str]) -> bool {
    let k = arch_key.trim().to_ascii_lowercase();
    preds.iter().any(|&p| {
        k == p
            || k.split(['_', '-', ' ', '/'])
                .any(|tok| tok == p)
    })
}

/// Single source of truth for checking whether a completed legendary item aligns with a pivoted archetype.
pub fn item_fits_archetype(item_id: u32, arch_key: &str, ddragon: &DDragonCatalog) -> bool {
    let base = item_id % 10000;
    let meta = ddragon.get_item(item_id);
    let is_enchanter = ARCH_ENCHANTER_CORE_IDS.contains(&base)
        || meta.map(|m| m.heal_shield_power > 0.0).unwrap_or(false);

    if arch_matches_any(arch_key, &["utility", "support", "enchanter"]) {
        return is_enchanter;
    }
    if arch_matches_any(arch_key, &["ap", "mage"]) {
        return !is_enchanter
            && meta
                .map(|m| m.ap >= 40.0 || m.tags.iter().any(|t| t == "SpellDamage"))
                .unwrap_or(false);
    }
    if arch_matches_any(arch_key, &["tank"]) {
        return !is_enchanter
            && meta
                .map(|m| {
                    m.ap == 0.0
                        && m.ad == 0.0
                        && (m.hp >= 250.0 || m.armor >= 35.0 || m.mr >= 35.0)
                })
                .unwrap_or(false);
    }
    if arch_matches_any(arch_key, &["crit"]) {
        return meta
            .map(|m| m.crit >= 0.20 || m.tags.iter().any(|t| t == "CriticalStrike"))
            .unwrap_or(false);
    }
    if arch_matches_any(arch_key, &["on_hit", "onhit"]) {
        return ARCH_ON_HIT_CORE_IDS.contains(&base)
            || meta
                .map(|m| m.tags.iter().any(|t| t == "OnHit" || t == "AttackSpeed"))
                .unwrap_or(false);
    }
    if arch_matches_any(arch_key, &["lethality", "assassin"]) || arch_key.eq_ignore_ascii_case("ad") {
        return ARCH_LETHALITY_CORE_IDS.contains(&base)
            || meta
                .map(|m| {
                    m.ad >= 35.0
                        || m.tags
                            .iter()
                            .any(|t| t == "ArmorPenetration" || t == "Damage")
                })
                .unwrap_or(false);
    }
    if arch_matches_any(arch_key, &["bruiser", "fighter"]) {
        return matches!(base, 6333 | 3156 | 6692)
            || meta.map(|m| m.ad >= 25.0 && m.hp >= 200.0).unwrap_or(false);
    }
    true
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveArchetypeDecision {
    pub key: String,
    pub label: String,
    /// True when dynamically pivoted away from default highest-winrate archetype `build_archetypes[0]`.
    pub switched: bool,
    /// Concise Chinese pivot notice shown in Build HUD when `switched == true`.
    pub notice: Option<String>,
}

/// Verified 16.24 KIWI playstyle-steering augments:
/// `(augment_id, cn_name, short_reason, target_archetype_preds, weight)`
fn augment_archetype_signal(
    aid: u32,
) -> Option<(&'static str, &'static str, &'static [&'static str], f64)> {
    match aid {
        // --- AP / Spell-Damage Committers ---
        1030 => Some(("尤里卡", "法强转急速，优先高法强核心", &["ap", "mage"], 3.5)),
        1156 => Some(("沃格勒特的巫师帽", "任务必合大帽+中娅", &["ap", "mage"], 4.0)),
        1206 => Some(("魔法转物理", "法强转AD，优先高法强核心", &["ap", "mage"], 4.0)),
        3059 => Some(("没法力，没问题", "蓝量转法强，优先法力法强装", &["ap", "mage"], 3.5)),
        3150 => Some(("升级：风暴狂涌", "优先风暴狂涌法术爆发", &["ap", "mage"], 3.5)),
        1045 => Some(("炼狱导管", "技能无限叠灼烧，优先法伤核心", &["ap", "mage"], 3.5)),
        1133 => Some(("魔法飞弹", "技能消耗真伤飞弹，走法术消耗", &["ap", "mage"], 3.0)),
        1390 => Some(("超凡邪恶", "技能命中永久叠法强", &["ap", "mage"], 2.5)),
        1332 => Some(("不祥契约", "损血换高额法强与全能吸血", &["ap", "mage"], 2.5)),
        1097 => Some(("巫师式思考", "高额法强加成", &["ap", "mage"], 1.0)),
        3094 => Some(("巫妖大脑", "法强加成", &["ap", "mage"], 1.0)),
        // Skill-crit: steers enchanter/tank -> AP burst, or ADC -> Crit (ties broken by win rate)
        1048 => Some(("珠光护手", "技能可暴击，优先高爆发核心", &["ap", "mage", "crit"], 3.0)),
        3123 => Some(("珠光手镯", "技能可暴击，优先高爆发核心", &["ap", "mage", "crit"], 2.5)),

        // --- Utility / Enchanter Committers ---
        3149 => Some(("一起抱抱", "奶盾双重施放，软辅收益拉满", &["utility", "support", "enchanter"], 4.0)),
        2104 => Some(("灵魄炸弹", "治疗护盾攒群奶炸弹", &["utility", "support", "enchanter"], 3.5)),
        1379 => Some(("升级：花晓之剑", "优先花晓之剑奶盾核心", &["utility", "support", "enchanter"], 3.5)),
        1141 => Some(("全心为你", "对友军治疗护盾大幅强化", &["utility", "support", "enchanter"], 3.5)),
        1118 => Some(("会心治疗", "治疗与护盾可暴击", &["utility", "support", "enchanter"], 3.0)),
        2004 => Some(("信念者的强化", "奶盾攒虔诚触发处决冲击波", &["utility", "support", "enchanter"], 3.0)),
        1005 => Some(("喂呜喂呜", "低血友军奶盾增幅", &["utility", "support", "enchanter"], 2.5)),
        3163 => Some(("迷人蝴蝶", "奶盾聚蝶反打", &["utility", "support", "enchanter"], 2.5)),
        1037 => Some(("急救用具", "治疗与护盾强度加成", &["utility", "support", "enchanter"], 1.0)),

        // --- Tank Committers ---
        1152 => Some(("钢化你心", "心之钢任务，优先叠血纯肉", &["tank", "bruiser"], 4.0)),
        1361 => Some(("艾卡西亚的陷落", "双献祭合虚空献祭，锁定纯肉", &["tank"], 4.0)),
        1319 => Some(("升级：献祭", "日炎/璀璨回响产金，优先纯肉", &["tank", "bruiser"], 3.5)),
        1353 => Some(("坦克引擎", "参团永久叠生命值，走坦克装", &["tank", "bruiser"], 3.0)),
        1041 => Some(("歌利亚巨人", "巨额生命值加成，优先肉装", &["tank", "bruiser"], 3.0)),
        1375 => Some(("吞噬灵魂", "定身叠生命值，优先前排肉装", &["tank", "bruiser"], 2.5)),
        1001 => Some(("泰坦的坚决", "双抗韧性叠层，走前排抗伤", &["tank", "bruiser"], 2.5)),
        1181 => Some(("重量级打击手", "最大生命值转伤害，优先堆血", &["tank", "bruiser"], 2.5)),
        1324 => Some(("蛋白粉奶昔", "双抗转奶盾强度", &["tank", "utility", "support", "enchanter"], 2.5)),

        // --- Bruiser Committers ---
        2141 => Some(("终极九头蛇", "三九头蛇任务，走战士核心", &["bruiser", "fighter"], 4.0)),
        2140 => Some(("升级：贪欲九头蛇", "优先贪欲九头蛇战士路线", &["bruiser", "fighter"], 3.5)),
        2143 => Some(("升级：焚天", "优先焚天进场战士路线", &["bruiser", "fighter"], 3.5)),
        2157 => Some(("升级：死亡之舞", "优先死亡之舞续航半肉", &["bruiser", "fighter"], 3.0)),
        1134 => Some(("亮出你的剑", "近战高面板与吸血，走战士流", &["bruiser", "fighter", "ad"], 3.0)),

        // --- Crit Committers ---
        1336 => Some(("升级：无尽之刃", "优先堆暴击率吃满无尽升级", &["crit"], 4.0)),
        3018 => Some(("大腕", "攻速转暴击伤害，走暴击核心", &["crit"], 4.0)),
        1320 => Some(("升级：收集者", "优先收集者爆发处决", &["crit", "lethality", "ad"], 3.5)),
        1328 => Some(("暴击律动", "暴击叠攻速，走暴击核心", &["crit"], 3.0)),
        1077 => Some(("灵魂虹吸", "暴击吸血，走暴击核心", &["crit"], 2.5)),
        1080 => Some(("会心防御", "暴击转减伤，堆暴击率", &["crit"], 2.5)),
        1047 => Some(("关键暴击", "暴击几率加成", &["crit"], 1.0)),

        // --- On-Hit Committers ---
        1225 => Some(("双刀流", "普攻追加次级弩箭，拉满攻击特效", &["on_hit", "onhit"], 4.0)),
        3058 => Some(("嗡嗡怪兽", "AD转攻速+魔法特效，走特效流", &["on_hit", "onhit"], 3.5)),
        1036 => Some(("火上浇油", "普攻叠灼烧，优先高攻速特效", &["on_hit", "onhit"], 3.0)),
        2010 => Some(("双发快射", "暴击额外触发攻击特效", &["on_hit", "onhit", "crit"], 3.0)),
        2016 => Some(("注魔", "攻击特效附加暴击魔伤", &["on_hit", "onhit"], 2.5)),
        1081 => Some(("踢踏舞", "高攻速拉扯，优先攻速特效装", &["on_hit", "onhit", "crit"], 2.5)),

        // --- Lethality / AD-Conversion Committers ---
        1205 => Some(("物理转魔法", "额外AD转法强，优先高AD/穿甲装", &["lethality", "ad", "bruiser"], 4.0)),
        3063 => Some(("溺水之赠礼", "额外生命转穿甲", &["lethality", "assassin", "bruiser"], 3.0)),

        // --- Hybrid Committers ---
        1054 => Some(("物法皆修", "普攻叠法强+技能叠AD，走双修", &["hybrid"], 3.5)),
        1129 => Some(("神射法师", "普攻附加100%法强物理伤害", &["ap", "hybrid"], 2.5)),
        _ => None,
    }
}

fn epic_component_fallback_name(base: u32) -> &'static str {
    match base {
        3114 => "禁忌雕像",
        4642 => "班德尔玻璃镜",
        3802 => "遗失的章节",
        3112 => "守护者宝珠",
        3145 => "海克斯科技发电机",
        4630 => "枯萎珠宝",
        2051 => "守护者号角",
        6660 => "巴米的灰烬",
        3076 => "棘刺背心",
        3211 => "幽魂斗篷",
        3082 => "守望者铠甲",
        3044 => "净蚀",
        3077 => "提亚马特",
        2021 => "掘道钻头",
        3086 => "狂热",
        6670 => "正午箭袋",
        3134 => "锯齿短匕",
        2020 => "残暴之力",
        _ => "关键装备",
    }
}

/// Single source of truth for selecting the active build archetype in-game.
///
/// Jointly scores the player's actual `owned_item_ids` AND `picked_augments`:
/// - Picking a playstyle-defining augment (e.g. 尤里卡 on Karma -> AP, 双刀流 on Kai'Sa -> On-Hit,
///   珠光护手 on Malphite -> AP) immediately switches the active archetype and emits a clear
///   Chinese pivot notice.
/// - Actual completed items carry higher weight (+7.0 exclusive core) so real gold spend can
///   always confirm or override an earlier augment choice (and undoing in fountain reverts).
/// - With no decisive augment or item signal, always defaults to `build.build_archetypes[0]`
///   (highest high-Elo win-rate archetype; never hijacked by static `DamageProfile::Ap` priors).
pub fn resolve_active_archetype(
    build: &HexHeroBuildDetail,
    owned_item_ids: &[u32],
    picked_augments: &[u32],
    ddragon: &DDragonCatalog,
) -> Option<ActiveArchetypeDecision> {
    let archs = &build.build_archetypes;
    if archs.is_empty() {
        return None;
    }
    if archs.len() == 1 {
        return Some(ActiveArchetypeDecision {
            key: archs[0].key.clone(),
            label: archs[0].label.clone(),
            switched: false,
            notice: None,
        });
    }

    // Map each base item ID appearing in archetype core rows to how many archetypes reference it.
    let mut arch_core_sets: Vec<HashSet<u32>> = Vec::with_capacity(archs.len());
    let mut item_arch_freq: HashMap<u32, usize> = HashMap::new();
    for arch in archs {
        let mut set = HashSet::new();
        for row in &arch.core {
            for &iid in &row.item_ids {
                if iid > 0 {
                    set.insert(iid % 10000);
                }
            }
        }
        for &base in &set {
            *item_arch_freq.entry(base).or_insert(0) += 1;
        }
        arch_core_sets.push(set);
    }

    let mut item_scores = vec![0.0_f64; archs.len()];
    let mut top_item_reason: Vec<Option<(f64, String)>> = vec![None; archs.len()];

    let mut completed_ap_dmg = 0usize;
    let mut completed_ad_off = 0usize;

    for &raw_id in owned_item_ids {
        if raw_id == 0 {
            continue;
        }
        let base = raw_id % 10000;
        let meta = ddragon.get_item(raw_id);
        let is_boot = ARCH_BOOT_BASE_IDS.contains(&base)
            || meta
                .map(|m| m.tags.iter().any(|t| t == "Boots"))
                .unwrap_or(false);
        if is_boot {
            continue;
        }
        if meta.map(|m| m.gold_total > 0 && m.gold_total < 500).unwrap_or(false) {
            continue;
        }

        let is_known_completed = ARCH_ENCHANTER_CORE_IDS.contains(&base)
            || ARCH_ON_HIT_CORE_IDS.contains(&base)
            || ARCH_LETHALITY_CORE_IDS.contains(&base)
            || item_arch_freq.contains_key(&base);
        let is_completed = meta
            .map(|m| m.gold_total >= 2200)
            .unwrap_or(is_known_completed);

        let item_label = meta
            .map(|m| m.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| epic_component_fallback_name(base).to_string());
        let mut delta_per_arch = vec![0.0_f64; archs.len()];
        let add_delta = |deltas: &mut [f64], preds: &[&str], delta: f64| {
            for (idx, arch) in archs.iter().enumerate() {
                if arch_matches_any(&arch.key, preds) {
                    deltas[idx] += delta;
                }
            }
        };

        if is_completed {
            // Signal 1: Direct core-route overlap (exclusive core items carry strongest weight)
            if let Some(&freq) = item_arch_freq.get(&base) {
                let w = if freq == 1 { 4.0 } else { 1.0 };
                for (idx, set) in arch_core_sets.iter().enumerate() {
                    if set.contains(&base) {
                        delta_per_arch[idx] += w;
                    }
                }
            }

            // Signal 2: DDragon stat / role signature for completed legendaries
            let is_enchanter = ARCH_ENCHANTER_CORE_IDS.contains(&base)
                || meta.map(|m| m.heal_shield_power > 0.0).unwrap_or(false);
            if is_enchanter {
                add_delta(&mut delta_per_arch, &["utility", "support", "enchanter"], 3.0);
            } else {
                if ARCH_ON_HIT_CORE_IDS.contains(&base) {
                    add_delta(&mut delta_per_arch, &["on_hit", "onhit"], 3.0);
                }

                if let Some(m) = meta {
                    let mut hit_ad_sub = false;
                    if m.ap >= 50.0 {
                        completed_ap_dmg += 1;
                        if m.hp >= 300.0 {
                            add_delta(&mut delta_per_arch, &["ap", "mage"], 2.5);
                            add_delta(&mut delta_per_arch, &["bruiser", "fighter"], 1.0);
                        } else {
                            add_delta(&mut delta_per_arch, &["ap", "mage"], 3.0);
                        }
                    }
                    if m.ap == 0.0
                        && m.ad == 0.0
                        && (m.hp >= 300.0 || m.armor >= 40.0 || m.mr >= 40.0)
                    {
                        add_delta(&mut delta_per_arch, &["tank"], 3.0);
                    }
                    if (m.ad >= 25.0 && m.hp >= 200.0) || matches!(base, 6333 | 3156 | 6692) {
                        hit_ad_sub = true;
                        add_delta(&mut delta_per_arch, &["bruiser", "fighter"], 3.0);
                        add_delta(&mut delta_per_arch, &["ad"], 1.0);
                    }
                    if m.crit >= 0.20 {
                        hit_ad_sub = true;
                        add_delta(&mut delta_per_arch, &["crit"], 3.0);
                        add_delta(&mut delta_per_arch, &["ad"], 1.5);
                    }
                    if ARCH_LETHALITY_CORE_IDS.contains(&base)
                        || (!matches!(base, 6333 | 3156 | 6692)
                            && m.ad >= 40.0
                            && m.crit == 0.0
                            && m.hp == 0.0
                            && m.attack_speed == 0.0)
                    {
                        hit_ad_sub = true;
                        add_delta(&mut delta_per_arch, &["lethality", "assassin"], 3.0);
                        add_delta(&mut delta_per_arch, &["ad"], 1.5);
                    }
                    if m.ad >= 35.0 && m.hp < 200.0 {
                        completed_ad_off += 1;
                        if !hit_ad_sub {
                            add_delta(&mut delta_per_arch, &["ad"], 2.0);
                        }
                    }
                } else if ARCH_LETHALITY_CORE_IDS.contains(&base) {
                    completed_ad_off += 1;
                    add_delta(&mut delta_per_arch, &["lethality", "assassin"], 3.0);
                    add_delta(&mut delta_per_arch, &["ad"], 1.5);
                }
            }
        } else {
            // Signal 3: Unmistakable epic components (avoids shared items like Amp Tome / Fiendish Codex / Kindlegem)
            match base {
                3114 | 4642 => add_delta(&mut delta_per_arch, &["utility", "support", "enchanter"], 1.5),
                3802 | 3112 | 3145 | 4630 => add_delta(&mut delta_per_arch, &["ap", "mage"], 1.5),
                2051 | 6660 | 3076 | 3211 | 3082 => add_delta(&mut delta_per_arch, &["tank"], 1.5),
                3044 | 3077 | 2021 => add_delta(&mut delta_per_arch, &["bruiser", "fighter"], 1.5),
                3086 | 6670 => add_delta(&mut delta_per_arch, &["crit"], 1.5),
                3134 | 2020 => add_delta(&mut delta_per_arch, &["lethality", "assassin"], 1.5),
                _ => {}
            }
        }

        for (idx, &d) in delta_per_arch.iter().enumerate() {
            if d > 0.0 {
                item_scores[idx] += d;
                let replace = top_item_reason[idx]
                    .as_ref()
                    .map(|(w, _)| d > *w)
                    .unwrap_or(true);
                if replace {
                    top_item_reason[idx] = Some((d, item_label.clone()));
                }
            }
        }
    }

    if completed_ap_dmg >= 1 && completed_ad_off >= 1 {
        for (idx, arch) in archs.iter().enumerate() {
            if arch_matches_any(&arch.key, &["hybrid"]) {
                item_scores[idx] += 4.5;
                if top_item_reason[idx].is_none() {
                    top_item_reason[idx] = Some((4.5, "双修成装".to_string()));
                }
            }
        }
    }

    // Score picked augments (deduplicated so duplicate entries never double-count)
    let mut aug_scores = vec![0.0_f64; archs.len()];
    let mut top_aug_reason: Vec<Option<(f64, &'static str, &'static str)>> = vec![None; archs.len()];
    let mut seen_augs = HashSet::new();
    for &aid in picked_augments {
        if !seen_augs.insert(aid) {
            continue;
        }
        if let Some((aug_name, reason, preds, w)) = augment_archetype_signal(aid) {
            for (idx, arch) in archs.iter().enumerate() {
                if arch_matches_any(&arch.key, preds) {
                    aug_scores[idx] += w;
                    let replace = top_aug_reason[idx]
                        .as_ref()
                        .map(|(prev_w, _, _)| w > *prev_w)
                        .unwrap_or(true);
                    if replace {
                        top_aug_reason[idx] = Some((w, aug_name, reason));
                    }
                }
            }
        }
    }

    // Jointly combine item + augment scores (ties preserve `archs` order = higher win rate)
    let mut best_idx = 0usize;
    let mut best_total = item_scores[0] + aug_scores[0];
    for idx in 1..archs.len() {
        let total = item_scores[idx] + aug_scores[idx];
        if total > best_total + 1e-6 {
            best_total = total;
            best_idx = idx;
        }
    }

    if best_idx == 0 || best_total < 1.5 {
        return Some(ActiveArchetypeDecision {
            key: archs[0].key.clone(),
            label: archs[0].label.clone(),
            switched: false,
            notice: None,
        });
    }

    let chosen = &archs[best_idx];
    let label = &chosen.label;
    let notice = match (top_aug_reason[best_idx], top_item_reason[best_idx].as_ref()) {
        (Some((_, aug_name, _)), Some((_, item_name))) => {
            Some(format!("随「{aug_name}」与「{item_name}」锁定{label}"))
        }
        (Some((_, aug_name, reason)), None) => {
            Some(format!("随「{aug_name}」切{label} · {reason}"))
        }
        (None, Some((_, item_name))) => {
            Some(format!("随已购「{item_name}」切{label} · 核心与目标已同步"))
        }
        (None, None) => Some(format!("已自动切换{label}")),
    };

    Some(ActiveArchetypeDecision {
        key: chosen.key.clone(),
        label: chosen.label.clone(),
        switched: true,
        notice,
    })
}

#[cfg(test)]
pub fn resolve_active_archetype_key(
    build: &HexHeroBuildDetail,
    owned_item_ids: &[u32],
    picked_augments: &[u32],
    ddragon: &DDragonCatalog,
) -> Option<String> {
    resolve_active_archetype(build, owned_item_ids, picked_augments, ddragon).map(|d| d.key)
}

/// Enrich a 101 `HexHeroBuildDetail` in place with:
/// 1) Curated high-Elo KIWI guide overrides (highest priority)
/// 2) Global high-Elo `aramkit` skill orders (pick>=5%, n>=300, sorted by winRate) & core builds
/// 3) Automatic Anti-Luden filtering across core & first-item recommendations
pub fn enrich_hero_build(
    detail: &mut HexHeroBuildDetail,
    high_elo: Option<&AramkitHeroHighElo>,
) {
    let curated = curated_guide_for(detail.champion_id);
    let mut used_high_elo_skills = false;
    let mut used_high_elo_builds = false;
    let mut auto_skill_reason: Option<String> = None;
    let data_version = high_elo
        .map(|h| h.version.clone())
        .filter(|v| !v.is_empty());

    // --- 1. Skills: High-Elo aramkit (gated by pickRate >= 5% & sampleCount >= 300) ---
    if let Some(he) = high_elo {
        let mut gated: Vec<_> = he
            .skills
            .iter()
            .filter(|s| s.sample_count >= MIN_SKILL_SAMPLES && s.pick_rate >= MIN_SKILL_PICK_RATE)
            .cloned()
            .collect();
        if gated.is_empty() {
            gated = he
                .skills
                .iter()
                .filter(|s| s.sample_count >= 100)
                .cloned()
                .collect();
        }
        if !gated.is_empty() {
            let most_popular = gated
                .iter()
                .max_by(|a, b| a.pick_rate.total_cmp(&b.pick_rate))
                .cloned();
            gated.sort_by(|a, b| {
                b.win_rate
                    .total_cmp(&a.win_rate)
                    .then_with(|| b.pick_rate.total_cmp(&a.pick_rate))
            });

            if let Some(pop) = most_popular {
                let top = &gated[0];
                if top.order != pop.order && (top.win_rate - pop.win_rate) >= 0.008 {
                    let top_lbl = format_skill_main_label(&top.order);
                    let pop_lbl = format_skill_main_label(&pop.order);
                    auto_skill_reason = Some(format!(
                        "高分段{}胜率 {:.1}%（比热门{}高 +{:.1}%）",
                        top_lbl,
                        top.win_rate * 100.0,
                        pop_lbl,
                        (top.win_rate - pop.win_rate) * 100.0
                    ));
                }
            }

            let prev_seq_by_qwe: HashMap<Vec<String>, Vec<String>> = detail
                .skills
                .iter()
                .filter(|p| !p.seq.is_empty())
                .map(|p| (p.qwe.clone(), p.seq.clone()))
                .collect();
            detail.skills = gated
                .into_iter()
                .take(3)
                .map(|s| {
                    let seq = prev_seq_by_qwe.get(&s.order).cloned().unwrap_or_default();
                    HexSkillPlan {
                        qwe: s.order,
                        seq,
                        pick_rate: Some(s.pick_rate),
                        win_rate: Some(s.win_rate),
                    }
                })
                .collect();
            used_high_elo_skills = true;
        }
    }

    // --- 2. Curated skill-order override (highest priority, e.g. Twitch Q>E>W, Lucian Q>W>E) ---
    if let Some(cg) = curated {
        if cg.skill_order.len() >= 2 {
            // Try to preserve real win_rate / pick_rate stats if this exact order exists in high-Elo data
            let matched_idx = detail
                .skills
                .iter()
                .position(|p| p.qwe == cg.skill_order);
            if let Some(idx) = matched_idx {
                let row = detail.skills.remove(idx);
                detail.skills.insert(0, row);
            } else {
                // Also check unfiltered high_elo skills for accurate win/pick numbers
                let found_he = high_elo.and_then(|he| {
                    he.skills.iter().find(|s| s.order == cg.skill_order)
                });
                detail.skills.insert(
                    0,
                    HexSkillPlan {
                        qwe: cg.skill_order.clone(),
                        seq: Vec::new(),
                        pick_rate: found_he.map(|s| s.pick_rate),
                        win_rate: found_he.map(|s| s.win_rate),
                    },
                );
            }
        }
    }

    // --- 3. Core Builds: High-Elo aramkit profiles + Global Anti-Luden rule ---
    let mut luden_filtered = false;
    if let Some(he) = high_elo {
        let mut profiles: Vec<HexBuildItemRow> = he
            .builds
            .iter()
            .filter(|b| b.sample_count >= MIN_BUILD_SAMPLES && b.item_ids.len() >= 2)
            .map(|b| HexBuildItemRow {
                item_ids: b.item_ids.clone(),
                pick_rate: Some(b.pick_rate),
                win_rate: Some(b.win_rate),
            })
            .collect();
        if profiles.is_empty() {
            profiles = he
                .builds
                .iter()
                .filter(|b| b.item_ids.len() >= 2)
                .map(|b| HexBuildItemRow {
                    item_ids: b.item_ids.clone(),
                    pick_rate: Some(b.pick_rate),
                    win_rate: Some(b.win_rate),
                })
                .collect();
        }
        if !profiles.is_empty() {
            // Deduplicate identical item sets keeping highest win_rate
            let mut dedup: Vec<HexBuildItemRow> = Vec::new();
            for row in profiles {
                if let Some(existing) = dedup.iter_mut().find(|r| r.item_ids == row.item_ids) {
                    if row.win_rate.unwrap_or(0.0) > existing.win_rate.unwrap_or(0.0) {
                        *existing = row;
                    }
                } else {
                    dedup.push(row);
                }
            }
            if apply_anti_luden_reorder(&mut dedup) {
                luden_filtered = true;
            }
            dedup.truncate(4);
            detail.core = dedup;
            used_high_elo_builds = true;
        }
    }

    // Apply Anti-Luden on 101 fallback core & first_items too
    if !used_high_elo_builds && apply_anti_luden_reorder(&mut detail.core) {
        luden_filtered = true;
    }
    // Reorder first_items for consistency, but only let core builds drive the `luden_filtered` banner
    let _ = apply_anti_luden_reorder(&mut detail.first_items);

    // --- 3.5. Populate Dual-Augment Combos, Hero High-Elo Augments, High-Elo Items, Summoners & Archetypes ---
    if let Some(he) = high_elo {
        let mut combos: Vec<HexAugmentCombo> = he
            .augment_combinations
            .iter()
            .filter(|c| {
                c.sample_count >= MIN_COMBO_SAMPLES
                    && shrunk_combo_win_rate(c.win_rate, c.sample_count) >= MIN_COMBO_SHRUNK_WR
            })
            .map(|c| HexAugmentCombo {
                augment_ids: c.augment_ids,
                sample_count: c.sample_count,
                pick_rate: c.pick_rate,
                win_rate: c.win_rate,
            })
            .collect();
        combos.sort_by(|a, b| {
            shrunk_combo_win_rate(b.win_rate, b.sample_count)
                .total_cmp(&shrunk_combo_win_rate(a.win_rate, a.sample_count))
                .then_with(|| b.sample_count.cmp(&a.sample_count))
        });
        detail.augment_combos = combos;
        if !he.augment_stats.is_empty() {
            detail.hero_augment_stages = he.augment_stats.clone();

            // Upgrade `detail.augments` (used by Draft overlay Top-3 & hero_map) to high-Elo win-rate order
            // so popularity-sorted 101 picks (e.g. 47.7% Super Evil rated S) never outrank true S-tier augments.
            let prev_meta: HashMap<u32, (String, String)> = detail
                .augments
                .iter()
                .map(|a| (a.augment_id, (a.level.clone(), a.tier.clone())))
                .collect();
            let mut gated_augs: Vec<&crate::sources::aramkit::AramkitHeroAugmentStat> = he
                .augment_stats
                .values()
                .filter_map(|p| p.all.as_ref())
                .filter(|a| a.sample_count >= 300)
                .collect();
            if gated_augs.len() < 3 {
                gated_augs = he
                    .augment_stats
                    .values()
                    .filter_map(|p| p.all.as_ref())
                    .filter(|a| a.sample_count >= 150)
                    .collect();
            }
            if !gated_augs.is_empty() {
                gated_augs.sort_by(|a, b| {
                    b.win_rate
                        .total_cmp(&a.win_rate)
                        .then_with(|| b.sample_count.cmp(&a.sample_count))
                });
                let mut seen_ids = HashSet::with_capacity(gated_augs.len());
                let mut upgraded: Vec<HexHeroAugmentPick> = gated_augs
                    .into_iter()
                    .enumerate()
                    .map(|(i, a)| {
                        seen_ids.insert(a.augment_id);
                        let (level, tier) = prev_meta
                            .get(&a.augment_id)
                            .cloned()
                            .unwrap_or_default();
                        HexHeroAugmentPick {
                            augment_id: a.augment_id,
                            rank: if a.rank > 0 { a.rank } else { (i + 1) as u32 },
                            level,
                            tier,
                            pick_rate: a.pick_rate,
                            grade: a.tier.clone(),
                        }
                    })
                    .collect();
                // Preserve any long-tail 101 entries absent from aramkit at the tail
                for old in &detail.augments {
                    if !seen_ids.contains(&old.augment_id) {
                        upgraded.push(old.clone());
                    }
                }
                detail.augments = upgraded;
            }
        }

        // Prepend high-Elo sample-gated single items into situational pool so OverlayBuild Pass 1
        // prioritizes proven high-Elo options before falling back to 101 6-item rows.
        if !he.high_elo_items.is_empty() {
            let mut gated_items: Vec<&crate::sources::aramkit::AramkitHeroItemStat> = he
                .high_elo_items
                .iter()
                .filter(|it| it.sample_count >= 500 && it.pick_rate >= 0.02)
                .collect();
            if gated_items.len() < 4 {
                gated_items = he
                    .high_elo_items
                    .iter()
                    .filter(|it| it.sample_count >= 200 && it.pick_rate >= 0.01)
                    .collect();
            }
            if !gated_items.is_empty() {
                gated_items.sort_by(|a, b| {
                    b.win_rate
                        .total_cmp(&a.win_rate)
                        .then_with(|| b.sample_count.cmp(&a.sample_count))
                });
                let mut seen_item = HashSet::new();
                let top_item_ids: Vec<u32> = gated_items
                    .into_iter()
                    .filter(|it| !(luden_filtered && it.item_id == ITEM_LUDEN_COMPANION))
                    .filter(|it| seen_item.insert(it.item_id))
                    .take(12)
                    .map(|it| it.item_id)
                    .collect();
                if !top_item_ids.is_empty() {
                    detail.situational.insert(
                        0,
                        HexBuildItemRow {
                            item_ids: top_item_ids,
                            pick_rate: None,
                            win_rate: None,
                        },
                    );
                }
            }
        }

        let mut sums: Vec<HexSummonerPair> = he
            .summoners
            .iter()
            .filter(|s| s.pick_rate >= 0.05 && s.sample_count >= 200)
            .map(|s| HexSummonerPair {
                spell_ids: s.spell_ids,
                sample_count: s.sample_count,
                pick_rate: s.pick_rate,
                win_rate: s.win_rate,
            })
            .collect();
        if sums.is_empty() {
            sums = he
                .summoners
                .iter()
                .map(|s| HexSummonerPair {
                    spell_ids: s.spell_ids,
                    sample_count: s.sample_count,
                    pick_rate: s.pick_rate,
                    win_rate: s.win_rate,
                })
                .collect();
        }
        sums.sort_by(|a, b| {
            b.win_rate
                .total_cmp(&a.win_rate)
                .then_with(|| b.pick_rate.total_cmp(&a.pick_rate))
        });
        sums.truncate(3);
        detail.summoners = sums;

        // Tiered archetype gating:
        // - Mainstream archetypes (`pick_rate >= 5% && samples >= 100`) are ranked first by win rate
        //   so the default preset is always a proven strong mainstream route (never hijacked by 0.5% niche builds).
        // - Secondary off-meta archetypes (`pick_rate < 5% && samples >= 500`, e.g. Seraphine utility 3.4k games)
        //   are preserved AFTER mainstream archetypes so players who explicitly buy/pick into them still pivot cleanly.
        const MIN_SECONDARY_ARCH_SAMPLES: u64 = 500;
        let arch_samples = |a: &crate::sources::aramkit::AramkitHeroArchetype| -> u64 {
            a.profiles.iter().map(|p| p.sample_count).sum()
        };
        let has_viable_arch = he
            .archetypes
            .iter()
            .any(|a| a.pick_rate >= 0.05 && arch_samples(a) >= 100);
        let mut mainstream_archs: Vec<HexBuildArchetype> = Vec::new();
        let mut secondary_archs: Vec<HexBuildArchetype> = Vec::new();
        for arch in &he.archetypes {
            let samples = arch_samples(arch);
            let is_mainstream = arch.pick_rate >= 0.05 && samples >= 100;
            let is_secondary = !is_mainstream && samples >= MIN_SECONDARY_ARCH_SAMPLES;
            if has_viable_arch && !is_mainstream && !is_secondary {
                continue;
            }
            let mut gated_profiles: Vec<&crate::sources::aramkit::AramkitHeroBuildProfile> = arch
                .profiles
                .iter()
                .filter(|p| p.item_ids.len() >= 2 && p.sample_count >= MIN_BUILD_SAMPLES)
                .collect();
            if gated_profiles.is_empty() {
                gated_profiles = arch
                    .profiles
                    .iter()
                    .filter(|p| p.item_ids.len() >= 2 && p.sample_count >= 50)
                    .collect();
            }
            if gated_profiles.is_empty() {
                gated_profiles = arch
                    .profiles
                    .iter()
                    .filter(|p| p.item_ids.len() >= 2)
                    .collect();
            }
            let mut best_by_set: HashMap<Vec<u32>, HexBuildItemRow> = HashMap::new();
            for p in gated_profiles {
                let candidate = HexBuildItemRow {
                    item_ids: p.item_ids.clone(),
                    pick_rate: Some(p.pick_rate),
                    win_rate: Some(p.win_rate),
                };
                match best_by_set.get_mut(&p.item_ids) {
                    Some(existing)
                        if existing.win_rate.unwrap_or(0.0) >= candidate.win_rate.unwrap_or(0.0) => {}
                    Some(existing) => *existing = candidate,
                    None => {
                        best_by_set.insert(p.item_ids.clone(), candidate);
                    }
                }
            }
            let mut rows: Vec<HexBuildItemRow> = best_by_set.into_values().collect();
            rows.sort_by(|a, b| {
                b.win_rate
                    .unwrap_or(0.0)
                    .total_cmp(&a.win_rate.unwrap_or(0.0))
                    .then_with(|| {
                        b.pick_rate
                            .unwrap_or(0.0)
                            .total_cmp(&a.pick_rate.unwrap_or(0.0))
                    })
            });
            if rows.is_empty() {
                continue;
            }
            apply_anti_luden_reorder(&mut rows);
            rows.truncate(4);
            let built = HexBuildArchetype {
                key: arch.key.clone(),
                label: archetype_label_zh(&arch.key),
                pick_rate: arch.pick_rate,
                win_rate: arch.win_rate,
                core: rows,
            };
            if !has_viable_arch || is_mainstream {
                mainstream_archs.push(built);
            } else {
                secondary_archs.push(built);
            }
        }
        let cmp_arch = |a: &HexBuildArchetype, b: &HexBuildArchetype| {
            b.win_rate
                .total_cmp(&a.win_rate)
                .then_with(|| b.pick_rate.total_cmp(&a.pick_rate))
        };
        mainstream_archs.sort_by(cmp_arch);
        secondary_archs.sort_by(cmp_arch);
        let mut arch_list = mainstream_archs;
        arch_list.extend(secondary_archs);
        arch_list.truncate(4);
        detail.build_archetypes = arch_list;
    }

    // --- 4. Assemble concise HeroKiwiGuideSummary for Draft & Build overlays ---
    let final_order: Vec<String> = detail
        .skills
        .first()
        .map(|s| s.qwe.clone())
        .unwrap_or_default();
    let skill_main_label = format_skill_main_label(&final_order);

    let source_label = match (curated.is_some(), used_high_elo_skills || used_high_elo_builds) {
        (true, true) => "海斗精修 + 高分数据".to_string(),
        (true, false) => "海斗精修".to_string(),
        (false, true) => "高分胜率最优".to_string(),
        (false, false) => "101 兜底".to_string(),
    };

    let skill_reason = curated
        .and_then(|c| c.skill_reason.clone())
        .or(auto_skill_reason);
    let play_tip = curated.and_then(|c| c.play_tip.clone());
    let avoid_tip = curated.and_then(|c| c.avoid_tip.clone()).or_else(|| {
        if luden_filtered {
            Some("已自动避开卢登陷阱：优先高分段胜率更高的非卢登核心路线".to_string())
        } else {
            None
        }
    });

    if !skill_main_label.is_empty()
        || skill_reason.is_some()
        || play_tip.is_some()
        || avoid_tip.is_some()
    {
        detail.guide = Some(HeroKiwiGuideSummary {
            skill_main_label,
            skill_order: final_order,
            source_label,
            is_curated: curated.is_some(),
            skill_reason,
            play_tip,
            avoid_tip,
            luden_filtered,
            data_version,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::aramkit::{AramkitHeroBuildProfile, AramkitHeroSkill};

    #[test]
    fn curated_guides_load_all_flagship_heroes() {
        let twitch = curated_guide_for(29).expect("twitch guide");
        assert_eq!(twitch.skill_order, vec!["Q", "E", "W"]);
        assert_eq!(format_skill_main_label(&twitch.skill_order), "主Q副E");

        let syndra = curated_guide_for(134).expect("syndra guide");
        assert_eq!(syndra.skill_order, vec!["Q", "W", "E"]);
        assert_eq!(format_skill_main_label(&syndra.skill_order), "主Q副W");

        let lucian = curated_guide_for(236).expect("lucian guide");
        assert_eq!(lucian.skill_order, vec!["Q", "W", "E"]);
        assert_eq!(format_skill_main_label(&lucian.skill_order), "主Q副W");

        let brand = curated_guide_for(63).expect("brand guide");
        assert_eq!(brand.skill_order, vec!["E", "Q", "W"]);
        assert_eq!(format_skill_main_label(&brand.skill_order), "主E副Q");
    }

    #[test]
    fn anti_luden_demotes_luden_when_non_luden_is_competitive_but_keeps_xerath_outlier() {
        // Syndra: Blackfire Torch (53.5%) vs Luden (52.5%) -> Luden demoted
        let mut syndra_rows = vec![
            HexBuildItemRow {
                item_ids: vec![6655, 3089, 4645],
                pick_rate: Some(0.35),
                win_rate: Some(0.525),
            },
            HexBuildItemRow {
                item_ids: vec![2503, 3089, 4645],
                pick_rate: Some(0.32),
                win_rate: Some(0.535),
            },
        ];
        assert!(apply_anti_luden_reorder(&mut syndra_rows));
        assert_eq!(syndra_rows[0].item_ids[0], 2503);

        // Xerath: Luden (51.2%) beats Blackfire Torch (48.8%) by +2.4% > 1.5% -> keep Luden
        let mut xerath_rows = vec![
            HexBuildItemRow {
                item_ids: vec![6655, 4628, 3089],
                pick_rate: Some(0.28),
                win_rate: Some(0.512),
            },
            HexBuildItemRow {
                item_ids: vec![2503, 4645, 3089],
                pick_rate: Some(0.18),
                win_rate: Some(0.488),
            },
        ];
        assert!(!apply_anti_luden_reorder(&mut xerath_rows));
        assert_eq!(xerath_rows[0].item_ids[0], 6655);
    }

    #[test]
    fn high_elo_skill_gate_blocks_low_pick_noise_and_enriches_twitch_curated_override() {
        // Uncurated hero with 1% noise skill order: must pick >=5% gated skill
        let mut detail = HexHeroBuildDetail {
            champion_id: 9999,
            ..Default::default()
        };
        let he = AramkitHeroHighElo {
            champion_id: 9999,
            version: "16.24".to_string(),
            data_date: "2026-12-11".to_string(),
            fetched_at_ms: 0,
            skills: vec![
                AramkitHeroSkill {
                    order: vec!["W".into(), "Q".into(), "E".into()],
                    sample_count: 180,
                    pick_rate: 0.01,
                    win_rate: 0.59,
                },
                AramkitHeroSkill {
                    order: vec!["E".into(), "W".into(), "Q".into()],
                    sample_count: 12000,
                    pick_rate: 0.25,
                    win_rate: 0.515,
                },
                AramkitHeroSkill {
                    order: vec!["E".into(), "Q".into(), "W".into()],
                    sample_count: 30000,
                    pick_rate: 0.70,
                    win_rate: 0.49,
                },
            ],
            builds: vec![
                AramkitHeroBuildProfile {
                    archetype: "ap".into(),
                    item_ids: vec![6655, 3089, 4645],
                    sample_count: 4000,
                    pick_rate: 0.30,
                    win_rate: 0.495,
                },
                AramkitHeroBuildProfile {
                    archetype: "ap".into(),
                    item_ids: vec![2503, 3089, 4645],
                    sample_count: 3200,
                    pick_rate: 0.24,
                    win_rate: 0.512,
                },
            ],
            ..Default::default()
        };
        enrich_hero_build(&mut detail, Some(&he));
        assert_eq!(detail.skills[0].qwe, vec!["E", "W", "Q"]);
        assert_eq!(detail.core[0].item_ids[0], 2503);
        let g = detail.guide.expect("auto guide");
        assert_eq!(g.skill_main_label, "主E副W");
        assert!(g.luden_filtered);
        assert!(g.skill_reason.unwrap().contains("+2.5%"));

        // Twitch (29): curated Q>E>W overrides popular E>Q>W
        let mut tw = HexHeroBuildDetail {
            champion_id: 29,
            ..Default::default()
        };
        let tw_he = AramkitHeroHighElo {
            champion_id: 29,
            version: "16.24".to_string(),
            data_date: "2026-12-11".to_string(),
            fetched_at_ms: 0,
            skills: vec![
                AramkitHeroSkill {
                    order: vec!["E".into(), "Q".into(), "W".into()],
                    sample_count: 55000,
                    pick_rate: 0.74,
                    win_rate: 0.4805,
                },
                AramkitHeroSkill {
                    order: vec!["Q".into(), "E".into(), "W".into()],
                    sample_count: 8500,
                    pick_rate: 0.115,
                    win_rate: 0.4799,
                },
            ],
            builds: vec![],
            ..Default::default()
        };
        enrich_hero_build(&mut tw, Some(&tw_he));
        assert_eq!(tw.skills[0].qwe, vec!["Q", "E", "W"]);
        assert_eq!(tw.guide.as_ref().unwrap().skill_main_label, "主Q副E");
        assert!(tw.guide.as_ref().unwrap().is_curated);
    }

    #[test]
    fn regression_anti_luden_no_false_positive_and_archetype_gating() {
        use crate::sources::aramkit::{
            AramkitHeroArchetype, AramkitHeroBuildProfile, AramkitHeroHighElo, AramkitHeroSkill,
            AramkitSummonerPair,
        };
        use crate::sources::hex101::HexSkillPlan;

        // 1. Luden already dead last (not demoted from above any non-Luden build) -> luden_filtered = false
        let mut already_last = vec![
            HexBuildItemRow {
                item_ids: vec![2503, 3089],
                pick_rate: Some(0.30),
                win_rate: Some(0.54),
            },
            HexBuildItemRow {
                item_ids: vec![6655, 3089],
                pick_rate: Some(0.10),
                win_rate: Some(0.49),
            },
        ];
        assert!(!apply_anti_luden_reorder(&mut already_last));
        assert_eq!(already_last[0].item_ids[0], 2503);

        // 2. Non-Luden missing win_rate while Luden has positive win_rate -> keep Luden on top, don't flag
        let mut missing_non_wr = vec![
            HexBuildItemRow {
                item_ids: vec![6655, 3089],
                pick_rate: Some(0.25),
                win_rate: Some(0.51),
            },
            HexBuildItemRow {
                item_ids: vec![2503, 3089],
                pick_rate: Some(0.20),
                win_rate: None,
            },
        ];
        assert!(!apply_anti_luden_reorder(&mut missing_non_wr));
        assert_eq!(missing_non_wr[0].item_ids[0], 6655);

        // 3. enrich_hero_build preserves existing 101 `seq`, filters low-sample archetypes & deduplicates profiles,
        //    only lets core (not first_items) trigger `luden_filtered`, and scans all summoners in fallback
        let mut detail = HexHeroBuildDetail {
            champion_id: 99999,
            skills: vec![HexSkillPlan {
                qwe: vec!["W".into(), "Q".into(), "E".into()],
                seq: vec!["Q".into(), "W".into(), "E".into(), "W".into()],
                pick_rate: Some(0.2),
                win_rate: Some(0.52),
            }],
            first_items: vec![
                HexBuildItemRow {
                    item_ids: vec![6655],
                    pick_rate: Some(0.40),
                    win_rate: Some(0.50),
                },
                HexBuildItemRow {
                    item_ids: vec![2503],
                    pick_rate: Some(0.30),
                    win_rate: Some(0.52),
                },
            ],
            ..Default::default()
        };
        let he = AramkitHeroHighElo {
            champion_id: 99999,
            version: "16.24".into(),
            data_date: "2026-12-13".into(),
            fetched_at_ms: 0,
            skills: vec![
                AramkitHeroSkill {
                    order: vec!["Q".into(), "W".into(), "E".into()],
                    sample_count: 5000,
                    pick_rate: 0.60,
                    win_rate: 0.50,
                },
                AramkitHeroSkill {
                    order: vec!["W".into(), "Q".into(), "E".into()],
                    sample_count: 1500,
                    pick_rate: 0.18,
                    win_rate: 0.535,
                },
            ],
            builds: vec![AramkitHeroBuildProfile {
                archetype: "ap".into(),
                item_ids: vec![2503, 3089],
                sample_count: 2000,
                pick_rate: 0.30,
                win_rate: 0.53,
            }],
            summoners: vec![
                AramkitSummonerPair {
                    spell_ids: [4, 32],
                    sample_count: 30,
                    pick_rate: 0.40,
                    win_rate: 0.48,
                },
                AramkitSummonerPair {
                    spell_ids: [4, 14],
                    sample_count: 25,
                    pick_rate: 0.30,
                    win_rate: 0.49,
                },
                AramkitSummonerPair {
                    spell_ids: [4, 6],
                    sample_count: 20,
                    pick_rate: 0.20,
                    win_rate: 0.55,
                },
            ],
            archetypes: vec![
                AramkitHeroArchetype {
                    key: "ap".into(),
                    pick_rate: 0.80,
                    win_rate: 0.52,
                    profiles: vec![
                        AramkitHeroBuildProfile {
                            archetype: "ap".into(),
                            item_ids: vec![2503, 3089],
                            sample_count: 400,
                            pick_rate: 0.30,
                            win_rate: 0.53,
                        },
                        AramkitHeroBuildProfile {
                            archetype: "ap".into(),
                            item_ids: vec![2503, 3089],
                            sample_count: 250,
                            pick_rate: 0.20,
                            win_rate: 0.52,
                        },
                    ],
                },
                AramkitHeroArchetype {
                    key: "tank".into(),
                    pick_rate: 0.02,
                    win_rate: 0.62,
                    profiles: vec![AramkitHeroBuildProfile {
                        archetype: "tank".into(),
                        item_ids: vec![3084, 3075],
                        sample_count: 15,
                        pick_rate: 0.02,
                        win_rate: 0.62,
                    }],
                },
            ],
            ..Default::default()
        };
        enrich_hero_build(&mut detail, Some(&he));
        assert_eq!(detail.skills[0].qwe, vec!["W", "Q", "E"]);
        assert_eq!(
            detail.skills[0].seq,
            vec!["Q", "W", "E", "W"],
            "101 skill seq should be preserved across high-elo skill enrichment"
        );
        assert_eq!(detail.first_items[0].item_ids, vec![2503]);
        assert!(
            !detail.guide.as_ref().unwrap().luden_filtered,
            "first_items reorder alone must not raise luden_filtered banner"
        );
        assert_eq!(detail.summoners[0].spell_ids, [4, 6]);
        assert_eq!(detail.build_archetypes.len(), 1);
        assert_eq!(detail.build_archetypes[0].key, "ap");
        assert_eq!(
            detail.build_archetypes[0].core.len(),
            1,
            "duplicate item_ids inside an archetype should be deduplicated"
        );
    }

    #[test]
    fn enrich_upgrades_hero_augments_shrinks_combos_and_prepends_high_elo_items() {
        use crate::sources::aramkit::{
            AramkitAugmentCombo, AramkitHeroAugmentProfile, AramkitHeroAugmentStat,
            AramkitHeroItemStat,
        };

        let mut detail = HexHeroBuildDetail {
            champion_id: 45,
            augments: vec![
                // Legacy 101 popularity order: Super Evil (1390) rated S at #1
                HexHeroAugmentPick {
                    augment_id: 1390,
                    rank: 1,
                    level: "kGold".into(),
                    tier: "S".into(),
                    pick_rate: 0.113,
                    grade: "S".into(),
                },
                HexHeroAugmentPick {
                    augment_id: 1030,
                    rank: 2,
                    level: "kPrismatic".into(),
                    tier: "S".into(),
                    pick_rate: 0.172,
                    grade: "S".into(),
                },
            ],
            situational: vec![HexBuildItemRow {
                item_ids: vec![3157, 3135],
                pick_rate: Some(0.02),
                win_rate: Some(0.51),
            }],
            ..Default::default()
        };

        let mut augment_stats = HashMap::new();
        for (id, rank, tier, n, pr, wr) in [
            (1180u32, 1u32, "S", 31_988u64, 0.0728, 0.5384),
            (1004, 2, "S", 16_258, 0.037, 0.5376),
            (1030, 3, "S", 81_320, 0.185, 0.5341),
            (1390, 48, "B", 47_749, 0.113, 0.4770),
        ] {
            augment_stats.insert(
                id,
                AramkitHeroAugmentProfile {
                    augment_id: id,
                    all: Some(AramkitHeroAugmentStat {
                        augment_id: id,
                        rank,
                        tier: tier.into(),
                        sample_count: n,
                        pick_rate: pr,
                        win_rate: wr,
                    }),
                    stages: [None, None, None, None],
                },
            );
        }

        let he = AramkitHeroHighElo {
            champion_id: 45,
            version: "16.24".into(),
            data_date: "2026-12-20".into(),
            builds: vec![
                AramkitHeroBuildProfile {
                    archetype: "ap".into(),
                    item_ids: vec![6655, 3089, 3135],
                    sample_count: 2000,
                    pick_rate: 0.20,
                    win_rate: 0.48,
                },
                AramkitHeroBuildProfile {
                    archetype: "ap".into(),
                    item_ids: vec![6657, 3089, 3135],
                    sample_count: 5000,
                    pick_rate: 0.40,
                    win_rate: 0.52,
                },
            ],
            augment_combinations: vec![
                // 55-game outlier must be filtered out
                AramkitAugmentCombo {
                    augment_ids: [1062, 2100],
                    sample_count: 55,
                    pick_rate: 0.0001,
                    win_rate: 0.7455,
                },
                AramkitAugmentCombo {
                    augment_ids: [1030, 1098],
                    sample_count: 6419,
                    pick_rate: 0.0146,
                    win_rate: 0.5976,
                },
                AramkitAugmentCombo {
                    augment_ids: [1030, 3051],
                    sample_count: 2944,
                    pick_rate: 0.0067,
                    win_rate: 0.5988,
                },
            ],
            augment_stats,
            high_elo_items: vec![
                AramkitHeroItemStat {
                    item_id: 6655,
                    sample_count: 10_000,
                    pick_rate: 0.05,
                    win_rate: 0.53,
                },
                AramkitHeroItemStat {
                    item_id: 3008,
                    sample_count: 107_855,
                    pick_rate: 0.1889,
                    win_rate: 0.5244,
                },
                AramkitHeroItemStat {
                    item_id: 3089,
                    sample_count: 408_706,
                    pick_rate: 0.7158,
                    win_rate: 0.5067,
                },
                AramkitHeroItemStat {
                    item_id: 9999,
                    sample_count: 30,
                    pick_rate: 0.0001,
                    win_rate: 0.70,
                },
            ],
            ..Default::default()
        };

        enrich_hero_build(&mut detail, Some(&he));

        // #2: Top 3 augments now follow high-Elo win rate, not 101 popularity
        assert_eq!(detail.augments[0].augment_id, 1180);
        assert_eq!(detail.augments[1].augment_id, 1004);
        assert_eq!(detail.augments[2].augment_id, 1030);
        let super_evil = detail
            .augments
            .iter()
            .find(|a| a.augment_id == 1390)
            .expect("super evil");
        assert_eq!(super_evil.grade, "B");
        assert_eq!(super_evil.level, "kGold");

        // #3: 55-game combo filtered; 6419-game combo ranks above 2944-game combo after EB shrinkage
        assert_eq!(detail.augment_combos.len(), 2);
        assert_eq!(detail.augment_combos[0].augment_ids, [1030, 1098]);
        assert_eq!(detail.augment_combos[1].augment_ids, [1030, 3051]);

        // #5: High-Elo single items prepended, Luden's (6655) excluded when luden_filtered, tiny-sample 9999 excluded
        assert_eq!(detail.situational[0].item_ids, vec![3008, 3089]);
        assert_eq!(detail.situational[1].item_ids, vec![3157, 3135]);
    }

    #[test]
    fn karma_defaults_to_enchanter_utility_and_pivots_dynamically_by_owned_items() {
        use crate::sources::ddragon::ItemMeta;

        assert_eq!(archetype_label_zh("utility"), "软辅流");
        assert_eq!(archetype_label_zh("support"), "软辅流");
        assert_eq!(archetype_label_zh("enchanter"), "软辅流");

        let mut dd = DDragonCatalog::default();
        dd.items.insert(
            6617,
            ItemMeta {
                id: 6617,
                name: "月石再生器".into(),
                gold_total: 2200,
                ap: 25.0,
                hp: 200.0,
                heal_shield_power: 0.0,
                ..Default::default()
            },
        );
        dd.items.insert(
            2526,
            ItemMeta {
                id: 2526,
                name: "耳语头环".into(),
                gold_total: 2250,
                hp: 200.0,
                heal_shield_power: 0.08,
                ..Default::default()
            },
        );
        dd.items.insert(
            3118,
            ItemMeta {
                id: 3118,
                name: "残疫".into(),
                gold_total: 2700,
                ap: 85.0,
                ..Default::default()
            },
        );
        dd.items.insert(
            3802,
            ItemMeta {
                id: 3802,
                name: "遗失的章节".into(),
                gold_total: 1200,
                ap: 40.0,
                ..Default::default()
            },
        );
        dd.items.insert(
            3114,
            ItemMeta {
                id: 3114,
                name: "禁忌雕像".into(),
                gold_total: 600,
                heal_shield_power: 0.08,
                ..Default::default()
            },
        );
        dd.items.insert(
            3108,
            ItemMeta {
                id: 3108,
                name: "恶魔法典".into(),
                gold_total: 850,
                ap: 25.0,
                ..Default::default()
            },
        );

        let build = HexHeroBuildDetail {
            champion_id: 43,
            build_archetypes: vec![
                HexBuildArchetype {
                    key: "utility".into(),
                    label: "软辅流".into(),
                    pick_rate: 0.3276,
                    win_rate: 0.5585,
                    core: vec![HexBuildItemRow {
                        item_ids: vec![6617, 2526, 6616],
                        pick_rate: Some(0.1293),
                        win_rate: Some(0.5912),
                    }],
                },
                HexBuildArchetype {
                    key: "ap".into(),
                    label: "法术流".into(),
                    pick_rate: 0.2594,
                    win_rate: 0.4614,
                    core: vec![HexBuildItemRow {
                        item_ids: vec![3118, 3089, 4645],
                        pick_rate: Some(0.3125),
                        win_rate: Some(0.4704),
                    }],
                },
            ],
            ..Default::default()
        };

        // 0 items -> defaults to highest win-rate utility (NOT AP!)
        assert_eq!(
            resolve_active_archetype_key(&build, &[], &[], &dd).as_deref(),
            Some("utility")
        );
        // Shared AP component (恶魔法典) -> must NOT falsely flip Karma to AP
        assert_eq!(
            resolve_active_archetype_key(&build, &[3108], &[], &dd).as_deref(),
            Some("utility")
        );
        // Enchanter component / legendary -> stays utility
        assert_eq!(
            resolve_active_archetype_key(&build, &[3114, 6617], &[], &dd).as_deref(),
            Some("utility")
        );
        // Player explicitly buys Lost Chapter (遗失的章节) -> pivots dynamically to AP
        assert_eq!(
            resolve_active_archetype_key(&build, &[3802], &[], &dd).as_deref(),
            Some("ap")
        );
        // Player buys Malignance (残疫) -> stays AP
        assert_eq!(
            resolve_active_archetype_key(&build, &[3118], &[], &dd).as_deref(),
            Some("ap")
        );
        // Player later pivots to enchanter core (月石 + 耳语头环 outweighs 残疫) -> switches back to utility
        assert_eq!(
            resolve_active_archetype_key(&build, &[3118, 6617, 2526], &[], &dd).as_deref(),
            Some("utility")
        );
        // Augment steering applies when no items committed yet, but actual items override it
        assert_eq!(
            resolve_active_archetype_key(&build, &[], &[1156], &dd).as_deref(),
            Some("ap")
        );
        assert_eq!(
            resolve_active_archetype_key(&build, &[6617], &[1156], &dd).as_deref(),
            Some("utility")
        );

        // Karma picks Eureka (尤里卡 1030) in Round 1 -> immediately switches to AP with Chinese notice!
        let eureka = resolve_active_archetype(&build, &[], &[1030], &dd).expect("eureka decision");
        assert_eq!(eureka.key, "ap");
        assert!(eureka.switched);
        let notice = eureka.notice.expect("eureka switch notice");
        assert!(notice.contains("尤里卡"), "notice was: {notice}");
        assert!(notice.contains("法术流"), "notice was: {notice}");

        // Karma picks Eureka (1030) AND buys Malignance (3118) -> combined lock notice
        let eureka_plus_item =
            resolve_active_archetype(&build, &[3118], &[1030], &dd).expect("combined decision");
        assert_eq!(eureka_plus_item.key, "ap");
        assert!(eureka_plus_item.switched);
        let combo_notice = eureka_plus_item.notice.expect("combined notice");
        assert!(combo_notice.contains("尤里卡") && combo_notice.contains("残疫"));

        // Karma picks Eureka (1030) then actually buys Moonstone (6617, +7.0 > +3.5) -> respects gold spend, returns to utility
        let overridden =
            resolve_active_archetype(&build, &[6617], &[1030], &dd).expect("override decision");
        assert_eq!(overridden.key, "utility");
        assert!(!overridden.switched);
        assert!(overridden.notice.is_none());

        // Multi-archetype generalization: Kai'Sa (ap vs on_hit vs crit) with Dual Wield (双刀流 1225) -> on_hit + notice
        let kaisa_build = HexHeroBuildDetail {
            champion_id: 145,
            build_archetypes: vec![
                HexBuildArchetype {
                    key: "ap".into(),
                    label: "法术流".into(),
                    pick_rate: 0.45,
                    win_rate: 0.54,
                    core: vec![HexBuildItemRow {
                        item_ids: vec![3118, 3089, 4645],
                        pick_rate: Some(0.25),
                        win_rate: Some(0.54),
                    }],
                },
                HexBuildArchetype {
                    key: "on_hit".into(),
                    label: "特效流".into(),
                    pick_rate: 0.35,
                    win_rate: 0.52,
                    core: vec![HexBuildItemRow {
                        item_ids: vec![3153, 3124, 3302],
                        pick_rate: Some(0.20),
                        win_rate: Some(0.52),
                    }],
                },
            ],
            ..Default::default()
        };
        let kaisa_dw = resolve_active_archetype(&kaisa_build, &[], &[1225], &dd).expect("kaisa dw");
        assert_eq!(kaisa_dw.key, "on_hit");
        assert!(kaisa_dw.switched);
        assert!(kaisa_dw.notice.as_deref().unwrap_or("").contains("双刀流"));

        // Single weak silver flat-stat augment (3094 巫妖大脑, w=1.0) must NOT falsely pivot Karma;
        // two weak AP augments combined (3094 + 1097 = 2.0 >= 1.5) DO pivot.
        let weak_single = resolve_active_archetype(&build, &[], &[3094], &dd).expect("weak single");
        assert_eq!(weak_single.key, "utility");
        assert!(!weak_single.switched);
        let weak_double =
            resolve_active_archetype(&build, &[], &[3094, 1097], &dd).expect("weak double");
        assert_eq!(weak_double.key, "ap");
        assert!(weak_double.switched);

        // 1031 Chain Vest (锁子甲) must NOT falsely pivot a bruiser/AP champ into Tank
        let mut dd_ext = dd;
        dd_ext.items.insert(
            1031,
            ItemMeta {
                id: 1031,
                name: "锁子甲".into(),
                gold_total: 800,
                armor: 40.0,
                ..Default::default()
            },
        );
        dd_ext.items.insert(
            6692,
            ItemMeta {
                id: 6692,
                name: "星蚀".into(),
                gold_total: 2900,
                ad: 60.0,
                ..Default::default()
            },
        );
        dd_ext.items.insert(
            3142,
            ItemMeta {
                id: 3142,
                name: "幽梦之灵".into(),
                gold_total: 2800,
                ad: 55.0,
                ..Default::default()
            },
        );
        dd_ext.items.insert(
            3031,
            ItemMeta {
                id: 3031,
                name: "无尽之刃".into(),
                gold_total: 3400,
                ad: 70.0,
                crit: 0.25,
                ..Default::default()
            },
        );

        let ad_multi_build = HexHeroBuildDetail {
            champion_id: 236,
            build_archetypes: vec![
                HexBuildArchetype {
                    key: "ad".into(),
                    label: "物理流".into(),
                    pick_rate: 0.40,
                    win_rate: 0.52,
                    core: vec![],
                },
                HexBuildArchetype {
                    key: "lethality".into(),
                    label: "穿甲流".into(),
                    pick_rate: 0.25,
                    win_rate: 0.51,
                    core: vec![],
                },
                HexBuildArchetype {
                    key: "crit".into(),
                    label: "暴击流".into(),
                    pick_rate: 0.20,
                    win_rate: 0.50,
                    core: vec![],
                },
                HexBuildArchetype {
                    key: "bruiser".into(),
                    label: "战士流".into(),
                    pick_rate: 0.10,
                    win_rate: 0.49,
                    core: vec![],
                },
                HexBuildArchetype {
                    key: "tank".into(),
                    label: "纯肉流".into(),
                    pick_rate: 0.05,
                    win_rate: 0.48,
                    core: vec![],
                },
            ],
            ..Default::default()
        };
        // Chain Vest does not flip to tank
        assert_eq!(
            resolve_active_archetype_key(&ad_multi_build, &[1031], &[], &dd_ext).as_deref(),
            Some("ad")
        );
        // Eclipse (6692) pivots to bruiser (3.0) over ad (1.0) and is NOT misclassified as lethality
        assert_eq!(
            resolve_active_archetype_key(&ad_multi_build, &[6692], &[], &dd_ext).as_deref(),
            Some("bruiser")
        );
        // Youmuu (3142) pivots to lethality (3.0) over generic ad (1.5)
        assert_eq!(
            resolve_active_archetype_key(&ad_multi_build, &[3142], &[], &dd_ext).as_deref(),
            Some("lethality")
        );
        // IE (3031) pivots to crit (3.0) over generic ad (1.5)
        assert_eq!(
            resolve_active_archetype_key(&ad_multi_build, &[3031], &[], &dd_ext).as_deref(),
            Some("crit")
        );

        // Word-boundary matching avoids substring false positives
        assert!(!arch_matches_any("shadow", &["ad"]));
        assert!(!arch_matches_any("rapid", &["ap"]));
        assert!(arch_matches_any("ap_bruiser", &["ap"]));
        assert!(arch_matches_any("on_hit", &["on_hit"]));
    }

    #[test]
    fn tiered_archetype_gating_keeps_mainstream_default_and_allows_secondary_pivot() {
        use crate::sources::aramkit::{
            AramkitHeroArchetype, AramkitHeroBuildProfile, AramkitHeroHighElo,
        };

        let mut detail = HexHeroBuildDetail {
            champion_id: 147,
            ..Default::default()
        };
        // Simulate Seraphine: AP is mainstream (57.45%), Utility is niche but large-sample (0.48%, 3486 games),
        // plus a tiny-sample noise archetype (0.2%, 120 games) that must be filtered out,
        // AND verify that even if a secondary archetype had higher raw win rate, mainstream still owns index 0.
        let he = AramkitHeroHighElo {
            champion_id: 147,
            archetypes: vec![
                AramkitHeroArchetype {
                    key: "utility".into(),
                    pick_rate: 0.0048,
                    win_rate: 0.5400, // higher raw WR than AP, but <5% pick rate -> must stay secondary!
                    profiles: vec![AramkitHeroBuildProfile {
                        archetype: "utility".into(),
                        item_ids: vec![3116, 6617, 2526],
                        sample_count: 3486,
                        pick_rate: 0.72,
                        win_rate: 0.4891,
                    }],
                },
                AramkitHeroArchetype {
                    key: "ap".into(),
                    pick_rate: 0.5745,
                    win_rate: 0.5014,
                    profiles: vec![AramkitHeroBuildProfile {
                        archetype: "ap".into(),
                        item_ids: vec![2503, 3116, 6653],
                        sample_count: 105163,
                        pick_rate: 0.2542,
                        win_rate: 0.5108,
                    }],
                },
                AramkitHeroArchetype {
                    key: "tank".into(),
                    pick_rate: 0.002,
                    win_rate: 0.60,
                    profiles: vec![AramkitHeroBuildProfile {
                        archetype: "tank".into(),
                        item_ids: vec![3084, 3075],
                        sample_count: 120, // <500 samples -> dropped
                        pick_rate: 0.50,
                        win_rate: 0.60,
                    }],
                },
            ],
            ..Default::default()
        };

        enrich_hero_build(&mut detail, Some(&he));
        let keys: Vec<&str> = detail.build_archetypes.iter().map(|a| a.key.as_str()).collect();
        assert_eq!(keys, vec!["ap", "utility"]);

        // Default (0 items) stays AP; buying Moonstone (6617) pivots to utility with notice
        let mut dd = DDragonCatalog::default();
        dd.items.insert(
            6617,
            crate::sources::ddragon::ItemMeta {
                id: 6617,
                name: "月石再生器".into(),
                gold_total: 2200,
                ap: 25.0,
                hp: 200.0,
                heal_shield_power: 0.12,
                ..Default::default()
            },
        );
        let def = resolve_active_archetype(&detail, &[], &[], &dd).expect("default");
        assert_eq!(def.key, "ap");
        assert!(!def.switched);
        let piv = resolve_active_archetype(&detail, &[6617], &[], &dd).expect("pivoted");
        assert_eq!(piv.key, "utility");
        assert!(piv.switched);
        assert!(piv.notice.as_deref().unwrap_or("").contains("软辅流"));
    }
}
