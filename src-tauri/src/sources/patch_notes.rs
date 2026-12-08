//! Official Tencent LoL CN (`lol.qq.com`) current-patch balance notes fetcher & parser.
//!
//! - Automatically discovers the latest `<major>.<minor>版本更新公告` via `apps.game.qq.com`
//!   (direct CN access, zero proxy required) and parses its official HTML (`UTF-8` / `GB18030`).
//! - Extracts structured Buff (`▲`), Nerf (`▼`), and Mixed Adjustment (`●`) deltas for:
//!   1. General base-kit champion changes (`<h3>英雄</h3>` -> scope `"通用改动"`).
//!   2. KIWI / ARAM: Mayhem champion & augment balance changes (`<h3>海克斯大乱斗</h3>` -> `"海斗专属"` / `"海斗强化"`).
//!   3. Classic ARAM champion balance changes (`<h3>极地大乱斗</h3>` -> `"大乱斗"`).
//! - Explicitly skips Arena (`斗魂竞技场`) and Classic (`经典模式`) sections so unrelated
//!   mode adjustments never pollute KIWI/ARAM/Rift overlays.
//! - Cached locally to `%APPDATA%\LeagueKit\cache\patch-notes-v1.json` (6-hour TTL).

use crate::lcu::now_ms;
use crate::sources::ddragon::DDragonCatalog;
use crate::sources::hex101::AugmentCatalogItem;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

const QQ_PATCH_LIST_URL: &str =
    "https://apps.game.qq.com/cmc/zmMcnTargetContentList?r0=json&page=1&num=25&target=23&source=web_pc";
const QQ_PATCH_FALLBACK_LIST_URL: &str =
    "https://apps.game.qq.com/cmc/zmMcnTargetContentList?r0=json&page=1&num=25&target=24&source=web_pc";
const CACHE_TTL_MS: u64 = 6 * 3600 * 1000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BalanceDirection {
    Buff,
    Nerf,
    Adjust,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PatchChangeLine {
    /// "海斗专属" | "海斗强化" | "大乱斗" | "通用改动"
    pub scope: String,
    /// Human-readable change string with "→" (e.g. "承受伤害：110% → 105%")
    pub text: String,
    pub direction: BalanceDirection,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntityPatchNote {
    pub name: String,
    pub direction: BalanceDirection,
    pub changes: Vec<PatchChangeLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PatchNotesSnapshot {
    pub patch_version: String,
    pub patch_title: String,
    pub published_at: String,
    pub source_url: String,
    pub fetched_at_ms: u64,
    /// Champion balance notes keyed by DDragon numeric `championId`
    pub champions: HashMap<i64, EntityPatchNote>,
    /// KIWI augment balance notes keyed by 101/gtimg numeric `augmentId`
    pub augments: HashMap<u32, EntityPatchNote>,
}

fn cache_path() -> PathBuf {
    let base = dirs::config_dir()
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("LeagueKit")
        .join("cache")
        .join("patch-notes-v1.json")
}

fn read_disk_cache() -> Option<PatchNotesSnapshot> {
    let raw = std::fs::read_to_string(cache_path()).ok()?;
    let snap: PatchNotesSnapshot = serde_json::from_str(&raw).ok()?;
    if snap.patch_version.is_empty() || (snap.champions.is_empty() && snap.augments.is_empty()) {
        return None;
    }
    Some(snap)
}

fn write_disk_cache(snap: &PatchNotesSnapshot) {
    let path = cache_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(snap) {
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, json).is_ok() {
            if path.exists() {
                let _ = std::fs::remove_file(&path);
            }
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

/// Decode official CN HTML bytes: prefer valid UTF-8, otherwise decode as GB18030.
pub fn decode_html_bytes(raw: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(raw) {
        return s.to_string();
    }
    let (cow, _, _) = encoding_rs::GB18030.decode(raw);
    cow.into_owned()
}

/// Extract `<major>.<minor>` from official titles like `"26.23版本更新公告"` (excluding TFT `"云顶之弈"`).
pub fn extract_lol_patch_version(title: &str) -> Option<String> {
    let trimmed = title.trim();
    if trimmed.contains("云顶之弈") || trimmed.contains("金铲铲") || !trimmed.contains("版本更新公告") {
        return None;
    }
    let idx = trimmed.find("版本更新公告")?;
    let prefix = trimmed[..idx].trim();
    // Expect digits '.' digits at the end of prefix (e.g. "26.23" or "LOL 26.23")
    let ver_token = prefix
        .rsplit(|c: char| !c.is_ascii_digit() && c != '.')
        .next()?
        .trim_matches('.');
    let mut parts = ver_token.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;
    if parts.next().is_some() || major == 0 {
        return None;
    }
    Some(format!("{major}.{minor}"))
}

fn decode_entities(s: &str) -> String {
    s.replace("&rArr;", "⇒")
        .replace("&rarr;", "⇒")
        .replace("&#8658;", "⇒")
        .replace("&#8594;", "⇒")
        .replace("&nbsp;", " ")
        .replace("&emsp;", "")
        .replace("&ensp;", " ")
        .replace("&mdash;", "—")
        .replace("&ndash;", "-")
        .replace("&ldquo;", "“")
        .replace("&rdquo;", "”")
        .replace("&lsquo;", "‘")
        .replace("&rsquo;", "’")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
}

/// Strip HTML tags while converting `<br>` tags into `\n` line breaks.
fn html_inner_to_lines(inner: &str) -> String {
    let mut out = String::with_capacity(inner.len());
    let bytes = inner.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let start = i;
            if let Some(rel_end) = inner[start..].find('>') {
                let tag_body = inner[start + 1..start + rel_end].trim();
                let lower = tag_body.to_ascii_lowercase();
                if lower == "br" || lower.starts_with("br ") || lower.starts_with("br/") {
                    out.push('\n');
                }
                i = start + rel_end + 1;
                continue;
            }
        }
        let ch = inner[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    let decoded = decode_entities(&out);
    let mut lines = Vec::new();
    for raw_line in decoded.lines() {
        let collapsed: String = raw_line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !collapsed.is_empty() {
            lines.push(collapsed);
        }
    }
    lines.join("\n")
}

/// Extract ordered `(tag_name, cleaned_text)` blocks for `<h3>`, `<h4>`, `<p>`, `<li>` elements.
fn extract_html_blocks(html: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut pos = 0usize;
    let len = html.len();

    while pos < len {
        let Some(rel_lt) = lower[pos..].find('<') else {
            break;
        };
        let open_start = pos + rel_lt;
        let rest = &lower[open_start + 1..];

        let matched_tag = ["h3", "h4", "p", "li"].iter().copied().find(|t| {
            rest.starts_with(t)
                && rest
                    .as_bytes()
                    .get(t.len())
                    .map(|&b| b == b'>' || b.is_ascii_whitespace() || b == b'/')
                    .unwrap_or(false)
        });

        let Some(tag) = matched_tag else {
            pos = open_start + 1;
            continue;
        };

        let Some(rel_gt) = lower[open_start..].find('>') else {
            break;
        };
        let content_start = open_start + rel_gt + 1;
        let close_needle = format!("</{tag}");
        let Some(rel_close) = lower[content_start..].find(&close_needle) else {
            pos = content_start;
            continue;
        };
        let content_end = content_start + rel_close;
        let inner = &html[content_start..content_end];
        let cleaned = html_inner_to_lines(inner);
        if !cleaned.is_empty() {
            out.push((tag.to_string(), cleaned));
        }

        // Advance past closing `>`
        pos = lower[content_end..]
            .find('>')
            .map(|r| content_end + r + 1)
            .unwrap_or(content_end + close_needle.len());
    }
    out
}

fn normalize_lookup_key(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '·' | '•' | ':' | '：' | '!' | '！' | '-' | '—' | '【' | '】' | '(' | ')' | '（' | '）'))
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn extract_numbers(s: &str) -> Vec<f64> {
    let mut nums = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_digit() {
            let start = i;
            let mut has_dot = false;
            i += 1;
            while i < bytes.len() {
                if bytes[i].is_ascii_digit() {
                    i += 1;
                } else if bytes[i] == b'.' && !has_dot && bytes.get(i + 1).is_some_and(|n| n.is_ascii_digit()) {
                    has_dot = true;
                    i += 1;
                } else {
                    break;
                }
            }
            if let Ok(v) = s[start..i].parse::<f64>() {
                nums.push(v);
            }
        } else {
            i += 1;
        }
    }
    nums
}

/// Deterministically classify a single `before ⇒ after` patch line as Buff, Nerf, or Adjust.
pub fn classify_delta_line(line: &str) -> BalanceDirection {
    let Some((before_raw, after_raw)) = line.split_once('⇒').or_else(|| line.split_once('→')) else {
        return BalanceDirection::Adjust;
    };

    // Label portion precedes the first colon (or the whole before_raw if no colon)
    let label = before_raw
        .split(['：', ':'])
        .next()
        .unwrap_or(before_raw)
        .trim();

    let is_damage_or_gain = label.contains("伤害提升")
        || label.contains("伤害收益")
        || label.contains("伤害加成");
    let inverted = !is_damage_or_gain
        && [
            "承受伤害",
            "冷却时间",
            "冷却",
            "法力消耗",
            "消耗",
            "法力值",
            "能量消耗",
            "生命值消耗",
            "蓄力时间",
            "延迟",
            "飞行时间",
            "施法时间",
            "前摇",
            "自我减速",
            "伤害降低",
            "削减",
        ]
        .iter()
        .any(|k| label.contains(k));

    // Extract numbers ONLY from the value portion after the colon (so "Q2" / "第5次" in label don't pollute)
    let before_val = before_raw
        .split_once(['：', ':'])
        .map(|(_, v)| v)
        .unwrap_or(before_raw);
    let b_nums = extract_numbers(before_val);
    let a_nums = extract_numbers(after_raw);

    if b_nums.is_empty() || a_nums.is_empty() {
        if after_raw.contains("移除") && inverted {
            return BalanceDirection::Buff;
        }
        if after_raw.contains("新增") || after_raw.contains("提升") || after_raw.contains("提高") {
            return if inverted {
                BalanceDirection::Nerf
            } else {
                BalanceDirection::Buff
            };
        }
        if after_raw.contains("降低") || after_raw.contains("减少") {
            return if inverted {
                BalanceDirection::Buff
            } else {
                BalanceDirection::Nerf
            };
        }
        return BalanceDirection::Adjust;
    }

    // If same-length vectors (most common: rank scaling like 80/120/160 -> 80/125/170),
    // check whether any element moved up AND another moved down (true mixed adjustment!).
    let mut any_up = false;
    let mut any_down = false;
    if b_nums.len() == a_nums.len() {
        for (&b, &a) in b_nums.iter().zip(a_nums.iter()) {
            if a - b > 1e-6 {
                any_up = true;
            } else if b - a > 1e-6 {
                any_down = true;
            }
        }
    } else {
        // Different lengths (e.g. "50 - 100% ⇒ 60%", "45/50/55/60/65 ⇒ 45", or added scaling ratio):
        // Compare average of extracted values; if added an extra positive scaling term (e.g. "+150%额外生命值"),
        // count as upward when all leading base values also went up or stayed equal.
        let b_mean = b_nums.iter().sum::<f64>() / b_nums.len() as f64;
        let a_mean = a_nums.iter().sum::<f64>() / a_nums.len() as f64;
        if (a_nums.len() > b_nums.len()
            && b_nums
                .iter()
                .zip(a_nums.iter())
                .all(|(&b, &a)| a + 1e-6 >= b))
            || a_mean - b_mean > 1e-6
        {
            any_up = true;
        } else if b_mean - a_mean > 1e-6 {
            any_down = true;
        }
    }

    match (any_up, any_down) {
        (true, false) => {
            if inverted {
                BalanceDirection::Nerf
            } else {
                BalanceDirection::Buff
            }
        }
        (false, true) => {
            if inverted {
                BalanceDirection::Buff
            } else {
                BalanceDirection::Nerf
            }
        }
        _ => BalanceDirection::Adjust,
    }
}

pub fn aggregate_direction(lines: &[PatchChangeLine]) -> BalanceDirection {
    let mut has_buff = false;
    let mut has_nerf = false;
    let mut has_adjust = false;
    for l in lines {
        match l.direction {
            BalanceDirection::Buff => has_buff = true,
            BalanceDirection::Nerf => has_nerf = true,
            BalanceDirection::Adjust => has_adjust = true,
        }
    }
    if has_adjust || (has_buff && has_nerf) {
        BalanceDirection::Adjust
    } else if has_buff {
        BalanceDirection::Buff
    } else if has_nerf {
        BalanceDirection::Nerf
    } else {
        BalanceDirection::Adjust
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MajorSec {
    None,
    GeneralChampions,
    Kiwi,
    Aram,
    Ignored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SubSec {
    None,
    Heroes,
    Augments,
    Ignored,
}

/// Parse official Tencent CN patch notes HTML into structured champion & augment balance maps.
pub fn parse_cn_patch_notes_html(
    html: &str,
    patch_version: &str,
    patch_title: &str,
    published_at: &str,
    source_url: &str,
    ddragon: &DDragonCatalog,
    augment_catalog: &HashMap<u32, AugmentCatalogItem>,
) -> PatchNotesSnapshot {
    // Build fast normalized lookup indices from authoritative catalogs
    let mut champ_lookup: HashMap<String, (i64, String)> = HashMap::new();
    for c in ddragon.champions.values() {
        let display = if c.title.is_empty() {
            c.name.clone()
        } else {
            c.title.clone()
        };
        let k_name = normalize_lookup_key(&c.name);
        let k_title = normalize_lookup_key(&c.title);
        let k_full = normalize_lookup_key(&format!("{} {}", c.name, c.title));
        let k_rev = normalize_lookup_key(&format!("{} {}", c.title, c.name));
        for k in [k_name, k_title, k_full, k_rev] {
            if !k.is_empty() {
                champ_lookup.entry(k).or_insert((c.id, display.clone()));
            }
        }
    }

    let mut aug_lookup: HashMap<String, (u32, String)> = HashMap::new();
    for item in augment_catalog.values() {
        let k = normalize_lookup_key(&item.name);
        if !k.is_empty() {
            aug_lookup.entry(k).or_insert((item.id, item.name.clone()));
        }
    }

    let resolve_champ = |raw_name: &str| -> Option<(i64, String)> {
        let key = normalize_lookup_key(raw_name);
        if let Some(hit) = champ_lookup.get(&key) {
            return Some(hit.clone());
        }
        // Handle "黑暗之女 安妮" -> try last whitespace token too
        for tok in raw_name.split_whitespace().rev() {
            let tk = normalize_lookup_key(tok);
            if let Some(hit) = champ_lookup.get(&tk) {
                return Some(hit.clone());
            }
        }
        None
    };

    let resolve_aug = |raw_name: &str| -> Option<(u32, String)> {
        let key = normalize_lookup_key(raw_name);
        aug_lookup.get(&key).cloned()
    };

    let blocks = extract_html_blocks(html);
    let mut major = MajorSec::None;
    let mut sub = SubSec::None;
    let mut current_champ: Option<(i64, String)> = None;
    let mut current_aug: Option<(u32, String)> = None;

    let mut champ_changes: HashMap<i64, (String, Vec<PatchChangeLine>)> = HashMap::new();
    let mut aug_changes: HashMap<u32, (String, Vec<PatchChangeLine>)> = HashMap::new();

    for (tag, text) in blocks {
        let first_line = text.lines().next().unwrap_or("").trim();

        if tag == "h3" {
            current_champ = None;
            current_aug = None;
            sub = SubSec::None;
            if first_line == "英雄" {
                major = MajorSec::GeneralChampions;
            } else if first_line.contains("海克斯大乱斗") {
                major = MajorSec::Kiwi;
            } else if first_line.contains("极地大乱斗") {
                major = MajorSec::Aram;
            } else {
                major = MajorSec::Ignored;
            }
            continue;
        }

        match major {
            MajorSec::GeneralChampions => {
                if tag == "h4" {
                    current_champ = resolve_champ(first_line);
                } else if (tag == "p" || tag == "li") && current_champ.is_some() {
                    let (cid, cname) = current_champ.clone().unwrap();
                    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
                    let mut skill_prefix: Option<&str> = None;
                    for line in lines {
                        if line.contains('⇒') {
                            let dir = classify_delta_line(line);
                            let display_line = line.replace(" ⇒ ", " → ").replace('⇒', " → ");
                            let formatted = match skill_prefix {
                                Some(sp) if !display_line.starts_with(sp) => format!("{sp} · {display_line}"),
                                _ => display_line,
                            };
                            let entry = champ_changes
                                .entry(cid)
                                .or_insert_with(|| (cname.clone(), Vec::new()));
                            if !entry.1.iter().any(|x| x.text == formatted) {
                                entry.1.push(PatchChangeLine {
                                    scope: "通用改动".to_string(),
                                    text: formatted,
                                    direction: dir,
                                });
                            }
                        } else if line.chars().count() <= 24
                            && (line.contains(" - ")
                                || line.contains('-')
                                || line == "基础属性"
                                || line.starts_with("被动"))
                        {
                            skill_prefix = Some(line);
                        }
                    }
                }
            }
            MajorSec::Kiwi | MajorSec::Aram => {
                if tag == "h4" {
                    current_champ = None;
                    current_aug = None;
                    if first_line == "英雄" {
                        sub = SubSec::Heroes;
                    } else if first_line == "强化符文" && major == MajorSec::Kiwi {
                        sub = SubSec::Augments;
                    } else {
                        sub = SubSec::Ignored;
                    }
                    continue;
                }

                let scope_label = if major == MajorSec::Kiwi {
                    if sub == SubSec::Augments {
                        "海斗强化"
                    } else {
                        "海斗专属"
                    }
                } else {
                    "大乱斗"
                };

                match sub {
                    SubSec::Heroes => {
                        if tag == "p" && !text.contains('⇒') && first_line.chars().count() <= 20 {
                            current_champ = resolve_champ(first_line);
                        } else if (tag == "li" || tag == "p") && text.contains('⇒') {
                            if let Some((cid, cname)) = current_champ.clone() {
                                for line in text.lines().map(str::trim).filter(|l| l.contains('⇒')) {
                                    let dir = classify_delta_line(line);
                                    let formatted = line.replace('⇒', " → ");
                                    let entry = champ_changes
                                        .entry(cid)
                                        .or_insert_with(|| (cname.clone(), Vec::new()));
                                    // Put mode-specific changes first for faster glance readability
                                    if !entry.1.iter().any(|x| x.text == formatted && x.scope == scope_label) {
                                        entry.1.insert(
                                            0,
                                            PatchChangeLine {
                                                scope: scope_label.to_string(),
                                                text: formatted,
                                                direction: dir,
                                            },
                                        );
                                    }
                                }
                            }
                        }
                    }
                    SubSec::Augments => {
                        if tag == "p" && !text.contains('⇒') && first_line.chars().count() <= 26 {
                            if first_line.starts_with("新增") {
                                current_aug = None;
                            } else {
                                current_aug = resolve_aug(first_line);
                            }
                        } else if (tag == "li" || tag == "p") && text.contains('⇒') {
                            if let Some((aid, aname)) = current_aug.clone() {
                                for line in text.lines().map(str::trim).filter(|l| l.contains('⇒')) {
                                    let dir = classify_delta_line(line);
                                    let formatted = line.replace('⇒', " → ");
                                    let entry = aug_changes
                                        .entry(aid)
                                        .or_insert_with(|| (aname.clone(), Vec::new()));
                                    if !entry.1.iter().any(|x| x.text == formatted) {
                                        entry.1.push(PatchChangeLine {
                                            scope: scope_label.to_string(),
                                            text: formatted,
                                            direction: dir,
                                        });
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    let champions = champ_changes
        .into_iter()
        .filter(|(_, (_, lines))| !lines.is_empty())
        .map(|(id, (name, changes))| {
            let direction = aggregate_direction(&changes);
            (
                id,
                EntityPatchNote {
                    name,
                    direction,
                    changes,
                },
            )
        })
        .collect();

    let augments = aug_changes
        .into_iter()
        .filter(|(_, (_, lines))| !lines.is_empty())
        .map(|(id, (name, changes))| {
            let direction = aggregate_direction(&changes);
            (
                id,
                EntityPatchNote {
                    name,
                    direction,
                    changes,
                },
            )
        })
        .collect();

    PatchNotesSnapshot {
        patch_version: patch_version.to_string(),
        patch_title: patch_title.to_string(),
        published_at: published_at.to_string(),
        source_url: source_url.to_string(),
        fetched_at_ms: now_ms(),
        champions,
        augments,
    }
}

#[derive(Debug, Deserialize)]
struct QqNewsListResp {
    #[serde(default)]
    data: Option<QqNewsListData>,
}

#[derive(Debug, Deserialize)]
struct QqNewsListData {
    #[serde(default)]
    result: Vec<QqNewsListItem>,
}

#[derive(Debug, Deserialize)]
struct QqNewsListItem {
    #[serde(rename = "iDocID", default)]
    doc_id: String,
    #[serde(rename = "sTitle", default)]
    title: String,
    #[serde(rename = "sIdxTime", default)]
    idx_time: String,
}

#[derive(Debug, Deserialize)]
struct QqContentResp {
    #[serde(default)]
    data: Option<QqContentData>,
}

#[derive(Debug, Deserialize)]
struct QqContentData {
    #[serde(default)]
    result: Option<QqContentResult>,
}

#[derive(Debug, Deserialize)]
struct QqContentResult {
    #[serde(rename = "sRedirectURL", default)]
    redirect_url: String,
    #[serde(rename = "sContent", default)]
    content: String,
}

fn extract_json_object(raw: &str) -> &str {
    let start = raw.find('{').unwrap_or(0);
    let end = raw.rfind('}').map(|i| i + 1).unwrap_or(raw.len());
    &raw[start..end]
}

async fn find_latest_cn_patch_announcement(
    client: &Client,
) -> Result<(String, String, String, String), String> {
    let mut last_err = String::new();
    for list_url in [QQ_PATCH_LIST_URL, QQ_PATCH_FALLBACK_LIST_URL] {
        let resp = match client
            .get(list_url)
            .header("User-Agent", "Mozilla/5.0")
            .timeout(Duration::from_secs(12))
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                last_err = format!("HTTP {} ({list_url})", r.status());
                continue;
            }
            Err(e) => {
                last_err = format!("请求版本列表失败：{e}");
                continue;
            }
        };
        let text = match resp.text().await {
            Ok(t) => t,
            Err(e) => {
                last_err = format!("读取版本列表失败：{e}");
                continue;
            }
        };
        let parsed: QqNewsListResp = match serde_json::from_str(extract_json_object(&text)) {
            Ok(p) => p,
            Err(e) => {
                last_err = format!("解析版本列表 JSON 失败：{e}");
                continue;
            }
        };
        if let Some(data) = parsed.data {
            for item in data.result {
                if let Some(ver) = extract_lol_patch_version(&item.title) {
                    if !item.doc_id.is_empty() {
                        let date = item
                            .idx_time
                            .split_whitespace()
                            .next()
                            .unwrap_or("")
                            .to_string();
                        return Ok((item.doc_id, ver, item.title, date));
                    }
                }
            }
        }
    }
    Err(if last_err.is_empty() {
        "未在国服官方公告列表中找到版本更新公告".to_string()
    } else {
        last_err
    })
}

/// Load current-patch champion & augment balance notes from 6h local disk cache or fetch live
/// from Tencent's official `lol.qq.com` patch notes announcement.
pub async fn load_or_fetch_patch_notes(
    client: &Client,
    ddragon: &DDragonCatalog,
    augment_catalog: &HashMap<u32, AugmentCatalogItem>,
    force_refresh: bool,
) -> PatchNotesSnapshot {
    let cached = read_disk_cache();
    if !force_refresh {
        if let Some(ref snap) = cached {
            if now_ms().saturating_sub(snap.fetched_at_ms) < CACHE_TTL_MS {
                return snap.clone();
            }
        }
    }

    if ddragon.champions.is_empty() {
        return cached.unwrap_or_default();
    }

    let Ok((doc_id, patch_ver, patch_title, pub_date)) =
        find_latest_cn_patch_announcement(client).await
    else {
        return cached.unwrap_or_default();
    };

    let detail_url = format!(
        "https://apps.game.qq.com/cmc/zmMcnContentInfo?r0=json&docid={doc_id}&type=0&source=web_pc"
    );
    let detail_resp = match client
        .get(&detail_url)
        .header("User-Agent", "Mozilla/5.0")
        .timeout(Duration::from_secs(12))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r,
        _ => return cached.unwrap_or_default(),
    };
    let detail_txt = match detail_resp.text().await {
        Ok(t) => t,
        Err(_) => return cached.unwrap_or_default(),
    };
    let detail: QqContentResp = match serde_json::from_str(extract_json_object(&detail_txt)) {
        Ok(d) => d,
        Err(_) => return cached.unwrap_or_default(),
    };
    let Some(res) = detail.data.and_then(|d| d.result) else {
        return cached.unwrap_or_default();
    };

    let mut article_url = res.redirect_url.trim().to_string();
    if article_url.is_empty() {
        if let Some(start) = res.content.find("https://lol.qq.com/") {
            let tail = &res.content[start..];
            let end = tail
                .find(|c: char| c.is_whitespace() || c == '<' || c == '"' || c == '\'')
                .unwrap_or(tail.len());
            article_url = tail[..end].to_string();
        }
    }

    let html = if !article_url.is_empty() {
        match client
            .get(&article_url)
            .header("User-Agent", "Mozilla/5.0")
            .timeout(Duration::from_secs(15))
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => match r.bytes().await {
                Ok(b) => decode_html_bytes(&b),
                Err(_) => return cached.unwrap_or_default(),
            },
            _ => return cached.unwrap_or_default(),
        }
    } else if res.content.len() > 200 {
        res.content
    } else {
        return cached.unwrap_or_default();
    };

    let snap = parse_cn_patch_notes_html(
        &html,
        &patch_ver,
        &patch_title,
        &pub_date,
        &article_url,
        ddragon,
        augment_catalog,
    );
    if !snap.champions.is_empty() || !snap.augments.is_empty() {
        write_disk_cache(&snap);
        tracing::info!(
            "Loaded official CN patch {} notes ({} champions, {} augments)",
            snap.patch_version,
            snap.champions.len(),
            snap.augments.len()
        );
        snap
    } else {
        cached.unwrap_or(snap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::ddragon::ChampionMeta;

    fn mock_ddragon() -> DDragonCatalog {
        let mut dd = DDragonCatalog::default();
        for (id, name, title) in [
            (1, "黑暗之女", "安妮"),
            (15, "战争女神", "希维尔"),
            (63, "复仇焰魂", "布兰德"),
            (887, "灵罗娃娃", "格温"),
            (24, "武器大师", "贾克斯"),
            (99, "光辉女郎", "拉克丝"),
            (134, "暗黑元首", "辛德拉"),
            (429, "复仇之矛", "卡莉丝塔"),
        ] {
            dd.champions.insert(
                id,
                ChampionMeta {
                    id,
                    key: format!("C{id}"),
                    name: name.into(),
                    title: title.into(),
                    tags: vec![],
                    icon_url: String::new(),
                },
            );
        }
        dd
    }

    fn mock_augments() -> HashMap<u32, AugmentCatalogItem> {
        let mut m = HashMap::new();
        for (id, name) in [
            (3001, "拯救"),
            (3002, "鼓声暴起 低音轰鸣"),
            (3003, "弹跳蜜蜂"),
        ] {
            m.insert(
                id,
                AugmentCatalogItem {
                    id,
                    name: name.into(),
                    name_en: name.into(),
                    level: "kGold".into(),
                    level_zh: "黄金".into(),
                    tooltip: String::new(),
                    icon_url: String::new(),
                    small_icon_url: String::new(),
                },
            );
        }
        m
    }

    #[test]
    fn extracts_lol_patch_version_and_skips_tft() {
        assert_eq!(
            extract_lol_patch_version("26.23版本更新公告").as_deref(),
            Some("26.23")
        );
        assert!(extract_lol_patch_version("19.1云顶之弈版本更新公告").is_none());
        assert!(extract_lol_patch_version("12月4日周免英雄更新公告").is_none());
    }

    #[test]
    fn classifies_buff_nerf_and_mixed_adjustment_deterministically() {
        assert_eq!(classify_delta_line("承受伤害：110% ⇒ 105%"), BalanceDirection::Buff);
        assert_eq!(classify_delta_line("承受伤害：100% ⇒ 105%"), BalanceDirection::Nerf);
        assert_eq!(classify_delta_line("冷却时间：90秒 ⇒ 50秒"), BalanceDirection::Buff);
        assert_eq!(
            classify_delta_line("冷却时间：15 ⇒ 17 / 16.5 / 16 / 15.5 / 15"),
            BalanceDirection::Nerf
        );
        assert_eq!(classify_delta_line("基础攻击力百分比：50 - 100% ⇒ 60%"), BalanceDirection::Nerf);
        assert_eq!(
            classify_delta_line("伤害：50 - 200 + 50%攻击力 + 30%法术强度 ⇒ 50 - 175 + 40%攻击力 + 25%法术强度"),
            BalanceDirection::Nerf
        );
        // Mixed: rank 1 buffed, rank 5 nerfed -> Adjust (yellow dot)
        assert_eq!(
            classify_delta_line("伤害：50 / 100 ⇒ 60 / 90"),
            BalanceDirection::Adjust
        );
    }

    #[test]
    fn parses_general_kiwi_aram_and_skips_arena() {
        let html = r#"
<h3>英雄</h3>
<h4>黑暗之女 安妮</h4>
<p>R - 提伯斯之怒<br />提伯斯生命值：1150 - 3500 (+50%法术强度) &rArr; 1275 - 4000 (+50%法术强度) (+150%额外生命值)</p>
<h4>暗黑元首 辛德拉</h4>
<p>E - 弱者退散<br />法力消耗：50 &rArr; 60<br />冷却时间：15 &rArr; 17 / 16.5 / 16 / 15.5 / 15</p>
<h3>海克斯大乱斗</h3>
<h4>英雄</h4>
<p>布兰德</p>
<ul><li>承受伤害：110% &rArr; 105%</li></ul>
<p>希维尔</p>
<ul><li>造成伤害：93% &rArr; 95%</li><li>承受伤害：105% &rArr; 100%</li></ul>
<p>格温</p>
<ul><li>承受伤害：100% &rArr; 105%</li></ul>
<p>拉克丝</p>
<ul><li>护盾修正：80% &rArr; 100%</li></ul>
<h4>强化符文</h4>
<p>新增 坚不可破</p>
<p>获得20护甲。</p>
<p>拯救</p>
<ul><li>冷却时间：90秒 &rArr; 50秒</li></ul>
<p>鼓声暴起 低音轰鸣</p>
<ul><li>伤害：50 - 200 + 50%攻击力 + 30%法术强度 &rArr; 50 - 175 + 40%攻击力 + 25%法术强度</li></ul>
<p>弹跳蜜蜂</p>
<ul><li>基础攻击力百分比：50 - 100% &rArr; 60%</li></ul>
<h3>极地大乱斗</h3>
<h4>英雄</h4>
<p>卡莉丝塔</p>
<ul><li>造成伤害：110% &rArr; 105%</li><li>承受伤害：90% &rArr; 100%</li></ul>
<h3>斗魂竞技场</h3>
<h4>英雄</h4>
<p>贾克斯</p>
<ul><li>造成伤害：100% &rArr; 120%</li></ul>
"#;

        let dd = mock_ddragon();
        let augs = mock_augments();
        let snap = parse_cn_patch_notes_html(
            html,
            "26.23",
            "26.23版本更新公告",
            "2026-11-18",
            "https://lol.qq.com/gicp/news/410/37102797.html",
            &dd,
            &augs,
        );

        assert_eq!(snap.champions.get(&1).map(|x| x.direction), Some(BalanceDirection::Buff));
        assert_eq!(snap.champions.get(&134).map(|x| x.direction), Some(BalanceDirection::Nerf));
        assert_eq!(snap.champions.get(&63).map(|x| x.direction), Some(BalanceDirection::Buff));
        assert_eq!(snap.champions.get(&15).map(|x| x.direction), Some(BalanceDirection::Buff));
        assert_eq!(snap.champions.get(&887).map(|x| x.direction), Some(BalanceDirection::Nerf));
        assert_eq!(snap.champions.get(&99).map(|x| x.direction), Some(BalanceDirection::Buff));
        assert_eq!(snap.champions.get(&429).map(|x| x.direction), Some(BalanceDirection::Nerf));
        // Arena section must be skipped -> Jax (24) must NOT appear!
        assert!(!snap.champions.contains_key(&24));

        // Augments
        assert_eq!(snap.augments.get(&3001).map(|x| x.direction), Some(BalanceDirection::Buff));
        assert_eq!(snap.augments.get(&3002).map(|x| x.direction), Some(BalanceDirection::Nerf));
        assert_eq!(snap.augments.get(&3003).map(|x| x.direction), Some(BalanceDirection::Nerf));
    }

    #[tokio::test]
    #[ignore = "live CN official patch notes parser check; run with --ignored --nocapture"]
    async fn live_cn_patch_notes_probe() {
        let client = Client::builder().no_proxy().build().unwrap();
        let dd = crate::sources::ddragon::load_or_fetch_catalog(&client).await;
        let hex = crate::sources::hex101::load_or_fetch_hex_data(&client, false).await;
        let snap = load_or_fetch_patch_notes(&client, &dd, &hex.catalog, true).await;
        println!(
            "Patch {} ({}): {} champions, {} augments",
            snap.patch_version,
            snap.published_at,
            snap.champions.len(),
            snap.augments.len()
        );
        for (id, c) in &snap.champions {
            println!("  CHAMP #{id} {} [{:?}]: {:?}", c.name, c.direction, c.changes);
        }
        for (id, a) in &snap.augments {
            println!("  AUG #{id} {} [{:?}]: {:?}", a.name, a.direction, a.changes);
        }
        assert!(!snap.patch_version.is_empty());
        assert!(snap.champions.len() >= 10);
        assert!(!snap.augments.is_empty());
    }
}
