use super::OcrAugmentSlot;
use crate::sources::ddragon::DDragonCatalog;
use crate::sources::hex101::AugmentCatalogItem;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

/// Normalize augment name / OCR text:
/// - Converts fullwidth ASCII/digits and Unicode Roman numerals (`Ⅰ..Ⅴ`) into canonical ASCII.
/// - Strips whitespace and common punctuation/UI borders.
pub fn normalize_augment_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        let c = match c {
            '\u{FF01}'..='\u{FF5E}' => {
                char::from_u32((c as u32) - 0xFEE0).unwrap_or(c)
            }
            other => other,
        };
        if c.is_whitespace()
            || matches!(
                c,
                '·' | '・'
                    | '•'
                    | '-'
                    | '—'
                    | '–'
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
                    | '\\'
                    | '《'
                    | '》'
                    | '、'
            )
        {
            continue;
        }
        match c {
            'Ⅰ' | 'ⅰ' => out.push('i'),
            'Ⅱ' | 'ⅱ' => out.push_str("ii"),
            'Ⅲ' | 'ⅲ' => out.push_str("iii"),
            'Ⅳ' | 'ⅳ' => out.push_str("iv"),
            'Ⅴ' | 'ⅴ' => out.push('v'),
            _ => {
                for lc in c.to_lowercase() {
                    out.push(lc);
                }
            }
        }
    }
    out
}

fn char_levenshtein(a: &[char], b: &[char]) -> usize {
    if a.is_empty() {
        return b.len();
    }
    if b.is_empty() {
        return a.len();
    }
    let cols = b.len() + 1;
    if cols <= 64 {
        let mut prev = [0usize; 64];
        let mut curr = [0usize; 64];
        for (j, slot) in prev.iter_mut().take(cols).enumerate() {
            *slot = j;
        }
        for (i, &ca) in a.iter().enumerate() {
            curr[0] = i + 1;
            for (j, &cb) in b.iter().enumerate() {
                let cost = usize::from(ca != cb);
                curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
            }
            prev[..cols].copy_from_slice(&curr[..cols]);
        }
        return prev[b.len()];
    }
    let mut prev: Vec<usize> = (0..cols).collect();
    let mut curr = vec![0usize; cols];
    for (i, &ca) in a.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b.len()]
}

/// Directional sliding-window `partial_ratio` (`target` matched inside a longer noisy OCR string `cand`):
/// Rescues cases like `"1珠光户手"` vs `"珠光护手"` where edge UI artifacts and an internal typo
/// occur simultaneously, while preventing short OCR fragments (e.g. `"任务x"`, `"暴击流"`, `"ing"`)
/// from matching longer catalog names.
fn char_partial_ratio(target: &[char], long_cand: &[char]) -> f64 {
    if target.len() < 3 || long_cand.len() <= target.len() {
        return 0.0;
    }
    let s_len = target.len();
    let l_len = long_cand.len();
    let len_ratio = (s_len as f64) / (l_len as f64);
    if len_ratio < 0.50 {
        return 0.0;
    }
    let mut best = 0.0f64;
    // For 3-char targets disallow `s_len - 1` (2-char) windows so 2 shared chars can never false-match.
    let min_win = if s_len <= 3 { s_len } else { s_len - 1 };
    for win_len in min_win..=(s_len + 1) {
        if win_len < 3 || win_len > l_len {
            continue;
        }
        let denom = s_len.max(win_len) as f64;
        for start in 0..=(l_len - win_len) {
            let dist = char_levenshtein(target, &long_cand[start..start + win_len]) as f64;
            let sim = (1.0 - dist / denom).max(0.0);
            if sim > best {
                best = sim;
            }
        }
    }
    // Mild length-ratio damping so full exact matches always outrank noisy partial windows
    best * (0.86 + 0.14 * len_ratio)
}

/// Built-in LeagueKit augment alias / high-frequency OCR confusable map (self-maintained).
/// Keys and values are normalized at load time; optional user overrides can be placed in
/// `%APPDATA%\LeagueKit\augment_aliases.json` (`{ "误认名或简称": "标准强化名" }`).
const BUILTIN_AUGMENT_ALIASES: &[(&str, &str)] = &[
    // Common CN game-font confusables where normalized forms differ from the official title
    ("歌利亚巨入", "歌利亚巨人"),
    ("珠光户手", "珠光护手"),
    ("珠光护干", "珠光护手"),
    ("逃跑计戈", "逃跑计划"),
    ("超凡邪思", "超凡邪恶"),
    ("星界身躯", "星界躯体"),
];

pub fn alias_file_path() -> PathBuf {
    let base = dirs::config_dir()
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("LeagueKit").join("augment_aliases.json")
}

fn augment_alias_map() -> &'static HashMap<String, String> {
    static ALIASES: OnceLock<HashMap<String, String>> = OnceLock::new();
    ALIASES.get_or_init(|| {
        let mut map = HashMap::new();
        for &(k, v) in BUILTIN_AUGMENT_ALIASES {
            let nk = normalize_augment_text(k);
            let nv = normalize_augment_text(v);
            if !nk.is_empty() && !nv.is_empty() {
                map.insert(nk, nv);
            }
        }
        if let Ok(raw) = std::fs::read_to_string(alias_file_path()) {
            if let Ok(extra) = serde_json::from_str::<HashMap<String, String>>(&raw) {
                for (k, v) in extra {
                    let nk = normalize_augment_text(&k);
                    let nv = normalize_augment_text(&v);
                    if !nk.is_empty() && !nv.is_empty() {
                        map.insert(nk, nv);
                    }
                }
            }
        }
        map
    })
}

fn resolve_alias_target(norm: &str) -> Option<&'static str> {
    augment_alias_map().get(norm).map(String::as_str)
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

    let base = 0.65 * lev_sim + 0.35 * dice;
    // Directional partial matching: only allow a longer noisy OCR candidate (`ca`) to contain
    // a shorter catalog target (`cb`), never allowing short noise fragments to match long titles.
    let partial = if ca.len() > cb.len() {
        char_partial_ratio(&cb, &ca)
    } else {
        0.0
    };
    base.max(partial)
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

fn is_label_only(mut text: &str) -> bool {
    while !text.is_empty() {
        let Some(rest) = AUGMENT_CATEGORY_TAG_PILLS
            .iter()
            .chain(["龙魂"].iter())
            .find_map(|tag| text.strip_prefix(*tag))
        else {
            return false;
        };
        text = rest;
    }
    true
}

// Preserve punctuation for resolving collisions between otherwise identical names.
// Chinese OCR can emit both full-width and ASCII punctuation, with spaces in either.
fn title_with_punctuation(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .collect()
}

#[derive(Debug, Clone)]
pub(super) struct AugmentMatch<'a> {
    pub item: &'a AugmentCatalogItem,
    pub score: f64,
    // An icon can break a tie only in favor of a plausible alternative.
    alternatives: Vec<u32>,
    skip_icon: bool,
}

impl<'a> AugmentMatch<'a> {
    pub(super) fn confirmed(item: &'a AugmentCatalogItem, score: f64) -> Self {
        Self {
            item,
            score,
            alternatives: Vec::new(),
            skip_icon: true,
        }
    }

    pub fn needs_icon(&self) -> bool {
        !self.skip_icon && (self.score < 0.85 || !self.alternatives.is_empty())
    }

    pub fn text_before_icon_merge(&self, icon: Option<(u32, f64)>) -> Option<(&'a AugmentCatalogItem, f64)> {
        // Let the existing slot merger use the verified icon even if the normalized
        // text scored 1.0. Unrelated icons still obey the normal confidence checks.
        if icon.is_some_and(|(id, score)| score >= 0.65 && self.alternatives.contains(&id)) {
            return None;
        }
        Some((self.item, self.score))
    }
}

/// Match raw OCR text against the 101/gtimg KIWI augment catalog.
/// Supports multi-line OCR output (prioritizing the title line while still handling
/// wrapped 2-line titles) and strips leaked category tag pills (e.g. "速度 复原力") cleanly.
/// Returns `None` if similarity falls below threshold (0.56) so noise never fabricates a card.
/// Exact punctuation disambiguates normalized titles. An unresolved tie needs visual evidence.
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
    rank_augment_text(raw_text, catalog, allowed_ids, min_score).map(|m| (m.item, m.score))
}

pub(super) fn rank_augment_text<'a>(
    raw_text: &str,
    catalog: &'a HashMap<u32, AugmentCatalogItem>,
    allowed_ids: Option<&[u32]>,
    min_score: f64,
) -> Option<AugmentMatch<'a>> {
    // Build weighted normalized candidates: (normalized_text, candidate_weight)
    let mut candidates: Vec<(String, f64)> = Vec::new();
    let mut push_cand = |norm: String, weight: f64| {
        if is_label_only(&norm) {
            return;
        }
        if !candidates.iter().any(|(c, _)| c == &norm) {
            candidates.push((norm, weight));
        }
    };

    let full_norm = normalize_augment_text(raw_text);
    if is_label_only(&full_norm) {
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
    drop(push_cand);

    // Expand any candidate that hits the built-in or user-configured alias table
    let alias_expansions: Vec<(String, f64)> = candidates
        .iter()
        .filter_map(|(cand, weight)| {
            resolve_alias_target(cand).map(|target| (target.to_string(), (weight * 0.995).min(0.995)))
        })
        .collect();
    for (target, weight) in alias_expansions {
        if !target.is_empty() && !candidates.iter().any(|(c, _)| c == &target) {
            candidates.push((target, weight));
        }
    }

    let literal = title_with_punctuation(raw_text);
    let stripped_literal = strip_trailing_category_pills(&literal);
    let mut hits = Vec::new();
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
            let sim_en = if en_len >= 4 && cand.bytes().any(|b| b.is_ascii_alphabetic()) {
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
        if sim >= min_score {
            let name = title_with_punctuation(&item.name);
            let exact = name == literal || stripped_literal.as_ref() == Some(&name);
            hits.push((item, sim, exact, len_diff));
        }
    }

    hits.sort_unstable_by(|a, b| {
        b.1.total_cmp(&a.1)
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| a.3.cmp(&b.3))
    });
    let &(item, score, exact, diff) = hits.first()?;
    if hits.get(1).is_some_and(|&(_, s, e, d)| (score - s).abs() < 1e-9 && e == exact && d == diff) {
        return None;
    }
    let alternatives = hits[1..]
        .iter()
        .take_while(|hit| score - hit.1 <= 0.04)
        .map(|hit| hit.0.id)
        .collect();
    Some(AugmentMatch {
        item,
        score: (score * 1000.0).round() / 1000.0,
        alternatives,
        skip_icon: false,
    })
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
/// Evaluates both the full normalized text and each OCR line independently (so any stray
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::ddragon::ChampionMeta;

    fn make_aug(id: u32, name: &str, name_en: &str) -> AugmentCatalogItem {
        AugmentCatalogItem {
            id,
            name: name.to_string(),
            name_en: name_en.to_string(),
            level: "kGold".to_string(),
            level_zh: "黄金".to_string(),
            tooltip: String::new(),
            icon_url: String::new(),
            small_icon_url: String::new(),
        }
    }

    #[test]
    fn punctuation_distinguishes_titles_even_with_category_bleed() {
        let cat = HashMap::from([
            (1322, make_aug(1322, "罪恶快感", "GetExcited")),
            (3004, make_aug(3004, "罪恶快感！", "GetJinxed")),
        ]);
        for (raw, expected) in [
            ("罪恶快感", 1322),
            ("罪恶快感！", 3004),
            (" 罪 恶快感 !\n召唤师技能", 3004),
            ("罪恶快感！ 伤害", 3004),
        ] {
            assert_eq!(
                match_augment_from_text(raw, &cat).map(|(m, _)| m.id),
                Some(expected),
                "{raw}"
            );
        }
    }

    #[test]
    fn only_a_plausible_icon_can_override_a_high_scoring_collision() {
        let cat = HashMap::from([
            (1322, make_aug(1322, "罪恶快感", "GetExcited")),
            (3004, make_aug(3004, "罪恶快感！", "GetJinxed")),
            (1, make_aug(1, "无关强化", "")),
        ]);
        let hit = rank_augment_text("罪恶快感", &cat, None, 0.56).unwrap();
        assert!(hit.needs_icon());
        assert_eq!(hit.score, 1.0);
        assert!(hit.text_before_icon_merge(Some((3004, 0.92))).is_none());
        assert_eq!(hit.text_before_icon_merge(Some((1, 0.99))).unwrap().0.id, 1322);
        assert!(!rank_augment_text("无关强化", &cat, None, 0.56).unwrap().needs_icon());
        assert!(match_augment_from_text("罪恶快感?", &cat).is_none());
        assert_eq!(match_augment_from_text_in_subset("罪恶快感?", &cat, Some(&[3004]), 0.34).unwrap().0.id, 3004);
    }

    #[test]
    fn category_labels_alone_are_not_evidence_even_inside_icon_pool() {
        let cat = ["会心防御", "会心治疗", "强力护盾", "关键暴击", "坦克引擎", "炼狱龙魂"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| (i as u32, make_aug(i as u32, name, "")))
            .collect();
        for raw in ["防御", "治疗", "护盾", "暴击", "坦克", "龙魂", "治疗\n护盾", "防御 · 速度"] {
            assert!(match_augment_from_text(raw, &cat).is_none(), "{raw}");
            assert!(match_augment_from_text_in_subset(raw, &cat, Some(&[0, 1, 2, 3, 4, 5]), 0.34).is_none());
        }
        assert_eq!(match_augment_from_text("会心防御 速度", &cat).unwrap().0.id, 0);
        assert_eq!(match_augment_from_text("炼狱龙魂", &cat).unwrap().0.id, 5);
    }

    #[test]
    fn normalize_strips_fullwidth_punctuation_after_width_folding() {
        assert_eq!(normalize_augment_text("质变－棱彩／［测试］"), "质变棱彩测试");
        assert_eq!(normalize_augment_text("任务：钢化你心！"), "任务钢化你心");
        assert_eq!(normalize_augment_text("ＡＢＣ－１２３"), "abc123");
    }

    #[test]
    fn directional_partial_ratio_rescues_noisy_long_ocr_but_rejects_short_fragments() {
        let mut cat = HashMap::new();
        cat.insert(1, make_aug(1, "珠光护手", "Jeweled Gauntlet"));
        cat.insert(2, make_aug(2, "任务：钢化你心", "Quest: Steel Your Heart"));
        cat.insert(3, make_aug(3, "暴击飞弹", "Crit Missile"));
        cat.insert(4, make_aug(4, "冲刺", "Dashing"));

        // Longer noisy OCR string containing edge artifact + 1-char typo still matches
        let hit = match_augment_from_text("1珠光户手", &cat);
        assert_eq!(hit.map(|(m, _)| m.id), Some(1));

        // Short 3-char fragments must NOT false-match longer catalog titles
        assert!(match_augment_from_text("任务x", &cat).is_none());
        assert!(match_augment_from_text("暴击流", &cat).is_none());
        assert!(match_augment_from_text("ing", &cat).is_none());
    }

    #[test]
    fn champion_matcher_rejects_short_prefix_noise() {
        let mut ddragon = DDragonCatalog::default();
        ddragon.champions.insert(
            90,
            ChampionMeta {
                id: 90,
                key: "Malzahar".to_string(),
                name: "虚空先知".to_string(),
                title: "玛尔扎哈".to_string(),
                icon_url: String::new(),
                tags: Vec::new(),
                attack_rating: 0,
                magic_rating: 0,
            },
        );
        assert!(match_champion_from_text("虚空x", &ddragon).is_none());
        assert_eq!(match_champion_from_text("虚空先知", &ddragon).map(|(id, _)| id), Some(90));
    }
}
