/// Parse extra gold, anvils (锻造器), and explicit encounter stat grants (+N AD/AP/HP/AS/AH/Armor/MR/Crit/MS/Vamp)
/// using standard League shop gold efficiency. Returns (gold_value, summary_tags).
#[derive(Debug, Default)]
pub(super) struct ParsedBonusBreakdown {
    direct_gold: u32,
    anvil_gold: u32,
    stat_gold: u32,
    tags: Vec<String>,
}

fn extract_number_before(prefix: &str) -> Option<u32> {
    let chars: Vec<char> = prefix.chars().collect();
    let mut end = chars.len();
    while end > 0 && (chars[end - 1].is_whitespace() || matches!(chars[end - 1], '个' | '枚' | '件' | '%' | '％' | '点')) {
        end -= 1;
    }
    let mut start = end;
    while start > 0 && chars[start - 1].is_ascii_digit() {
        start -= 1;
    }
    if start == end {
        return None;
    }
    let num_str: String = chars[start..end].iter().collect();
    num_str.parse::<u32>().ok()
}

fn has_grant_sign_before(prefix: &str) -> bool {
    let tail: String = prefix.chars().rev().take(18).collect::<Vec<_>>().into_iter().rev().collect();
    tail.contains('+')
        || tail.contains('＋')
        || tail.contains("获得")
        || tail.contains("提供")
        || tail.contains("额外")
        || tail.contains("增加")
        || tail.contains("赠送")
}

fn has_explicit_plus_or_extra_before(prefix: &str) -> bool {
    let tail: String = prefix.chars().rev().take(8).collect::<Vec<_>>().into_iter().rev().collect();
    tail.contains('+') || tail.contains('＋') || tail.contains("额外")
}

fn has_cost_word_before(prefix: &str) -> bool {
    let tail: String = prefix.chars().rev().take(12).collect::<Vec<_>>().into_iter().rev().collect();
    tail.contains("花费")
        || tail.contains("消耗")
        || tail.contains("需要")
        || tail.contains("售价")
        || tail.contains("价格")
        || tail.contains("支付")
}

pub(super) fn parse_bonus_breakdown(raw: &str, from_card_ocr: bool) -> ParsedBonusBreakdown {
    let mut out = ParsedBonusBreakdown::default();
    if raw.trim().is_empty() {
        return out;
    }
    // Strip HTML tags from tooltip if present
    let mut clean = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => clean.push(ch),
            _ => {}
        }
    }

    // 1. Direct gold grants (e.g. "获得 500 金币", "获得 [coin] 200金币", "+750金币")
    // In card-body OCR, the inline coin icon between "获得" and "200金币" may split/drop "获得",
    // so standalone "N金币" (100..=3000) without a cost word is also accepted when from_card_ocr=true.
    for (idx, _) in clean.match_indices("金币") {
        let prefix = &clean[..idx];
        let grant_ok = has_grant_sign_before(prefix) || (from_card_ocr && !has_cost_word_before(prefix));
        if grant_ok {
            if let Some(n) = extract_number_before(prefix) {
                let max_gold = if from_card_ocr && !has_grant_sign_before(prefix) { 3000 } else { 5000 };
                if (100..=max_gold).contains(&n) {
                    out.direct_gold = out.direct_gold.max(n);
                }
            }
        }
    }
    if out.direct_gold > 0 {
        out.tags.push(format!("赠金+{}G", out.direct_gold));
    }

    // 2. Anvils / 锻造器 (exact Riot shop prices: 属性锻造器=750G, 装备锻造器=2000G, 棱彩锻造器=3500G)
    let mut matched_anvil = false;
    for kw in ["锻造器", "铁砧"] {
        for (idx, _) in clean.match_indices(kw) {
            let prefix = &clean[..idx];
            let recent: String = prefix
                .chars()
                .rev()
                .take(14)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let count = extract_number_before(
                recent
                    .trim_end_matches("棱彩装备")
                    .trim_end_matches("棱彩")
                    .trim_end_matches("传说装备")
                    .trim_end_matches("装备")
                    .trim_end_matches("属性")
                    .trim_end_matches("数值"),
            )
            .filter(|&c| (1..=4).contains(&c))
            .unwrap_or(1);

            let (unit_val, label) = if recent.contains("棱彩") {
                (3500u32, "棱彩锻造器")
            } else if recent.contains("装备") || recent.contains("传说") {
                (2000u32, "装备锻造器")
            } else {
                (750u32, "属性锻造器")
            };
            let val = unit_val.saturating_mul(count);
            if val > out.anvil_gold {
                out.anvil_gold = val;
                matched_anvil = true;
                let tag = if count > 1 {
                    format!("{count}{label}+{}G", val)
                } else {
                    format!("{label}+{}G", val)
                };
                out.tags.retain(|t| !t.contains("锻造器"));
                out.tags.push(tag);
            }
        }
    }
    let _ = matched_anvil;

    // 3. Explicit stat bonuses using League shop gold efficiency (only with explicit +/获得/额外 sign!)
    const STAT_RATES: &[(&str, f64, u32)] = &[
        ("攻击力", 35.0, 150),
        ("法术强度", 20.0, 260),
        ("生命值", 2.67, 1500),
        ("护甲", 20.0, 150),
        ("魔法抗性", 20.0, 150),
        ("魔抗", 20.0, 150),
        ("攻击速度", 25.0, 120),
        ("攻速", 25.0, 120),
        ("技能急速", 50.0, 80),
        ("暴击几率", 40.0, 100),
        ("暴击", 40.0, 100),
        ("全能吸血", 38.0, 50),
        ("生命偷取", 38.0, 50),
        ("移动速度", 12.0, 120),
    ];
    let mut stat_sum = 0.0_f64;
    let mut seen_stat_keys: Vec<&str> = Vec::new();
    for &(kw, rate, max_sane) in STAT_RATES {
        let canonical = match kw {
            "魔抗" => "魔法抗性",
            "攻速" => "攻击速度",
            "暴击" => "暴击几率",
            other => other,
        };
        if seen_stat_keys.contains(&canonical) {
            continue;
        }
        for (idx, _) in clean.match_indices(kw) {
            let prefix = &clean[..idx];
            if !has_explicit_plus_or_extra_before(prefix) {
                continue;
            }
            if let Some(n) = extract_number_before(prefix) {
                if n > 0 && n <= max_sane {
                    stat_sum += (n as f64) * rate;
                    seen_stat_keys.push(canonical);
                    break;
                }
            }
        }
    }
    let stat_gold = (stat_sum / 10.0).round() as u32 * 10;
    if stat_gold > 0 {
        out.stat_gold = stat_gold.min(2800);
        out.tags.push(format!("属性+{}G", out.stat_gold));
    }
    out
}

/// Compute total equivalent gold value of an augment:
/// `base_gold_value` (rarity baseline + winrate delta + tactical synergy) +
/// `bonus_gold_value` (deduplicated max across tooltip & card-body OCR for gold/anvils/encounter stats).
pub fn compute_augment_gold_value(
    level: &str,
    effective_win_rate: Option<f64>,
    verdict: &str,
    tooltip: &str,
    card_body_ocr: &str,
) -> (u32, u32, u32, Option<String>) {
    let (rarity_base, per_pct_gold, min_base, max_base) = match level {
        "kPrismatic" => (4200.0_f64, 220.0_f64, 3000.0_f64, 5800.0_f64),
        "kGold" => (2800.0_f64, 170.0_f64, 1950.0_f64, 3950.0_f64),
        "kSilver" => (1800.0_f64, 140.0_f64, 1200.0_f64, 2650.0_f64),
        _ => (2400.0_f64, 150.0_f64, 1400.0_f64, 3600.0_f64),
    };
    let wr_delta_pct = effective_win_rate.map(|wr| (wr - 0.50) * 100.0).unwrap_or(0.0);
    let verdict_adj = match verdict {
        "strong" => 350.0,
        "good" => 180.0,
        "conflict" => -450.0,
        "late_trap" => -850.0,
        _ => 0.0,
    };
    let base_raw = (rarity_base + wr_delta_pct * per_pct_gold + verdict_adj).clamp(min_base, max_base);
    let base_gold = ((base_raw / 50.0).round() as u32) * 50;

    let from_tooltip = parse_bonus_breakdown(tooltip, false);
    let from_ocr = parse_bonus_breakdown(card_body_ocr, true);

    // Take per-category max to avoid double-counting when card OCR echoes tooltip text
    let direct_gold = from_tooltip.direct_gold.max(from_ocr.direct_gold);
    let anvil_gold = from_tooltip.anvil_gold.max(from_ocr.anvil_gold);
    // Prefer OCR encounter stats for extra buffs; only add tooltip stats if not already captured
    let stat_gold = from_ocr.stat_gold.max(from_tooltip.stat_gold);
    let bonus_gold = direct_gold.saturating_add(anvil_gold).saturating_add(stat_gold);

    let mut notes = Vec::new();
    if direct_gold > 0 {
        notes.push(format!("赠金+{}G", direct_gold));
    }
    if anvil_gold > 0 {
        let label = from_ocr
            .tags
            .iter()
            .chain(from_tooltip.tags.iter())
            .find(|t| t.contains("锻造器"))
            .cloned()
            .unwrap_or_else(|| format!("锻造器+{}G", anvil_gold));
        notes.push(label);
    }
    if stat_gold > 0 {
        notes.push(format!("属性+{}G", stat_gold));
    }
    let note = if notes.is_empty() {
        None
    } else {
        Some(notes.join(" · "))
    };

    let total_raw = base_gold.saturating_add(bonus_gold);
    let total_gold = ((total_raw as f64 / 50.0).round() as u32) * 50;
    (total_gold, base_gold, bonus_gold, note)
}
