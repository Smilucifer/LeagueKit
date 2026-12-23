use super::OcrAugmentSlot;
use crate::sources::ddragon::DDragonCatalog;
use crate::sources::hex101::AugmentCatalogItem;
use std::collections::HashMap;

/// Normalize augment name / OCR text by stripping whitespace and common punctuation.
pub fn normalize_augment_text(raw: &str) -> String {
    raw.chars()
        .filter(|c| {
            !c.is_whitespace()
                && !matches!(
                    c,
                    '·' | '・'
                        | '-'
                        | '—'
                        | '_'
                        | ','
                        | '，'
                        | '.'
                        | '。'
                        | ':'
                        | '：'
                        | '!'
                        | '！'
                        | '?'
                        | '？'
                        | '"'
                        | '\''
                        | '“'
                        | '”'
                        | '('
                        | ')'
                        | '（'
                        | '）'
                        | '【'
                        | '】'
                        | '['
                        | ']'
                        | '|'
                        | '/'
                )
        })
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn char_levenshtein(a: &[char], b: &[char]) -> usize {
    if a.is_empty() {
        return b.len();
    }
    if b.is_empty() {
        return a.len();
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut curr = vec![0usize; b.len() + 1];
    for (i, &ca) in a.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let cost = if ca == cb { 0 } else { 1 };
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b.len()]
}

pub(super) fn text_similarity(a_norm: &str, b_norm: &str) -> f64 {
    if a_norm.is_empty() || b_norm.is_empty() {
        return 0.0;
    }
    if a_norm == b_norm {
        return 1.0;
    }
    let ca: Vec<char> = a_norm.chars().collect();
    let cb: Vec<char> = b_norm.chars().collect();
    let max_len = ca.len().max(cb.len()) as f64;
    let min_len = ca.len().min(cb.len()) as f64;

    if (a_norm.contains(b_norm) || b_norm.contains(a_norm))
        && min_len >= 2.0
        && (min_len / max_len) >= 0.45
    {
        return (0.78 + 0.22 * (min_len / max_len)).min(0.99);
    }

    // When OCR appends trailing tag pills or UI noise after an exact 3+ char augment title
    if a_norm.starts_with(b_norm) && cb.len() >= 3 && (min_len / max_len) >= 0.38 {
        return (0.72 + 0.24 * (min_len / max_len)).min(0.96);
    }

    let dist = char_levenshtein(&ca, &cb) as f64;
    let lev_sim = (1.0 - dist / max_len).max(0.0);

    // Character overlap ratio helps when OCR inserts 1-2 noisy UI symbols around a short Chinese name
    let mut shared = 0usize;
    let mut used = vec![false; cb.len()];
    for &ch in &ca {
        if let Some(pos) = cb.iter().enumerate().find(|&(idx, &c)| !used[idx] && c == ch).map(|(idx, _)| idx) {
            used[pos] = true;
            shared += 1;
        }
    }
    let dice = (2.0 * shared as f64) / ((ca.len() + cb.len()) as f64);

    0.65 * lev_sim + 0.35 * dice
}

/// Known Riot CN KIWI augment category tag pills rendered right below the card title.
/// Ordered longest-first so multi-char tags strip cleanly if OCR bleeds downward into the tag row.
const AUGMENT_CATEGORY_TAG_PILLS: &[&str] = &[
    "召唤师技能",
    "治疗与护盾",
    "攻击速度",
    "移动速度",
    "技能急速",
    "法术强度",
    "攻击力",
    "生命值",
    "复原力",
    "机动性",
    "综合",
    "伤害",
    "速度",
    "防御",
    "控制",
    "增益",
    "金币",
    "治疗",
    "护盾",
    "攻速",
    "暴击",
    "坦克",
    "辅助",
    "随机",
];

pub(super) fn strip_trailing_category_pills(norm: &str) -> Option<String> {
    let mut cur = norm;
    let mut stripped_any = false;
    loop {
        let mut changed = false;
        for &tag in AUGMENT_CATEGORY_TAG_PILLS {
            if let Some(rest) = cur.strip_suffix(tag) {
                if rest.chars().count() >= 2 {
                    cur = rest;
                    stripped_any = true;
                    changed = true;
                    break;
                }
            }
        }
        if !changed {
            break;
        }
    }
    if stripped_any && cur != norm {
        Some(cur.to_string())
    } else {
        None
    }
}

/// Match raw OCR text against the 101/gtimg KIWI augment catalog.
/// Supports multi-line WinRT OCR output (prioritizing the title line while still handling
/// wrapped 2-line titles) and strips leaked category tag pills (e.g. "速度 复原力") cleanly.
/// Returns `None` if similarity falls below threshold (0.56) so noise never fabricates a card.
/// Deterministic tie-breaking on equal scores (smallest length diff, then ascending augment ID).
pub fn match_augment_from_text<'a>(
    raw_text: &str,
    catalog: &'a HashMap<u32, AugmentCatalogItem>,
) -> Option<(&'a AugmentCatalogItem, f64)> {
    match_augment_from_text_in_subset(raw_text, catalog, None, 0.56)
}

/// Match raw OCR text against the augment catalog, optionally restricted to a visual icon
/// candidate pool `allowed_ids` with a custom similarity threshold `min_score`.
pub fn match_augment_from_text_in_subset<'a>(
    raw_text: &str,
    catalog: &'a HashMap<u32, AugmentCatalogItem>,
    allowed_ids: Option<&[u32]>,
    min_score: f64,
) -> Option<(&'a AugmentCatalogItem, f64)> {
    // Build weighted normalized candidates: (normalized_text, candidate_weight)
    let mut candidates: Vec<(String, f64)> = Vec::new();
    let mut push_cand = |norm: String, weight: f64| {
        if norm.is_empty() {
            return;
        }
        if !candidates.iter().any(|(c, _)| c == &norm) {
            candidates.push((norm, weight));
        }
    };

    let full_norm = normalize_augment_text(raw_text);
    if full_norm.is_empty() {
        return None;
    }
    push_cand(full_norm.clone(), 1.0);

    let lines: Vec<String> = raw_text
        .lines()
        .map(normalize_augment_text)
        .filter(|s| !s.is_empty())
        .collect();
    if let Some(first_line) = lines.first() {
        push_cand(first_line.clone(), 0.996);
        if let Some(stripped) = strip_trailing_category_pills(first_line) {
            push_cand(stripped, 0.985);
        }
    }
    if lines.len() >= 2 {
        let two_lines = format!("{}{}", lines[0], lines[1]);
        push_cand(two_lines.clone(), 0.992);
        if let Some(stripped) = strip_trailing_category_pills(&two_lines) {
            push_cand(stripped, 0.985);
        }
    }
    if let Some(stripped_full) = strip_trailing_category_pills(&full_norm) {
        push_cand(stripped_full, 0.985);
    }

    let mut best: Option<(&AugmentCatalogItem, f64, usize)> = None;
    for item in catalog.values() {
        if let Some(pool) = allowed_ids {
            if !pool.contains(&item.id) {
                continue;
            }
        }
        let cn = normalize_augment_text(&item.name);
        let en = normalize_augment_text(&item.name_en);
        let cn_len = cn.chars().count();
        let en_len = en.chars().count();

        let mut item_best: Option<(f64, usize)> = None;
        for (cand, weight) in &candidates {
            let cand_len = cand.chars().count();
            // 1-char candidates only allowed for exact 1-char normalized catalog names (e.g. "邦！" -> "邦")
            if cand_len < 2 {
                if cn_len == 1 && cand == &cn {
                    let sim = *weight;
                    if item_best.map(|(s, _)| sim > s).unwrap_or(true) {
                        item_best = Some((sim, 0));
                    }
                }
                continue;
            }
            let sim_cn = text_similarity(cand, &cn) * weight;
            let sim_en = if en_len >= 4 {
                text_similarity(cand, &en) * weight
            } else {
                0.0
            };
            let (sim, len_diff) = if sim_en > sim_cn {
                (sim_en, cand_len.abs_diff(en_len))
            } else {
                (sim_cn, cand_len.abs_diff(cn_len))
            };
            if item_best
                .map(|(ps, pd)| (sim - ps) > 1e-9 || ((sim - ps).abs() <= 1e-9 && len_diff < pd))
                .unwrap_or(true)
            {
                item_best = Some((sim, len_diff));
            }
        }

        let Some((sim, len_diff)) = item_best else {
            continue;
        };
        let better = match best {
            None => true,
            Some((prev_item, prev_sim, prev_diff)) => {
                (sim - prev_sim) > 1e-9
                    || ((sim - prev_sim).abs() <= 1e-9
                        && (len_diff < prev_diff
                            || (len_diff == prev_diff && item.id < prev_item.id)))
            }
        };
        if better {
            best = Some((item, sim, len_diff));
        }
    }

    match best {
        Some((item, score, _)) if score >= min_score => {
            Some((item, (score * 1000.0).round() / 1000.0))
        }
        _ => None,
    }
}

pub(super) fn empty_ocr_slots(raw_texts: &[String]) -> Vec<OcrAugmentSlot> {
    raw_texts
        .iter()
        .enumerate()
        .map(|(idx, raw)| OcrAugmentSlot {
            slot_index: idx,
            raw_text: raw.clone(),
            matched: false,
            match_confidence: 0.0,
            augment_id: None,
            name: None,
            level: None,
            level_zh: None,
            icon_url: None,
            tooltip: None,
            global_value_tier: None,
            global_win_rate: None,
            global_pick_rate: None,
            hero_rank: None,
            hero_grade: None,
            hero_pick_rate: None,
            verdict: "neutral".to_string(),
            verdict_label: String::new(),
            is_best_pick: false,
            stage_win_rate: None,
            stage_pick_rate: None,
            stage_tier: None,
            stage_sample_count: 0,
            stage_scope: None,
            synergy_reason: if raw.trim().is_empty() {
                "未检测到强化名称".to_string()
            } else {
                format!("识别文本“{}”未命中强化库", raw.trim())
            },
            special_build_hint: None,
            equivalent_gold: 0,
            base_gold_value: 0,
            bonus_gold_value: 0,
            bonus_gold_note: None,
            combo_partner_name: None,
            combo_win_rate: None,
            combo_sample_count: 0,
            personal_games: 0,
            personal_win_rate: None,
        })
        .collect()
}

/// Match raw OCR text from ARAM/KIWI pre-pick Champion Cards («选择你的英雄») against DDragon catalog.
/// Evaluates both the full normalized text and each WinRT OCR line independently (so any stray
/// icon artifact on an adjacent line never degrades the champion name).
/// Matches both localized title/name (e.g. "远古巫灵" and "泽拉斯") with threshold 0.62 and deterministic tie-break.
pub fn match_champion_from_text(raw_text: &str, ddragon: &DDragonCatalog) -> Option<(i64, f64)> {
    if ddragon.champions.is_empty() {
        return None;
    }
    let mut candidates: Vec<(String, f64)> = Vec::new();
    let mut push_cand = |norm: String, weight: f64| {
        if norm.chars().count() < 2 {
            return;
        }
        if !candidates.iter().any(|(c, _)| c == &norm) {
            candidates.push((norm, weight));
        }
    };

    push_cand(normalize_augment_text(raw_text), 1.0);
    for line in raw_text.lines() {
        push_cand(normalize_augment_text(line), 0.996);
    }
    if candidates.is_empty() {
        return None;
    }

    let mut best: Option<(i64, f64, usize)> = None;
    for c in ddragon.champions.values() {
        let n1 = normalize_augment_text(&c.name);
        let n2 = normalize_augment_text(&c.title);
        let n1_len = n1.chars().count();
        let n2_len = n2.chars().count();

        let mut champ_best: Option<(f64, usize)> = None;
        for (cand, weight) in &candidates {
            let cand_len = cand.chars().count();
            let s1 = text_similarity(cand, &n1) * weight;
            let s2 = text_similarity(cand, &n2) * weight;
            let (sim, len_diff) = if s2 > s1 {
                (s2, cand_len.abs_diff(n2_len))
            } else {
                (s1, cand_len.abs_diff(n1_len))
            };
            if champ_best
                .map(|(ps, pd)| (sim - ps) > 1e-9 || ((sim - ps).abs() <= 1e-9 && len_diff < pd))
                .unwrap_or(true)
            {
                champ_best = Some((sim, len_diff));
            }
        }

        let Some((sim, len_diff)) = champ_best else {
            continue;
        };
        let better = match best {
            None => true,
            Some((prev_id, prev_sim, prev_diff)) => {
                (sim - prev_sim) > 1e-9
                    || ((sim - prev_sim).abs() <= 1e-9
                        && (len_diff < prev_diff || (len_diff == prev_diff && c.id < prev_id)))
            }
        };
        if better {
            best = Some((c.id, sim, len_diff));
        }
    }

    match best {
        Some((id, sim, _)) if sim >= 0.62 => Some((id, (sim * 1000.0).round() / 1000.0)),
        _ => None,
    }
}
