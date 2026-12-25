//! On-demand 2026 KIWI Annual Report sync, 13-screen pure-local analytics engine,
//! and lossless vertical PNG slice stitcher (avoids WebView2 16,384px texture limits).

use crate::lcu::matches::{
    fetch_sgp_context, is_tencent_sgp_host, parse_sgp_match_history, probe_tencent_sgp_shard,
    resolve_known_player_sgp_host_async,
};
use crate::lcu::{now_ms, LcuCredentials};
use crate::scoring::{score_match_participants, SingleMatchScore, REMAKE_DURATION_SEC};
use crate::sources::ddragon::{base_item_id, DDragonCatalog};
use crate::sources::hex101::HexDataSnapshot;
use crate::storage::{
    MatchStorage, NormalizedMatch, NormalizedParticipant, ANNUAL_EXTRAS_SCHEMA_VER,
};
use base64::Engine;
use image::{GenericImage, ImageFormat, RgbaImage};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

pub const ANNUAL_MAX_MATCHES: usize = 1000;
pub const ANNUAL_DAILY_DEEP_LIMIT: usize = 5;
const ANNUAL_DEEP_COOLDOWN_MS: i64 = 24 * 60 * 60 * 1000;
const SGP_PAGE_SIZE: usize = 40;
const PAGE_THROTTLE_MS: u64 = 300;
const CST_OFFSET_MS: i64 = 8 * 3600 * 1000;
const ANNUAL_OWNER_KEY_FILE: &str = "annual_owner.key";
const ANNUAL_OWNER_KEY_SALT: &str = "leaguekit:annual:v1:";
const ANNUAL_OWNER_UNLOCK_SHA256: [u8; 32] = [
    0xcd, 0x6e, 0x3e, 0x09, 0x79, 0x40, 0xa0, 0x03, 0xcd, 0x11, 0x2d, 0xcd, 0x79, 0x35, 0x5a,
    0x99, 0x70, 0x2a, 0x29, 0xef, 0x62, 0xc4, 0xd3, 0x28, 0x20, 0xdf, 0xe5, 0x09, 0x45, 0x31,
    0x71, 0x90,
];

fn verify_key_against_digest(raw: &str, expected: &[u8; 32]) -> bool {
    let key = raw.trim();
    if key.is_empty() || key.len() > 256 {
        return false;
    }
    let mut hasher = Sha256::new();
    hasher.update(ANNUAL_OWNER_KEY_SALT.as_bytes());
    hasher.update(key.as_bytes());
    let digest = hasher.finalize();
    let mut diff = 0u8;
    for (a, b) in digest.iter().zip(expected.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// Check whether the local config directory contains a valid owner unlock key,
/// verified against a salted SHA-256 digest without embedding secrets or PII in source.
pub fn is_annual_quota_unlimited() -> bool {
    let Some(path) = dirs::config_dir().map(|d| d.join("LeagueKit").join(ANNUAL_OWNER_KEY_FILE))
    else {
        return false;
    };
    let Ok(meta) = std::fs::metadata(&path) else {
        return false;
    };
    if meta.len() == 0 || meta.len() > 512 {
        return false;
    }
    std::fs::read_to_string(&path)
        .map(|s| verify_key_against_digest(&s, &ANNUAL_OWNER_UNLOCK_SHA256))
        .unwrap_or(false)
}

const GRIEVOUS_BASE_IDS: [u32; 8] = [3123, 3033, 3165, 3916, 3075, 3076, 6609, 3011];
const SERPENT_FANG_BASE_ID: u32 = 6695;
const HEARTSTEEL_BASE_ID: u32 = 3084;
const JEWELED_GAUNTLET_AUG_ID: u32 = 1048;
const STEEL_YOUR_HEART_AUG_ID: u32 = 1152;
const FLASH_SPELL_ID: u32 = 4;
const SNOWBALL_SPELL_ID: u32 = 32;

// ---------------------------------------------------------------------------
// Date / Calendar Utilities (Asia/Shanghai UTC+8, zero external chrono dep)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CstDateTime {
    year: i32,
    month: u32,   // 1..=12
    day: u32,     // 1..=31
    weekday: u32, // 0=Mon..=6=Sun
    hour: u32,    // 0..=23
    minute: u32,  // 0..=59
}

fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = (y as i64) - if m <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400) as u64;
    let m = m as u64;
    let d = d as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (year, m as u32, d as u32)
}

fn ms_to_cst(epoch_ms: i64) -> CstDateTime {
    let local_sec = (epoch_ms + CST_OFFSET_MS).div_euclid(1000);
    let days = local_sec.div_euclid(86_400);
    let rem = local_sec.rem_euclid(86_400) as u32;
    let (year, month, day) = civil_from_days(days);
    // 1970-01-01 was Thursday (index 3 when Mon=0)
    let weekday = (days + 3).rem_euclid(7) as u32;
    CstDateTime {
        year,
        month,
        day,
        weekday,
        hour: rem / 3600,
        minute: (rem % 3600) / 60,
    }
}

pub fn year_range_cst_ms(year: i32) -> (i64, i64) {
    let start_days = days_from_civil(year, 1, 1);
    let end_days = days_from_civil(year + 1, 1, 1);
    (
        start_days * 86_400_000 - CST_OFFSET_MS,
        end_days * 86_400_000 - CST_OFFSET_MS,
    )
}

pub fn today_day_key_cst(now_epoch_ms: i64) -> String {
    let dt = ms_to_cst(now_epoch_ms);
    format!("{:04}-{:02}-{:02}", dt.year, dt.month, dt.day)
}

pub fn current_year_cst(now_epoch_ms: i64) -> i32 {
    ms_to_cst(now_epoch_ms).year
}

fn fmt_mmdd(dt: CstDateTime) -> String {
    format!("{:02}.{:02}", dt.month, dt.day)
}

fn fmt_ymd_dot(dt: CstDateTime) -> String {
    format!("{:04}.{:02}.{:02}", dt.year, dt.month, dt.day)
}

fn fmt_month_day_zh(dt: CstDateTime) -> String {
    format!("{}月{}日", dt.month, dt.day)
}

fn weekday_zh(w: u32) -> &'static str {
    match w {
        0 => "周一",
        1 => "周二",
        2 => "周三",
        3 => "周四",
        4 => "周五",
        5 => "周六",
        _ => "周日",
    }
}

// ---------------------------------------------------------------------------
// IPC DTOs (strictly camelCase, aligned with frontend TypeScript types)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualReportStatus {
    pub puuid: String,
    pub year: i32,
    pub local_games: usize,
    pub upgraded_games: usize,
    pub last_sync_ms: Option<i64>,
    pub last_deep_sync_ms: Option<i64>,
    pub deep_sync_cooldown_remaining_sec: u64,
    pub today_deep_sync_used: usize,
    pub daily_deep_sync_limit: usize,
    pub can_deep_sync_today: bool,
    pub quota_unlimited: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualSyncProgressEvent {
    pub puuid: String,
    pub year: i32,
    pub stage: String,
    pub pages_fetched: usize,
    pub synced_new_or_upgraded: usize,
    pub in_year_count: usize,
    pub earliest_date: Option<String>,
    pub pct: u8,
    pub done: bool,
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualSyncMeta {
    pub mode: String, // "deep" | "incremental" | "cache_only" | "quota_limited" | "cancelled" | "offline"
    pub synced_count: usize,
    pub quota_limited: bool,
    pub quota_unlimited: bool,
    pub cancelled: bool,
    pub hit_match_cap: bool,
    pub notice: Option<String>,
    pub today_deep_sync_used: usize,
    pub daily_deep_sync_limit: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualChampBrief {
    pub id: i64,
    pub key: String,
    pub name: String,
    pub icon_url: String,
    pub splash_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualAugmentItem {
    pub id: u32,
    pub name: String,
    pub level: String, // "kPrismatic" | "kGold" | "kSilver"
    pub icon_url: String,
    pub games: usize,
    pub win_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualMonthlyPoint {
    pub month: u32,
    pub games: usize,
    pub wins: usize,
    pub win_rate: f64,
    pub avg_score: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualOverview {
    pub games: usize,
    pub wins: usize,
    pub win_rate: f64,
    pub total_hours: f64,
    pub kda: f64,
    pub penta: u32,
    pub quadra: u32,
    pub triple: u32,
    pub double: u32,
    pub max_win_streak: usize,
    pub date_range: String,
    pub avg_score: Option<f64>,
    pub avg_kp: Option<f64>,
    pub low_sample: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualRhythmSection {
    pub session_count: usize,
    pub end_on_win_pct: u32,
    pub stubborn_win_sessions: usize,
    pub busiest_day: String,
    pub busiest_games: usize,
    pub busiest_hours: f64,
    pub monthly: Vec<AnnualMonthlyPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualMmrSection {
    pub est_mmr: Option<i32>,
    pub tier_label: String,
    pub tier_step_index: usize, // 0..=8
    pub ranked_pool_size: usize,
    pub pool_percentile: Option<u32>,
    pub best_form_month: Option<u32>,
    pub best_form_score: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LatestWinBrief {
    pub time_str: String,
    pub champ_name: String,
    pub kda: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualScheduleSection {
    pub hourly: Vec<usize>, // len 24
    pub peak_hour: u32,
    pub peak_hour_games: usize,
    pub late_night_games: usize,
    pub best_weekday: String,
    pub best_weekday_wr: u32,
    pub latest_win: Option<LatestWinBrief>,
    pub dead_hours: f64,
    pub dead_movies: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContrastChampCard {
    pub champ: AnnualChampBrief,
    pub games: usize,
    pub wins: usize,
    pub win_rate: f64,
    pub avg_kda: f64,
    pub avg_score: Option<f64>,
    pub best_kda: String,
    pub best_date: String,
    pub best_score: Option<f64>,
    pub top_augments: Vec<AnnualAugmentItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualChampContrastSection {
    pub top: Option<ContrastChampCard>,
    pub carry: Option<ContrastChampCard>,
    pub trap: Option<ContrastChampCard>,
    pub headline_kicker: String,
    pub same_as_carry: bool,
    pub min_sample_threshold: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualAugmentsSection {
    pub favorite: Option<AnnualAugmentItem>,
    pub prismatic_pct: u32,
    pub gold_pct: u32,
    pub silver_pct: u32,
    pub best: Vec<AnnualAugmentItem>,
    pub worst: Vec<AnnualAugmentItem>,
    pub min_sample_threshold: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualItemUsage {
    pub id: u32,
    pub name: String,
    pub icon_url: String,
    pub games: usize,
    pub win_rate: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualPlaystyleSpotlight {
    pub mode: String,   // "dmg" | "hs" | "tank"
    pub accent: String, // "gold" | "emerald" | "sky"
    pub games: usize,
    pub sample_games: usize,
    pub win_rate: f64,
    pub title_suffix: String,
    pub metric_label: String,
    pub compare_badge: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualRoleStat {
    pub role: String,
    pub games: usize,
    pub share_pct: f64,
    pub win_rate: f64,
    pub avg_score: f64,
    pub avg_kp: f64,
    pub primary_metric_text: String,
    pub top_champs: Vec<String>,
    pub tag: Option<String>,
    pub tag_tone: Option<String>, // "emerald" | "gold" | "rose"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualPlaystyleSection {
    pub persona_title: String,
    pub persona_subtitle: String,
    pub dmg_top_games: usize,
    pub dmg_top_wr: f64,
    pub rel_dmg_pct: i32,
    pub rel_tank_pct: i32,
    pub rel_death_pct: i32,
    pub spotlight: AnnualPlaystyleSpotlight,
    pub roles: Vec<AnnualRoleStat>,
    pub top_items: Vec<AnnualItemUsage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuirkDossierEntry {
    pub badge: String,
    pub tone: String, // "red" | "gold" | "emerald"
    pub stat_text: String,
    pub copy: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualQuirksSection {
    pub stamp: String,
    pub headline: String,
    pub entries: Vec<QuirkDossierEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SingleMatchRecord {
    pub value: f64,
    pub display_value: String,
    pub champ_name: String,
    pub date: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BestMatchHighlight {
    pub champ: AnnualChampBrief,
    pub kda: String,
    pub date: String,
    pub score: f64,
    pub win: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualHighlightsSection {
    pub best_game: Option<BestMatchHighlight>,
    pub max_kills: Option<SingleMatchRecord>,
    pub max_dmg: Option<SingleMatchRecord>,
    pub max_tank: Option<SingleMatchRecord>,
    pub max_assists: Option<SingleMatchRecord>,
    pub max_ally_hs: Option<SingleMatchRecord>,
    pub max_turret: Option<SingleMatchRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualClutchSection {
    pub upgraded_games: usize,
    pub total_games: usize,
    pub max_crit: Option<SingleMatchRecord>,
    pub longest_life_sec: u32,
    pub longest_life_champ: String,
    pub longest_life_date: String,
    pub survived_single_digit_hp: u32,
    pub survived_three_immobilizes: u32,
    pub max_three_immobilizes_in_game: u32,
    pub outnumbered_kills: u32,
    pub max_outnumbered_in_game: u32,
    pub multikills_after_flash: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualMechanicsSection {
    pub upgraded_games: usize,
    pub snowballs_hit: u32,
    pub snowball_games: usize,
    pub avg_snowballs_per_game: f64,
    pub skillshots_dodged: u32,
    pub flawless_aces: u32,
    pub solo_kills: u32,
    pub total_cc_min: f64,
    pub q_casts: u64,
    pub w_casts: u64,
    pub e_casts: u64,
    pub r_casts: u64,
    pub flash_key: String,
    pub flash_key_games: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SquadPersonStat {
    pub name: String,
    pub games: usize,
    pub win_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopDuoCard {
    pub name: String,
    pub games: usize,
    pub win_rate: f64,
    pub fav_champ: Option<AnnualChampBrief>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FearedEnemyChamp {
    pub champ: AnnualChampBrief,
    pub games: usize,
    pub win_rate: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualSocialSection {
    pub party_pct: u32,
    pub duo1: Option<TopDuoCard>,
    pub duo2: Option<SquadPersonStat>,
    pub lucky_stranger: Option<SquadPersonStat>,
    pub nemesis: Option<SquadPersonStat>,
    pub feared_champs: Vec<FearedEnemyChamp>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualReportPayload {
    pub year: i32,
    pub puuid: String,
    pub game_name: String,
    pub tag_line: String,
    pub cover_champ: Option<AnnualChampBrief>,
    pub sync_meta: AnnualSyncMeta,
    pub overview: AnnualOverview,
    pub rhythm: AnnualRhythmSection,
    pub mmr: AnnualMmrSection,
    pub schedule: AnnualScheduleSection,
    pub champs: AnnualChampContrastSection,
    pub augments: AnnualAugmentsSection,
    pub playstyle: AnnualPlaystyleSection,
    pub quirks: AnnualQuirksSection,
    pub highlights: AnnualHighlightsSection,
    pub clutch: AnnualClutchSection,
    pub mechanics: AnnualMechanicsSection,
    pub social: AnnualSocialSection,
}

// ---------------------------------------------------------------------------
// 1. Status & On-Demand Sync (40 matches/page, max 1000, cancel-safe, 3-tier quota)
// ---------------------------------------------------------------------------

pub fn inspect_annual_status(storage: &MatchStorage, puuid: &str, year: i32) -> AnnualReportStatus {
    let now = now_ms() as i64;
    let day_key = today_day_key_cst(now);
    let (start_ms, end_ms) = year_range_cst_ms(year);
    let meta_rows = storage
        .list_player_year_match_meta(
            puuid,
            &[2400, 3270],
            start_ms,
            end_ms,
            REMAKE_DURATION_SEC,
            ANNUAL_MAX_MATCHES,
        )
        .unwrap_or_default();

    let local_games = meta_rows.len();
    let upgraded_games = meta_rows.iter().filter(|(_, _, upg)| *upg).count();

    let quota = storage.get_annual_sync_quota(&day_key, puuid, year);
    let quota_unlimited = is_annual_quota_unlimited();
    let cooldown_rem = if quota_unlimited {
        0
    } else {
        quota
            .last_deep_sync_ms
            .map(|ts| ((ts + ANNUAL_DEEP_COOLDOWN_MS) - now).max(0) as u64 / 1000)
            .unwrap_or(0)
    };
    let can_deep_sync_today = quota_unlimited
        || quota.already_counted_today
        || quota.today_deep_sync_players < ANNUAL_DAILY_DEEP_LIMIT;

    AnnualReportStatus {
        puuid: puuid.to_string(),
        year,
        local_games,
        upgraded_games,
        last_sync_ms: quota.last_sync_ms,
        last_deep_sync_ms: quota.last_deep_sync_ms,
        deep_sync_cooldown_remaining_sec: cooldown_rem,
        today_deep_sync_used: quota.today_deep_sync_players,
        daily_deep_sync_limit: ANNUAL_DAILY_DEEP_LIMIT,
        can_deep_sync_today,
        quota_unlimited,
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn sync_annual_kiwi_matches(
    app: &AppHandle,
    lcu_http: &Client,
    sgp_http: &Client,
    creds: Option<&LcuCredentials>,
    storage: Arc<MatchStorage>,
    cancel_flag: &AtomicBool,
    puuid: &str,
    is_self: bool,
    year: i32,
    force_deep_rescan: bool,
    cache_only: bool,
) -> AnnualSyncMeta {
    let now = now_ms() as i64;
    let day_key = today_day_key_cst(now);
    let (start_ms, end_ms) = year_range_cst_ms(year);
    let (quota, quota_unlimited) = {
        let st = Arc::clone(&storage);
        let dk = day_key.clone();
        let pid = puuid.to_string();
        tokio::task::spawn_blocking(move || {
            (
                st.get_annual_sync_quota(&dk, &pid, year),
                is_annual_quota_unlimited(),
            )
        })
        .await
        .unwrap_or_default()
    };

    let emit_prog = |stage: &str,
                     pages: usize,
                     synced: usize,
                     in_year: usize,
                     earliest: Option<String>,
                     pct: u8,
                     done: bool,
                     notice: Option<String>| {
        let _ = app.emit(
            "annual-report:progress",
            AnnualSyncProgressEvent {
                puuid: puuid.to_string(),
                year,
                stage: stage.to_string(),
                pages_fetched: pages,
                synced_new_or_upgraded: synced,
                in_year_count: in_year,
                earliest_date: earliest,
                pct,
                done,
                notice,
            },
        );
    };

    if cache_only {
        emit_prog("使用本地缓存生成报告", 0, 0, 0, None, 100, true, None);
        return AnnualSyncMeta {
            mode: "cache_only".to_string(),
            synced_count: 0,
            quota_limited: false,
            quota_unlimited,
            cancelled: false,
            hit_match_cap: false,
            notice: None,
            today_deep_sync_used: quota.today_deep_sync_players,
            daily_deep_sync_limit: ANNUAL_DAILY_DEEP_LIMIT,
        };
    }

    let Some(creds) = creds else {
        let msg = "尚未连接英雄联盟客户端，已直接使用本地已存战绩生成报告".to_string();
        emit_prog("客户端未连接", 0, 0, 0, None, 100, true, Some(msg.clone()));
        return AnnualSyncMeta {
            mode: "offline".to_string(),
            synced_count: 0,
            quota_limited: false,
            quota_unlimited,
            cancelled: false,
            hit_match_cap: false,
            notice: Some(msg),
            today_deep_sync_used: quota.today_deep_sync_players,
            daily_deep_sync_limit: ANNUAL_DAILY_DEEP_LIMIT,
        };
    };

    let existing_meta = {
        let st = Arc::clone(&storage);
        let pid = puuid.to_string();
        tokio::task::spawn_blocking(move || {
            st.list_player_year_match_meta(
                &pid,
                &[2400, 3270],
                start_ms,
                end_ms,
                REMAKE_DURATION_SEC,
                ANNUAL_MAX_MATCHES,
            )
            .unwrap_or_default()
        })
        .await
        .unwrap_or_default()
    };
    let upgraded_ids: HashSet<i64> = existing_meta
        .iter()
        .filter(|(_, _, upg)| *upg)
        .map(|(gid, _, _)| *gid)
        .collect();

    // Determine incremental vs deep sync (auto-trigger backfill when cached matches lag behind current schema_ver)
    // Treat a historical deep sync that yielded 0 local matches as incomplete so cross-shard/empty misses self-heal
    let has_done_deep_before = quota.last_deep_sync_ms.is_some() && !existing_meta.is_empty();
    let needs_schema_upgrade =
        !existing_meta.is_empty() && upgraded_ids.len() < existing_meta.len();
    let cooldown_active = if quota_unlimited {
        false
    } else {
        quota
            .last_deep_sync_ms
            .map(|ts| now - ts < ANNUAL_DEEP_COOLDOWN_MS)
            .unwrap_or(false)
    };
    let want_deep =
        !has_done_deep_before || needs_schema_upgrade || (force_deep_rescan && !cooldown_active);

    if want_deep
        && !quota_unlimited
        && !needs_schema_upgrade
        && !quota.already_counted_today
        && quota.today_deep_sync_players >= ANNUAL_DAILY_DEEP_LIMIT
    {
        let msg = format!(
            "今日深度全量拉取已达 {}/{} 位玩家上限（保护 SGP 防限流），已基于本地已存数据生成报告",
            quota.today_deep_sync_players, ANNUAL_DAILY_DEEP_LIMIT
        );
        emit_prog(
            "达到今日深度拉取配额",
            0,
            0,
            existing_meta.len(),
            None,
            100,
            true,
            Some(msg.clone()),
        );
        return AnnualSyncMeta {
            mode: "quota_limited".to_string(),
            synced_count: 0,
            quota_limited: true,
            quota_unlimited: false,
            cancelled: false,
            hit_match_cap: false,
            notice: Some(msg),
            today_deep_sync_used: quota.today_deep_sync_players,
            daily_deep_sync_limit: ANNUAL_DAILY_DEEP_LIMIT,
        };
    }

    emit_prog(
        if want_deep {
            "正在连接 SGP 并回填全年海斗扩展数据..."
        } else {
            "正在增量同步最新海斗对局..."
        },
        0,
        0,
        existing_meta.len(),
        None,
        6,
        false,
        None,
    );

    let Some((sgp_host, sgp_token, _region)) = fetch_sgp_context(lcu_http, creds).await else {
        let msg = "SGP 通道暂时不可用，已直接使用本地已存战绩生成报告".to_string();
        emit_prog("SGP 通道不可用", 0, 0, existing_meta.len(), None, 100, true, Some(msg.clone()));
        return AnnualSyncMeta {
            mode: "offline".to_string(),
            synced_count: 0,
            quota_limited: false,
            quota_unlimited,
            cancelled: false,
            hit_match_cap: false,
            notice: Some(msg),
            today_deep_sync_used: quota.today_deep_sync_players,
            daily_deep_sync_limit: ANNUAL_DAILY_DEEP_LIMIT,
        };
    };

    let mut synced_total: usize = 0;
    let mut pages_fetched: usize = 0;
    let mut in_year_valid_seen: HashSet<i64> = existing_meta.iter().map(|(gid, _, _)| *gid).collect();
    let mut earliest_ms: Option<i64> = existing_meta.first().map(|(_, cms, _)| *cms);
    let mut cancelled = false;
    let mut hit_cap = false;
    let mut transport_aborted = false;
    let mut rate_limited_notice: Option<String> = None;

    // Fetch q_2400 (primary KIWI, up to 25 pages = 1000) and q_3270 (secondary KIWI, up to 5 pages = 200)
    let tags: [(&str, usize); 2] = [("q_2400", 25), ("q_3270", 5)];
    let mut active_sgp_host = if is_self {
        sgp_host
    } else {
        resolve_known_player_sgp_host_async(&storage, puuid, sgp_host).await
    };
    let mut tried_cross_shard_probe = is_self;

    'shard_loop: loop {
        'outer: for (tag, max_pages) in tags {
        for page in 0..max_pages {
            if cancel_flag.load(Ordering::Relaxed) {
                cancelled = true;
                break 'outer;
            }

            let offset = page * SGP_PAGE_SIZE;
            let url = format!(
                "{active_sgp_host}/match-history-query/v1/products/lol/player/{puuid}/SUMMARY?startIndex={offset}&count={SGP_PAGE_SIZE}&tag={tag}"
            );

            // Gentle inter-page throttle to protect user's SGP token from 429
            if pages_fetched > 0 {
                tokio::time::sleep(Duration::from_millis(PAGE_THROTTLE_MS)).await;
            }
            if cancel_flag.load(Ordering::Relaxed) {
                cancelled = true;
                break 'outer;
            }

            let mut parsed_page: Option<Vec<NormalizedMatch>> = None;
            for attempt in 0..3u32 {
                match sgp_http
                    .get(&url)
                    .header("Authorization", format!("Bearer {sgp_token}"))
                    .send()
                    .await
                {
                    Ok(resp) if resp.status().is_success() => {
                        match resp.bytes().await {
                            Ok(raw_bytes) => {
                                match tokio::task::spawn_blocking(move || {
                                    let _prio = crate::ocr::BgThreadPriorityGuard::enter();
                                    let val: serde_json::Value = serde_json::from_slice(&raw_bytes)
                                        .map_err(|e| format!("JSON parse error: {e}"))?;
                                    Ok::<_, String>(parse_sgp_match_history(&val))
                                })
                                .await
                                {
                                    Ok(Ok(games)) => {
                                        parsed_page = Some(games);
                                    }
                                    Ok(Err(e)) => {
                                        tracing::warn!(
                                            "Annual SGP page parse failed ({tag} offset={offset}): {e}"
                                        );
                                        transport_aborted = true;
                                    }
                                    Err(e) => {
                                        tracing::warn!(
                                            "Annual SGP parse task join error ({tag} offset={offset}): {e}"
                                        );
                                        transport_aborted = true;
                                    }
                                }
                            }
                            Err(e) => {
                                tracing::warn!(
                                    "Annual SGP response body read failed ({tag} offset={offset}): {e}"
                                );
                                transport_aborted = true;
                            }
                        }
                        break;
                    }
                    Ok(resp) if resp.status().as_u16() == 429 => {
                        if attempt < 2 {
                            let wait_ms = if attempt == 0 { 1200 } else { 2500 };
                            emit_prog(
                                "触发 SGP 限流保护，正在自动退避重试...",
                                pages_fetched,
                                synced_total,
                                in_year_valid_seen.len(),
                                earliest_ms.map(|ms| fmt_ymd_dot(ms_to_cst(ms))),
                                ((pages_fetched * 4).min(90)) as u8,
                                false,
                                None,
                            );
                            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                            if cancel_flag.load(Ordering::Relaxed) {
                                cancelled = true;
                                break 'outer;
                            }
                        } else {
                            rate_limited_notice = Some(
                                "SGP 触发限流，已保留已同步的局部战绩生成报告，稍后可再补齐"
                                    .to_string(),
                            );
                            break 'outer;
                        }
                    }
                    _ => {
                        transport_aborted = true;
                        break;
                    }
                }
            }

            let Some(parsed) = parsed_page else {
                break;
            };
            pages_fetched += 1;

            let page_len = parsed.len();
            if page_len == 0 {
                break;
            }

            let mut to_upsert = Vec::new();
            let mut pending_upsert_valid_ids = Vec::new();
            let mut reached_before_year = false;
            let mut saw_in_year_valid = false;
            let mut all_already_upgraded = true;

            for m in parsed {
                if m.game_creation_ms < start_ms {
                    reached_before_year = true;
                    continue;
                }
                if m.game_creation_ms >= end_ms {
                    continue;
                }
                if earliest_ms.map(|e| m.game_creation_ms < e).unwrap_or(true) {
                    earliest_ms = Some(m.game_creation_ms);
                }
                let is_valid_duration = m.game_duration_sec >= REMAKE_DURATION_SEC;
                if is_valid_duration {
                    saw_in_year_valid = true;
                }
                if !upgraded_ids.contains(&m.game_id) {
                    if is_valid_duration {
                        all_already_upgraded = false;
                        pending_upsert_valid_ids.push(m.game_id);
                    }
                    to_upsert.push(m);
                } else if want_deep && force_deep_rescan {
                    // Explicit deep rescan refreshes records too
                    if is_valid_duration {
                        pending_upsert_valid_ids.push(m.game_id);
                    }
                    to_upsert.push(m);
                } else if is_valid_duration {
                    in_year_valid_seen.insert(m.game_id);
                }
            }

            if !to_upsert.is_empty() {
                let batch_len = to_upsert.len();
                let fetched_ts = now_ms() as i64;
                let st = Arc::clone(&storage);
                let res = tokio::task::spawn_blocking(move || {
                    let _prio = crate::ocr::BgThreadPriorityGuard::enter();
                    st.upsert_matches_batch(&to_upsert, fetched_ts)
                })
                .await;
                match res {
                    Ok(Ok(_)) => {
                        synced_total += batch_len;
                        for gid in pending_upsert_valid_ids {
                            in_year_valid_seen.insert(gid);
                        }
                    }
                    Ok(Err(e)) => {
                        tracing::warn!(
                            "Annual SQLite batch upsert failed ({tag} offset={offset}): {e}"
                        );
                        transport_aborted = true;
                        break 'outer;
                    }
                    Err(e) => {
                        tracing::warn!(
                            "Annual SQLite batch upsert join error ({tag} offset={offset}): {e}"
                        );
                        transport_aborted = true;
                        break 'outer;
                    }
                }
            }

            let pct = if want_deep {
                (10 + (pages_fetched * 3).min(82)) as u8
            } else {
                (25 + (pages_fetched * 20).min(65)) as u8
            };
            emit_prog(
                &format!(
                    "正在同步 {tag} 第 {} 页 · 本年已收集 {} 场有效局",
                    page + 1,
                    in_year_valid_seen.len()
                ),
                pages_fetched,
                synced_total,
                in_year_valid_seen.len(),
                earliest_ms.map(|ms| fmt_ymd_dot(ms_to_cst(ms))),
                pct,
                false,
                None,
            );

            if reached_before_year || page_len < SGP_PAGE_SIZE {
                break;
            }
            if !want_deep && saw_in_year_valid && all_already_upgraded {
                break;
            }
            if in_year_valid_seen.len() >= ANNUAL_MAX_MATCHES
                && (page + 1) * SGP_PAGE_SIZE >= ANNUAL_MAX_MATCHES
            {
                hit_cap = true;
                break 'outer;
            }
        }
        }

        // Tencent cross-shard auto-discovery: if active shard yielded 0 valid in-year KIWI matches,
        // probe remaining CN shards (including local shard when a stale cached shard returned empty)
        if !tried_cross_shard_probe
            && !cancelled
            && rate_limited_notice.is_none()
            && !transport_aborted
            && in_year_valid_seen.is_empty()
            && is_tencent_sgp_host(sgp_host)
        {
            tried_cross_shard_probe = true;
            emit_prog(
                "本大区未找到该玩家海斗对局，正在自动探测其他国服大区...",
                pages_fetched,
                synced_total,
                0,
                None,
                12,
                false,
                None,
            );
            let scope_key = format!("annual:{year}");
            let probe = probe_tencent_sgp_shard(
                sgp_http,
                &sgp_token,
                puuid,
                active_sgp_host,
                &[Some("q_2400"), Some("q_3270")],
                Some(start_ms),
                &scope_key,
                Some(cancel_flag),
            )
            .await;
            if probe.cancelled {
                cancelled = true;
                break 'shard_loop;
            }
            if let Some((alt_host, alt_shard)) = probe.hit {
                tracing::info!(
                    "Annual report cross-shard SGP hit for {puuid}: {alt_shard} ({alt_host})"
                );
                emit_prog(
                    &format!("已定位跨区大区 {alt_shard}，正在回填全年海斗数据..."),
                    pages_fetched,
                    synced_total,
                    0,
                    None,
                    16,
                    false,
                    None,
                );
                active_sgp_host = alt_host;
                continue 'shard_loop;
            } else if probe.rate_limited {
                rate_limited_notice = Some(
                    "跨区 SGP 探测触发限流保护，稍后可重试生成年度报告".to_string(),
                );
            }
        }
        break 'shard_loop;
    }

    let has_any_valid_matches = !in_year_valid_seen.is_empty();
    let deep_completed = want_deep
        && has_any_valid_matches
        && !cancelled
        && rate_limited_notice.is_none()
        && !transport_aborted;
    if !cancelled && pages_fetched > 0 && has_any_valid_matches {
        let st = Arc::clone(&storage);
        let dk = day_key.clone();
        let pid = puuid.to_string();
        let ts = now_ms() as i64;
        let count_daily_quota = !quota_unlimited;
        let _ = tokio::task::spawn_blocking(move || {
            st.record_annual_sync(&dk, &pid, year, ts, deep_completed, count_daily_quota)
        })
        .await;
    }

    let updated_quota = {
        let st = Arc::clone(&storage);
        let dk = day_key.clone();
        let pid = puuid.to_string();
        tokio::task::spawn_blocking(move || st.get_annual_sync_quota(&dk, &pid, year))
            .await
            .unwrap_or_default()
    };
    let notice = if cancelled {
        Some(format!(
            "已停止拉取，使用当前本地 {} 场战绩生成报告（已拉取的数据已保留）",
            in_year_valid_seen.len()
        ))
    } else if let Some(rl) = rate_limited_notice {
        Some(rl)
    } else if transport_aborted {
        Some("部分 SGP 分页读取或写入本地缓存失败，已用已同步战绩生成报告，稍后可重试补齐".to_string())
    } else if hit_cap {
        Some(format!(
            "已达到年度拉取上限（最近 {ANNUAL_MAX_MATCHES} 场海斗对局）"
        ))
    } else if !want_deep && force_deep_rescan && cooldown_active {
        Some("该玩家 24 小时内已完成全量回填，本次已自动切换为快速增量补新".to_string())
    } else {
        None
    };

    emit_prog(
        "正在本地计算 13 屏指标...",
        pages_fetched,
        synced_total,
        in_year_valid_seen.len(),
        earliest_ms.map(|ms| fmt_ymd_dot(ms_to_cst(ms))),
        95,
        false,
        notice.clone(),
    );

    AnnualSyncMeta {
        mode: if cancelled {
            "cancelled".to_string()
        } else if want_deep {
            "deep".to_string()
        } else {
            "incremental".to_string()
        },
        synced_count: synced_total,
        quota_limited: false,
        quota_unlimited,
        cancelled,
        hit_match_cap: hit_cap,
        notice,
        today_deep_sync_used: updated_quota.today_deep_sync_players,
        daily_deep_sync_limit: ANNUAL_DAILY_DEEP_LIMIT,
    }
}

// ---------------------------------------------------------------------------
// 2. Pure Local 13-Screen Analytics Engine (called inside spawn_blocking)
// ---------------------------------------------------------------------------

fn champ_brief(cid: i64, catalog: &DDragonCatalog) -> AnnualChampBrief {
    if let Some(meta) = catalog.champions.get(&cid) {
        let display = if !meta.title.is_empty() {
            meta.title.clone()
        } else {
            meta.name.clone()
        };
        AnnualChampBrief {
            id: cid,
            key: meta.key.clone(),
            name: display,
            icon_url: meta.icon_url.clone(),
            splash_url: format!(
                "https://ddragon.leagueoflegends.com/cdn/img/champion/splash/{}_0.jpg",
                meta.key
            ),
        }
    } else {
        AnnualChampBrief {
            id: cid,
            key: String::new(),
            name: format!("英雄#{cid}"),
            icon_url: String::new(),
            splash_url: String::new(),
        }
    }
}

fn score_self_v3(
    m: &NormalizedMatch,
    puuid: &str,
    catalog: &DDragonCatalog,
) -> Option<SingleMatchScore> {
    if m.participants.is_empty() || m.game_duration_sec < REMAKE_DURATION_SEC {
        return None;
    }
    let stats = crate::lcu::matches::build_participant_scoring_inputs(m);
    let scored = score_match_participants(m.queue_id, &stats, catalog);
    m.participants
        .iter()
        .zip(scored)
        .find(|(p, _)| p.puuid == puuid)
        .and_then(|(_, sc)| sc)
}

fn fmt_wan_or_int(v: f64) -> String {
    if !v.is_finite() || v <= 0.0 {
        "0".to_string()
    } else if v >= 10_000.0 {
        format!("{:.2} 万", v / 10_000.0)
    } else {
        format!("{}", v.round() as u64)
    }
}

#[derive(Default)]
struct RoleAgg {
    games: usize,
    wins: usize,
    score_sum: f64,
    kp_sum: f64,
    dmg_sum: f64,
    tank_sum: f64,
    hs_sum: f64,
    hs_present_games: usize,
    assists_sum: u64,
    champs: HashMap<String, usize>,
}

const HIGHLIGHT_MIN_ALLY_HS: f64 = 8_000.0;

struct SpotlightInput<'a> {
    total_games: usize,
    hs_sample_games: usize,
    dmg_top_games: usize,
    dmg_top_wins: usize,
    tank_top_games: usize,
    tank_top_wins: usize,
    hs_top_games: usize,
    hs_top_wins: usize,
    top_role: Option<&'a str>,
    persona_title: &'a str,
}

fn select_playstyle_spotlight(s: &SpotlightInput<'_>) -> AnnualPlaystyleSpotlight {
    let wr_of = |w: usize, g: usize| -> f64 {
        if g == 0 {
            0.0
        } else {
            round1((w as f64 / g as f64) * 100.0)
        }
    };
    let min_gate = if s.total_games >= 20 { 5 } else { 2 };

    let enchanter_led = s.hs_top_games >= min_gate
        && (((s.top_role == Some("软辅功能") || s.persona_title == "团队奶盾后勤官")
            && s.hs_top_games * 2 >= s.tank_top_games
            && s.hs_top_games * 2 >= s.dmg_top_games)
            || (s.hs_top_games > s.dmg_top_games && s.hs_top_games >= s.tank_top_games));
    if enchanter_led {
        let compare_badge = if s.dmg_top_games == 0 {
            Some("团队核心奶盾".to_string())
        } else if s.hs_top_games > s.dmg_top_games {
            Some(format!("多于伤害第一 {} 场", s.dmg_top_games))
        } else {
            None
        };
        return AnnualPlaystyleSpotlight {
            mode: "hs".to_string(),
            accent: "emerald".to_string(),
            games: s.hs_top_games,
            sample_games: s.hs_sample_games.max(s.hs_top_games),
            win_rate: wr_of(s.hs_top_wins, s.hs_top_games),
            title_suffix: "全队奶盾第一".to_string(),
            metric_label: "你当主奶盾时".to_string(),
            compare_badge,
        };
    }

    let frontline_led = s.tank_top_games >= min_gate
        && s.tank_top_games >= s.dmg_top_games
        && (s.top_role == Some("前排开团")
            || s.persona_title == "不死钢铁城墙"
            || s.persona_title == "前排冲锋永动机"
            || s.dmg_top_games == 0);
    if frontline_led {
        let compare_badge = if s.dmg_top_games == 0 {
            Some("团队铁壁前排".to_string())
        } else if s.tank_top_games > s.dmg_top_games {
            Some(format!("多于伤害第一 {} 场", s.dmg_top_games))
        } else {
            None
        };
        return AnnualPlaystyleSpotlight {
            mode: "tank".to_string(),
            accent: "sky".to_string(),
            games: s.tank_top_games,
            sample_games: s.total_games,
            win_rate: wr_of(s.tank_top_wins, s.tank_top_games),
            title_suffix: "承伤全队第一".to_string(),
            metric_label: "你扛最高承伤时".to_string(),
            compare_badge,
        };
    }

    AnnualPlaystyleSpotlight {
        mode: "dmg".to_string(),
        accent: "gold".to_string(),
        games: s.dmg_top_games,
        sample_games: s.total_games,
        win_rate: wr_of(s.dmg_top_wins, s.dmg_top_games),
        title_suffix: "伤害全队第一".to_string(),
        metric_label: "你打主输出时".to_string(),
        compare_badge: None,
    }
}

fn mmr_to_tier_label_and_step(score: i32) -> (&'static str, usize) {
    // 7-step ruler aligned 1:1 with labels: 青铜(0) / 白银(1) / 黄金(2) / 铂金(3) / 翡翠(4) / 钻石(5) / 大师+(6)
    match score {
        ..=1249 => ("青铜", 0),
        1250..=1499 => ("白银", 1),
        1500..=1749 => ("黄金", 2),
        1750..=1949 => ("铂金", 3),
        1950..=2149 => ("翡翠 IV", 4),
        2150..=2349 => ("翡翠 I", 4),
        2350..=2599 => ("钻石", 5),
        _ => ("大师+", 6),
    }
}

fn has_item_base(items: &[u32; 7], target_bases: &[u32]) -> bool {
    items
        .iter()
        .copied()
        .filter(|&id| id > 0)
        .any(|id| target_bases.contains(&base_item_id(id)))
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[derive(Default)]
struct ChampAgg {
    games: usize,
    wins: usize,
    kills: u64,
    deaths: u64,
    assists: u64,
    score_sum: f64,
    score_cnt: usize,
    best_score: f64,
    best_kda: String,
    best_date: String,
    augs: HashMap<u32, usize>,
}

#[derive(Default)]
struct AllyAgg {
    games: usize,
    wins: usize,
    name: String,
    champs: HashMap<i64, usize>,
}

#[derive(Default)]
struct EnemyPlayerAgg {
    games: usize,
    wins: usize,
    name: String,
}

#[allow(clippy::too_many_arguments)]
pub fn build_annual_report(
    storage: &MatchStorage,
    catalog: &DDragonCatalog,
    hex_data: &HexDataSnapshot,
    puuid: &str,
    year: i32,
    fallback_game_name: &str,
    fallback_tag_line: &str,
    sync_meta: AnnualSyncMeta,
) -> Result<AnnualReportPayload, String> {
    let (start_ms, end_ms) = year_range_cst_ms(year);
    let matches = storage.list_player_matches_in_range(
        puuid,
        &[2400, 3270],
        start_ms,
        end_ms,
        REMAKE_DURATION_SEC,
        ANNUAL_MAX_MATCHES,
    )?;

    let ranked_map = storage.list_ranked_scores_map();
    Ok(aggregate_annual_report_from_matches(
        &matches,
        &ranked_map,
        catalog,
        hex_data,
        puuid,
        year,
        fallback_game_name,
        fallback_tag_line,
        sync_meta,
    ))
}

#[allow(clippy::too_many_arguments)]
pub fn aggregate_annual_report_from_matches(
    matches: &[NormalizedMatch],
    ranked_map: &HashMap<String, f64>,
    catalog: &DDragonCatalog,
    hex_data: &HexDataSnapshot,
    puuid: &str,
    year: i32,
    fallback_game_name: &str,
    fallback_tag_line: &str,
    sync_meta: AnnualSyncMeta,
) -> AnnualReportPayload {
    let mut game_name = fallback_game_name.to_string();
    let mut tag_line = fallback_tag_line.to_string();

    let mut valid_entries: Vec<(
        &NormalizedMatch,
        &NormalizedParticipant,
        CstDateTime,
        Option<SingleMatchScore>,
    )> = Vec::with_capacity(matches.len());

    for m in matches {
        if m.game_duration_sec < REMAKE_DURATION_SEC {
            continue;
        }
        let Some(me) = m.participants.iter().find(|p| p.puuid == puuid) else {
            continue;
        };
        if !me.game_name.is_empty() && me.game_name != "未知玩家" {
            game_name = me.game_name.clone();
        }
        if !me.tag_line.is_empty() {
            tag_line = me.tag_line.clone();
        }
        let dt = ms_to_cst(m.game_creation_ms);
        let sc = score_self_v3(m, puuid, catalog);
        valid_entries.push((m, me, dt, sc));
    }

    let total = valid_entries.len();
    if total == 0 {
        return empty_annual_report(year, puuid, &game_name, &tag_line, sync_meta);
    }
    // Guarantee chronological ASC order regardless of caller ordering so streaks, sessions, and date range are exact
    valid_entries.sort_by_key(|(m, _, _, _)| m.game_creation_ms);

    let wins = valid_entries.iter().filter(|(_, me, _, _)| me.win).count();
    let win_rate = round1((wins as f64 / total as f64) * 100.0);
    let total_dur_sec: u64 = valid_entries
        .iter()
        .map(|(m, _, _, _)| m.game_duration_sec as u64)
        .sum();
    let total_hours = round1(total_dur_sec as f64 / 3600.0);

    let date_range = format!(
        "{} – {}",
        fmt_ymd_dot(valid_entries.first().unwrap().2),
        fmt_ymd_dot(valid_entries.last().unwrap().2)
    );

    // Streaks & Sessions (45-min gap)
    let mut cur_w = 0usize;
    let mut max_w = 0usize;
    let mut session_count = 0usize;
    let mut end_on_win_sessions = 0usize;
    let mut stubborn_win_sessions = 0usize;
    let mut cur_session_wins: Vec<bool> = Vec::new();
    let mut prev_end_ms: Option<i64> = None;

    // Monthly & Daily & Hourly
    let mut m_games = [0usize; 12];
    let mut m_wins = [0usize; 12];
    let mut m_score_sum = [0.0f64; 12];
    let mut m_score_cnt = [0usize; 12];
    let mut daily: HashMap<(u32, u32), (usize, u64)> = HashMap::new();
    let mut hourly = [0usize; 24];
    let mut wd_games = [0usize; 7];
    let mut wd_wins = [0usize; 7];
    let mut late_night_games = 0usize;
    let mut late_night_wins = 0usize;
    let mut latest_win: Option<(u32, LatestWinBrief)> = None;
    let mut total_dead_sec = 0.0f64;

    // Overall sums
    let mut sum_kills = 0u64;
    let mut sum_deaths = 0u64;
    let mut sum_assists = 0u64;
    let mut penta = 0u32;
    let mut quadra = 0u32;
    let mut triple = 0u32;
    let mut double = 0u32;
    let mut all_score_sum = 0.0f64;
    let mut all_score_cnt = 0usize;
    let mut all_kp_sum = 0.0f64;
    let mut all_kp_cnt = 0usize;

    // Lobby MMR anchors
    let mut lobby_scores: Vec<f64> = Vec::new();

    // Champions, Augments, Items
    let mut champ_map: HashMap<i64, ChampAgg> = HashMap::new();
    let mut aug_map: HashMap<u32, (usize, usize)> = HashMap::new();
    let mut aug_prismatic = 0usize;
    let mut aug_gold = 0usize;
    let mut aug_silver = 0usize;
    let mut item_map: HashMap<u32, (usize, usize)> = HashMap::new();

    // Playstyle & Deviations & Duration
    let mut dmg_top_games = 0usize;
    let mut dmg_top_wins = 0usize;
    let mut tank_top_games = 0usize;
    let mut tank_top_wins = 0usize;
    let mut hs_top_games = 0usize;
    let mut hs_top_wins = 0usize;
    let mut role_map: HashMap<String, RoleAgg> = HashMap::new();
    let mut rel_dmg_sum = 0.0f64;
    let mut rel_dmg_cnt = 0usize;
    let mut rel_tank_sum = 0.0f64;
    let mut rel_tank_cnt = 0usize;
    let mut rel_death_sum = 0.0f64;
    let mut rel_death_cnt = 0usize;
    let mut rel_mitigated_sum = 0.0f64;
    let mut rel_mitigated_cnt = 0usize;
    let mut rel_cc_sum = 0.0f64;
    let mut rel_cc_cnt = 0usize;
    let mut kill_share_sum = 0.0f64;
    let mut kill_share_cnt = 0usize;
    let mut turret_share_sum = 0.0f64;
    let mut turret_share_cnt = 0usize;
    let mut ally_heal_shield_sum = 0.0f64;
    let mut ally_hs_present_games = 0usize;
    let mut ally_hs_ge2k_games = 0usize;
    let mut ally_hs_ge10k_games = 0usize;
    let mut ally_hs_ge15k_games = 0usize;

    // Quirks (analytics.rs + tags.rs unified rules)
    let mut gw_needed = 0usize;
    let mut gw_zero_team = 0usize;
    let mut gw_zero_team_wins = 0usize;
    let mut gw_me_bought = 0usize;
    let mut gw_me_bought_wins = 0usize;
    let mut shield_needed = 0usize;
    let mut shield_zero_team = 0usize;
    let mut shield_me_bought = 0usize;
    let mut jg_no_crit = 0usize;
    let mut syh_no_hs = 0usize;
    let mut turret_carry_games = 0usize;
    let mut snowball_pick_games = 0usize;

    // Single Match Highs
    let mut best_game: Option<(f64, u32, BestMatchHighlight)> = None;
    let mut max_kills: Option<(u32, String, String)> = None;
    let mut max_dmg: Option<(f64, String, String)> = None;
    let mut max_tank: Option<(f64, String, String)> = None;
    let mut max_assists: Option<(u32, String, String)> = None;
    let mut max_ally_hs: Option<(f64, String, String)> = None;
    let mut max_turret: Option<(f64, String, String)> = None;

    // Clutch & Mechanics (SGP Extended)
    let mut upgraded_games = 0usize;
    let mut max_crit: Option<(u32, String, String)> = None;
    let mut longest_life: (u32, String, String) = (0, String::new(), String::new());
    let mut survived_single_digit_hp = 0u32;
    let mut survived_three_immobilizes = 0u32;
    let mut max_three_immob_game = 0u32;
    let mut outnumbered_kills = 0u32;
    let mut max_outnumbered_game = 0u32;
    let mut multikills_after_flash = 0u32;

    let mut snowballs_hit = 0u32;
    let mut snowball_games = 0usize;
    let mut skillshots_dodged = 0u32;
    let mut flawless_aces = 0u32;
    let mut solo_kills = 0u32;
    let mut total_cc_sec = 0.0f64;
    let mut q_casts = 0u64;
    let mut w_casts = 0u64;
    let mut e_casts = 0u64;
    let mut r_casts = 0u64;
    let mut flash_d = 0usize;
    let mut flash_f = 0usize;

    // Social
    let mut ally_map: HashMap<String, AllyAgg> = HashMap::new();
    let mut enemy_player_map: HashMap<String, EnemyPlayerAgg> = HashMap::new();
    let mut enemy_champ_map: HashMap<i64, (usize, usize)> = HashMap::new();

    for (m, me, dt, sc_obj) in &valid_entries {
        let m = *m;
        let me = *me;
        let dt = *dt;
        let sc = sc_obj.as_ref().map(|s| s.final_score);
        // Streak
        if me.win {
            cur_w += 1;
            max_w = max_w.max(cur_w);
        } else {
            cur_w = 0;
        }

        // Session segmentation (45 min gap)
        if let Some(pe) = prev_end_ms {
            if m.game_creation_ms - pe > 45 * 60 * 1000 && !cur_session_wins.is_empty() {
                session_count += 1;
                if *cur_session_wins.last().unwrap_or(&false) {
                    end_on_win_sessions += 1;
                    let trailing_losses = cur_session_wins[..cur_session_wins.len() - 1]
                        .iter()
                        .rev()
                        .take_while(|&&w| !w)
                        .count();
                    if trailing_losses >= 2 {
                        stubborn_win_sessions += 1;
                    }
                }
                cur_session_wins.clear();
            }
        }
        cur_session_wins.push(me.win);
        prev_end_ms = Some(m.game_creation_ms + (m.game_duration_sec as i64) * 1000);

        // Monthly / Daily / Hourly / Weekday
        let m_idx = (dt.month.saturating_sub(1) as usize).min(11);
        m_games[m_idx] += 1;
        if me.win {
            m_wins[m_idx] += 1;
        }
        if let Some(score_val) = sc {
            m_score_sum[m_idx] += score_val;
            m_score_cnt[m_idx] += 1;
            all_score_sum += score_val;
            all_score_cnt += 1;
        }
        if let Some(s_obj) = sc_obj.as_ref() {
            all_kp_sum += s_obj.kill_participation;
            all_kp_cnt += 1;
        }

        let d_entry = daily.entry((dt.month, dt.day)).or_insert((0, 0));
        d_entry.0 += 1;
        d_entry.1 += m.game_duration_sec as u64;

        hourly[(dt.hour as usize).min(23)] += 1;
        let wd_idx = (dt.weekday as usize).min(6);
        wd_games[wd_idx] += 1;
        if me.win {
            wd_wins[wd_idx] += 1;
        }

        let c_brief = champ_brief(me.champion_id, catalog);
        let kda_str = format!("{}/{}/{}", me.kills, me.deaths, me.assists);
        let date_mmdd = fmt_mmdd(dt);

        if dt.hour < 5 {
            late_night_games += 1;
            if me.win {
                late_night_wins += 1;
                let mins = dt.hour * 60 + dt.minute;
                if latest_win.as_ref().map(|(pm, _)| mins > *pm).unwrap_or(true) {
                    latest_win = Some((
                        mins,
                        LatestWinBrief {
                            time_str: format!("{:02}:{:02}", dt.hour, dt.minute),
                            champ_name: c_brief.name.clone(),
                            kda: kda_str.clone(),
                        },
                    ));
                }
            }
        }
        total_dead_sec += me.total_time_spent_dead_sec;

        // Overall sums
        sum_kills += me.kills as u64;
        sum_deaths += me.deaths as u64;
        sum_assists += me.assists as u64;
        penta += me.penta_kills;
        quadra += me.quadra_kills;
        triple += me.triple_kills;
        double += me.double_kills;

        // Lobby MMR anchors
        for p in &m.participants {
            if p.puuid != puuid {
                if let Some(&rs) = ranked_map.get(&p.puuid) {
                    lobby_scores.push(rs);
                }
            }
        }

        // Champion aggregation
        let ca = champ_map.entry(me.champion_id).or_default();
        ca.games += 1;
        if me.win {
            ca.wins += 1;
        }
        ca.kills += me.kills as u64;
        ca.deaths += me.deaths as u64;
        ca.assists += me.assists as u64;
        if let Some(sv) = sc {
            ca.score_sum += sv;
            ca.score_cnt += 1;
            if sv > ca.best_score {
                ca.best_score = sv;
                ca.best_kda = kda_str.clone();
                ca.best_date = date_mmdd.clone();
            }
        } else if ca.best_kda.is_empty() {
            ca.best_kda = kda_str.clone();
            ca.best_date = date_mmdd.clone();
        }

        let mut seen_augs = HashSet::new();
        for &aid in &me.augments {
            if aid == 0 || !seen_augs.insert(aid) {
                continue;
            }
            *ca.augs.entry(aid).or_insert(0) += 1;
            let ae = aug_map.entry(aid).or_insert((0, 0));
            ae.0 += 1;
            if me.win {
                ae.1 += 1;
            }
            match hex_data.catalog.get(&aid).map(|a| a.level.as_str()) {
                Some("kPrismatic") => aug_prismatic += 1,
                Some("kGold") => aug_gold += 1,
                _ => aug_silver += 1,
            }
        }

        // Allies & Enemies
        let allies: Vec<&NormalizedParticipant> = m
            .participants
            .iter()
            .filter(|p| p.team_id == me.team_id)
            .collect();
        let enemies: Vec<&NormalizedParticipant> = m
            .participants
            .iter()
            .filter(|p| p.team_id != me.team_id)
            .collect();

        // Top damage check
        let max_ally_dmg = allies
            .iter()
            .map(|a| a.damage_to_champions)
            .fold(0.0f64, f64::max);
        if me.damage_to_champions >= max_ally_dmg && max_ally_dmg > 0.0 {
            dmg_top_games += 1;
            if me.win {
                dmg_top_wins += 1;
            }
        }
        let max_ally_tank = allies
            .iter()
            .map(|a| a.damage_taken)
            .fold(0.0f64, f64::max);
        if me.damage_taken >= max_ally_tank && max_ally_tank > 0.0 {
            tank_top_games += 1;
            if me.win {
                tank_top_wins += 1;
            }
        }
        let ally_hs_of = |p: &NormalizedParticipant| {
            p.heals_on_teammates.unwrap_or(0.0).max(0.0)
                + p.shielded_on_teammates.unwrap_or(0.0).max(0.0)
        };
        let max_ally_hs_team = allies.iter().map(|a| ally_hs_of(a)).fold(0.0f64, f64::max);
        let ally_hs = ally_hs_of(me);
        if ally_hs >= 2_000.0 && ally_hs >= max_ally_hs_team {
            hs_top_games += 1;
            if me.win {
                hs_top_wins += 1;
            }
        }
        if let Some(s_obj) = sc_obj.as_ref() {
            let ra = role_map.entry(s_obj.dominant_role.clone()).or_default();
            ra.games += 1;
            if me.win {
                ra.wins += 1;
            }
            ra.score_sum += s_obj.final_score;
            ra.kp_sum += s_obj.kill_participation;
            ra.dmg_sum += me.damage_to_champions.max(0.0);
            ra.tank_sum += me.damage_taken.max(0.0);
            ra.hs_sum += ally_hs;
            if me.heals_on_teammates.is_some() || me.shielded_on_teammates.is_some() {
                ra.hs_present_games += 1;
            }
            ra.assists_sum += me.assists as u64;
            *ra.champs.entry(c_brief.name.clone()).or_insert(0) += 1;
        }

        // Deviations vs lobby average
        let n_parts = m.participants.len().max(1) as f64;
        let avg_dmg = m.participants.iter().map(|p| p.damage_to_champions).sum::<f64>() / n_parts;
        let avg_tank = m.participants.iter().map(|p| p.damage_taken).sum::<f64>() / n_parts;
        let avg_death = m.participants.iter().map(|p| p.deaths as f64).sum::<f64>() / n_parts;
        let avg_mitigated =
            m.participants.iter().map(|p| p.damage_self_mitigated).sum::<f64>() / n_parts;
        let avg_cc =
            m.participants.iter().map(|p| p.time_ccing_others).sum::<f64>() / n_parts;
        if avg_dmg > 0.0 {
            rel_dmg_sum += (me.damage_to_champions - avg_dmg) / avg_dmg;
            rel_dmg_cnt += 1;
        }
        if avg_tank > 0.0 {
            rel_tank_sum += (me.damage_taken - avg_tank) / avg_tank;
            rel_tank_cnt += 1;
        }
        if avg_death > 0.0 {
            rel_death_sum += (me.deaths as f64 - avg_death) / avg_death;
            rel_death_cnt += 1;
        }
        if avg_mitigated > 0.0 {
            rel_mitigated_sum += (me.damage_self_mitigated - avg_mitigated) / avg_mitigated;
            rel_mitigated_cnt += 1;
        }
        if avg_cc > 0.0 {
            rel_cc_sum += (me.time_ccing_others - avg_cc) / avg_cc;
            rel_cc_cnt += 1;
        }
        let team_kills: u32 = allies.iter().map(|a| a.kills).sum();
        if team_kills > 0 {
            kill_share_sum += me.kills as f64 / team_kills as f64;
            kill_share_cnt += 1;
        }
        ally_heal_shield_sum += ally_hs;
        if me.heals_on_teammates.is_some() || me.shielded_on_teammates.is_some() {
            ally_hs_present_games += 1;
        }
        if ally_hs >= 2_000.0 {
            ally_hs_ge2k_games += 1;
        }
        if ally_hs >= 10_000.0 {
            ally_hs_ge10k_games += 1;
        }
        if ally_hs >= 15_000.0 {
            ally_hs_ge15k_games += 1;
        }

        // Completed items (gold >= 2000)
        let mut seen_items = HashSet::new();
        for &raw_id in &me.items {
            if raw_id == 0 {
                continue;
            }
            let base = base_item_id(raw_id);
            if !seen_items.insert(base) {
                continue;
            }
            if let Some(im) = catalog.get_item(base) {
                if im.gold_total >= 2000 {
                    let ie = item_map.entry(base).or_insert((0, 0));
                    ie.0 += 1;
                    if me.win {
                        ie.1 += 1;
                    }
                }
            }
        }

        // Quirk rules (mirroring analytics.rs)
        let mins = (m.game_duration_sec as f64 / 60.0).max(1.0);
        let enemy_heal_total: f64 = enemies
            .iter()
            .map(|e| e.total_heal + e.heals_on_teammates.unwrap_or(0.0))
            .sum();
        if enemy_heal_total >= 22_000.0 && (enemy_heal_total / mins) >= 1_400.0 {
            gw_needed += 1;
            let is_gw = |p: &NormalizedParticipant| {
                has_item_base(&p.items, &GRIEVOUS_BASE_IDS)
                    || p.items.iter().copied().filter(|&id| id > 0).any(|id| {
                        catalog
                            .get_item(id)
                            .map(|it| it.has_grievous_wounds)
                            .unwrap_or(false)
                    })
            };
            let team_has_gw = allies.iter().any(|a| is_gw(a));
            if !team_has_gw {
                gw_zero_team += 1;
                if me.win {
                    gw_zero_team_wins += 1;
                }
            }
            if is_gw(me) {
                gw_me_bought += 1;
                if me.win {
                    gw_me_bought_wins += 1;
                }
            }
        }

        let enemy_shield_total: f64 = enemies
            .iter()
            .map(|e| e.shielded_on_teammates.unwrap_or(0.0))
            .sum();
        if enemy_shield_total >= 15_000.0 {
            shield_needed += 1;
            let team_sf = allies
                .iter()
                .any(|a| has_item_base(&a.items, &[SERPENT_FANG_BASE_ID]));
            if !team_sf {
                shield_zero_team += 1;
            }
            if has_item_base(&me.items, &[SERPENT_FANG_BASE_ID]) {
                shield_me_bought += 1;
            }
        }

        if me.augments.contains(&JEWELED_GAUNTLET_AUG_ID) {
            let has_crit = me.items.iter().copied().filter(|&id| id > 0).any(|id| {
                catalog
                    .get_item(id)
                    .map(|it| it.crit > 0.0)
                    .unwrap_or(false)
            });
            if !has_crit {
                jg_no_crit += 1;
            }
        }
        if me.augments.contains(&STEEL_YOUR_HEART_AUG_ID)
            && !has_item_base(&me.items, &[HEARTSTEEL_BASE_ID])
        {
            syh_no_hs += 1;
        }
        let team_turret: f64 = allies.iter().map(|a| a.damage_to_turrets).sum();
        if team_turret >= 1_000.0 {
            turret_share_sum += me.damage_to_turrets / team_turret;
            turret_share_cnt += 1;
        }
        if me.damage_to_turrets >= 2_500.0
            && team_turret > 0.0
            && (me.damage_to_turrets / team_turret) >= 0.45
        {
            turret_carry_games += 1;
        }
        if me.spell1_id == SNOWBALL_SPELL_ID || me.spell2_id == SNOWBALL_SPELL_ID {
            snowball_pick_games += 1;
        }

        // Single Match Highs
        if let Some(sv) = sc {
            let kp_sum = me.kills + me.assists;
            let replace = match &best_game {
                None => true,
                Some((prev_s, prev_kp, prev_hl)) => {
                    // Prefer winning high-score games over losses unless no win exists
                    if me.win && !prev_hl.win {
                        true
                    } else if !me.win && prev_hl.win {
                        false
                    } else {
                        (sv > *prev_s) || ((sv - *prev_s).abs() < 0.01 && kp_sum > *prev_kp)
                    }
                }
            };
            if replace {
                best_game = Some((
                    sv,
                    kp_sum,
                    BestMatchHighlight {
                        champ: c_brief.clone(),
                        kda: kda_str.clone(),
                        date: date_mmdd.clone(),
                        score: round1(sv),
                        win: me.win,
                    },
                ));
            }
        }

        if max_kills.as_ref().map(|x| me.kills > x.0).unwrap_or(true) {
            max_kills = Some((me.kills, c_brief.name.clone(), date_mmdd.clone()));
        }
        if max_dmg
            .as_ref()
            .map(|x| me.damage_to_champions > x.0)
            .unwrap_or(true)
        {
            max_dmg = Some((
                me.damage_to_champions,
                c_brief.name.clone(),
                date_mmdd.clone(),
            ));
        }
        if max_tank
            .as_ref()
            .map(|x| me.damage_taken > x.0)
            .unwrap_or(true)
        {
            max_tank = Some((me.damage_taken, c_brief.name.clone(), date_mmdd.clone()));
        }
        if max_assists
            .as_ref()
            .map(|x| me.assists > x.0)
            .unwrap_or(true)
        {
            max_assists = Some((me.assists, c_brief.name.clone(), date_mmdd.clone()));
        }
        if ally_hs >= HIGHLIGHT_MIN_ALLY_HS
            && max_ally_hs.as_ref().map(|x| ally_hs > x.0).unwrap_or(true)
        {
            max_ally_hs = Some((ally_hs, c_brief.name.clone(), date_mmdd.clone()));
        }
        if max_turret
            .as_ref()
            .map(|x| me.damage_to_turrets > x.0)
            .unwrap_or(true)
        {
            max_turret = Some((
                me.damage_to_turrets,
                c_brief.name.clone(),
                date_mmdd.clone(),
            ));
        }

        // Clutch & Mechanics
        total_cc_sec += me.time_ccing_others;
        solo_kills += me.solo_kills;
        if me.spell1_id == FLASH_SPELL_ID {
            flash_d += 1;
        } else if me.spell2_id == FLASH_SPELL_ID {
            flash_f += 1;
        }

        let ex = &me.annual_extras;
        if ex.schema_ver >= ANNUAL_EXTRAS_SCHEMA_VER {
            upgraded_games += 1;
            if ex.largest_critical_strike > 0
                && max_crit
                    .as_ref()
                    .map(|x| ex.largest_critical_strike > x.0)
                    .unwrap_or(true)
            {
                max_crit = Some((
                    ex.largest_critical_strike,
                    c_brief.name.clone(),
                    date_mmdd.clone(),
                ));
            }
            if ex.longest_time_spent_living > longest_life.0 {
                longest_life = (
                    ex.longest_time_spent_living,
                    c_brief.name.clone(),
                    date_mmdd.clone(),
                );
            }
            survived_single_digit_hp += ex.survived_single_digit_hp;
            survived_three_immobilizes += ex.survived_three_immobilizes;
            max_three_immob_game = max_three_immob_game.max(ex.survived_three_immobilizes);
            outnumbered_kills += ex.outnumbered_kills;
            max_outnumbered_game = max_outnumbered_game.max(ex.outnumbered_kills);
            multikills_after_flash += ex.multikills_after_aggressive_flash;

            if me.spell1_id == SNOWBALL_SPELL_ID || me.spell2_id == SNOWBALL_SPELL_ID {
                snowball_games += 1;
            }
            snowballs_hit += ex.snowballs_hit;
            skillshots_dodged += ex.skillshots_dodged;
            flawless_aces += ex.flawless_aces;
            q_casts += ex.spell1_casts as u64;
            w_casts += ex.spell2_casts as u64;
            e_casts += ex.spell3_casts as u64;
            r_casts += ex.spell4_casts as u64;
        }

        // Social
        for a in &allies {
            if a.puuid == puuid || a.puuid.is_empty() {
                continue;
            }
            let st = ally_map.entry(a.puuid.clone()).or_default();
            st.games += 1;
            if me.win {
                st.wins += 1;
            }
            if !a.game_name.is_empty() && a.game_name != "未知玩家" {
                st.name = a.game_name.clone();
            }
            *st.champs.entry(a.champion_id).or_insert(0) += 1;
        }
        for e in &enemies {
            if !e.puuid.is_empty() {
                let ep = enemy_player_map.entry(e.puuid.clone()).or_default();
                ep.games += 1;
                if me.win {
                    ep.wins += 1;
                }
                if !e.game_name.is_empty() && e.game_name != "未知玩家" {
                    ep.name = e.game_name.clone();
                }
            }
            let ec = enemy_champ_map.entry(e.champion_id).or_insert((0, 0));
            ec.0 += 1;
            if me.win {
                ec.1 += 1;
            }
        }
    }

    // Flush final session
    if !cur_session_wins.is_empty() {
        session_count += 1;
        if *cur_session_wins.last().unwrap_or(&false) {
            end_on_win_sessions += 1;
            let trailing_losses = cur_session_wins[..cur_session_wins.len() - 1]
                .iter()
                .rev()
                .take_while(|&&w| !w)
                .count();
            if trailing_losses >= 2 {
                stubborn_win_sessions += 1;
            }
        }
    }

    let end_on_win_pct = ((end_on_win_sessions as f64 / session_count.max(1) as f64) * 100.0).round() as u32;

    // Busiest day
    let ((bd_m, bd_d), (bd_g, bd_sec)) = daily
        .into_iter()
        .max_by_key(|(_, (g, sec))| (*g, *sec))
        .unwrap_or(((1, 1), (0, 0)));
    let busiest_day = fmt_month_day_zh(CstDateTime {
        year,
        month: bd_m,
        day: bd_d,
        weekday: 0,
        hour: 0,
        minute: 0,
    });

    // Monthly points + best form month
    let mut monthly = Vec::with_capacity(12);
    let mut best_form: Option<(u32, f64)> = None;
    for i in 0..12 {
        let g = m_games[i];
        let w = m_wins[i];
        let wr = if g > 0 {
            round1((w as f64 / g as f64) * 100.0)
        } else {
            0.0
        };
        let avg_sc = if m_score_cnt[i] > 0 {
            Some(round2(m_score_sum[i] / m_score_cnt[i] as f64))
        } else {
            None
        };
        if g >= 5 {
            if let Some(sc_v) = avg_sc {
                if best_form.map(|(_, bs)| sc_v > bs).unwrap_or(true) {
                    best_form = Some(((i + 1) as u32, sc_v));
                }
            }
        }
        monthly.push(AnnualMonthlyPoint {
            month: (i + 1) as u32,
            games: g,
            wins: w,
            win_rate: wr,
            avg_score: avg_sc,
        });
    }

    // MMR estimate & pool percentile
    let est_mmr = if !lobby_scores.is_empty() {
        Some((lobby_scores.iter().sum::<f64>() / lobby_scores.len() as f64).round() as i32)
    } else {
        None
    };
    let (tier_label, tier_step_index) = est_mmr
        .map(mmr_to_tier_label_and_step)
        .unwrap_or(("待估测", 3));
    let pool_percentile = est_mmr.and_then(|my_m| {
        if ranked_map.len() < 30 {
            return None;
        }
        let below = ranked_map
            .values()
            .filter(|&&s| (s.round() as i32) <= my_m)
            .count();
        Some(((below as f64 / ranked_map.len() as f64) * 100.0).round().clamp(1.0, 99.0) as u32)
    });

    // Schedule peak hour & best weekday
    let (peak_hour, peak_hour_games) = hourly
        .iter()
        .enumerate()
        .max_by_key(|(_, &c)| c)
        .map(|(h, &c)| (h as u32, c))
        .unwrap_or((21, 0));
    let wd_min_sample = if (0..7).any(|w| wd_games[w] >= 3) { 3 } else { 1 };
    let (best_wd_idx, best_wd_wr) = (0..7)
        .filter(|&w| wd_games[w] >= wd_min_sample)
        .max_by(|&a, &b| {
            let wa = wd_wins[a] as f64 / wd_games[a] as f64;
            let wb = wd_wins[b] as f64 / wd_games[b] as f64;
            wa.total_cmp(&wb).then_with(|| wd_games[a].cmp(&wd_games[b]))
        })
        .map(|w| {
            (
                w as u32,
                ((wd_wins[w] as f64 / wd_games[w] as f64) * 100.0).round() as u32,
            )
        })
        .unwrap_or((0, 0));

    let dead_hours = round1(total_dead_sec / 3600.0);
    let dead_movies = (dead_hours / 1.8).round() as u32;

    // P05 Champions: Top, Bayesian-Shrunk Carry (+ v3 score), Trap
    let champ_min_sample = if total >= 35 { 5 } else { 3 };
    let build_champ_card = |cid: i64, agg: &ChampAgg| -> ContrastChampCard {
        let mut augs: Vec<(u32, usize)> = agg.augs.iter().map(|(&a, &c)| (a, c)).collect();
        augs.sort_by_key(|b| std::cmp::Reverse(b.1));
        let top_augments = augs
            .into_iter()
            .filter_map(|(aid, cnt)| {
                let meta = hex_data.catalog.get(&aid)?;
                Some(AnnualAugmentItem {
                    id: aid,
                    name: meta.name.clone(),
                    level: meta.level.clone(),
                    icon_url: meta.icon_url.clone(),
                    games: cnt,
                    win_rate: 0.0,
                })
            })
            .take(3)
            .collect();

        ContrastChampCard {
            champ: champ_brief(cid, catalog),
            games: agg.games,
            wins: agg.wins,
            win_rate: round1((agg.wins as f64 / agg.games.max(1) as f64) * 100.0),
            avg_kda: round2((agg.kills + agg.assists) as f64 / agg.deaths.max(1) as f64),
            avg_score: if agg.score_cnt > 0 {
                Some(round2(agg.score_sum / agg.score_cnt as f64))
            } else {
                None
            },
            best_kda: agg.best_kda.clone(),
            best_date: agg.best_date.clone(),
            best_score: if agg.best_score > 0.0 {
                Some(round2(agg.best_score))
            } else {
                None
            },
            top_augments,
        }
    };

    let top_champ_pair = champ_map
        .iter()
        .max_by(|a, b| a.1.games.cmp(&b.1.games).then_with(|| a.1.wins.cmp(&b.1.wins)));

    let top_card = top_champ_pair.map(|(&cid, agg)| build_champ_card(cid, agg));
    let top_id = top_champ_pair.map(|(&cid, _)| cid).unwrap_or(0);

    // Bayesian-shrunk carry score: (wins + 2.5)/(games + 5.0) + (avg_score - 7.0) * 0.04
    let carry_rank_val = |agg: &ChampAgg| -> f64 {
        let eb_wr = (agg.wins as f64 + 2.5) / (agg.games as f64 + 5.0);
        let avg_sc = if agg.score_cnt > 0 {
            agg.score_sum / agg.score_cnt as f64
        } else {
            7.0
        };
        eb_wr + (avg_sc - 7.0) * 0.04
    };

    let mut carry_card = champ_map
        .iter()
        .filter(|(&cid, agg)| cid != top_id && agg.games >= champ_min_sample)
        .max_by(|a, b| {
            carry_rank_val(a.1)
                .total_cmp(&carry_rank_val(b.1))
                .then_with(|| a.1.games.cmp(&b.1.games))
        })
        .map(|(&cid, agg)| build_champ_card(cid, agg));

    let same_as_carry = if let (Some(t), Some(c)) = (&top_card, &carry_card) {
        if t.win_rate >= c.win_rate && t.win_rate >= 55.0 {
            carry_card = None;
            true
        } else {
            false
        }
    } else {
        false
    };

    let trap_card = champ_map
        .iter()
        .filter(|(_, agg)| agg.games >= champ_min_sample)
        .min_by(|a, b| {
            let wa = a.1.wins as f64 / a.1.games as f64;
            let wb = b.1.wins as f64 / b.1.games as f64;
            wa.total_cmp(&wb).then_with(|| b.1.games.cmp(&a.1.games))
        })
        .filter(|(_, agg)| (agg.wins as f64 / agg.games as f64) <= 0.45)
        .map(|(&cid, agg)| build_champ_card(cid, agg));

    let headline_kicker = if same_as_carry {
        "双向奔赴：玩得最多，也赢得最稳".to_string()
    } else if carry_card.is_some() {
        "你最爱玩的，未必是最宠你的".to_string()
    } else {
        "你的年度本命英雄".to_string()
    };

    // P06 Augments
    let aug_min_sample = if total >= 35 { 5 } else { 3 };
    let mk_aug = |aid: u32, g: usize, w: usize| -> Option<AnnualAugmentItem> {
        let meta = hex_data.catalog.get(&aid)?;
        Some(AnnualAugmentItem {
            id: aid,
            name: meta.name.clone(),
            level: meta.level.clone(),
            icon_url: meta.icon_url.clone(),
            games: g,
            win_rate: round1((w as f64 / g.max(1) as f64) * 100.0),
        })
    };
    let favorite_aug = aug_map
        .iter()
        .filter(|(&aid, _)| hex_data.catalog.contains_key(&aid))
        .max_by_key(|(_, &(g, w))| (g, w))
        .and_then(|(&aid, &(g, w))| mk_aug(aid, g, w));

    let mut elig_augs: Vec<AnnualAugmentItem> = aug_map
        .iter()
        .filter(|(_, &(g, _))| g >= aug_min_sample)
        .filter_map(|(&aid, &(g, w))| mk_aug(aid, g, w))
        .collect();
    elig_augs.sort_by(|a, b| {
        b.win_rate
            .total_cmp(&a.win_rate)
            .then_with(|| b.games.cmp(&a.games))
    });
    let best_augs: Vec<AnnualAugmentItem> = elig_augs.iter().take(3).cloned().collect();
    elig_augs.sort_by(|a, b| {
        a.win_rate
            .total_cmp(&b.win_rate)
            .then_with(|| b.games.cmp(&a.games))
    });
    let worst_augs: Vec<AnnualAugmentItem> = elig_augs.iter().take(3).cloned().collect();

    let aug_tier_sum = (aug_prismatic + aug_gold + aug_silver).max(1) as f64;
    let prismatic_pct = ((aug_prismatic as f64 / aug_tier_sum) * 100.0).round() as u32;
    let gold_pct = ((aug_gold as f64 / aug_tier_sum) * 100.0).round() as u32;
    let silver_pct = 100u32.saturating_sub(prismatic_pct + gold_pct);

    // P07 Playstyle & Items
    let rel_dmg_pct = if rel_dmg_cnt > 0 {
        ((rel_dmg_sum / rel_dmg_cnt as f64) * 100.0).round() as i32
    } else {
        0
    };
    let rel_tank_pct = if rel_tank_cnt > 0 {
        ((rel_tank_sum / rel_tank_cnt as f64) * 100.0).round() as i32
    } else {
        0
    };
    let rel_death_pct = if rel_death_cnt > 0 {
        ((rel_death_sum / rel_death_cnt as f64) * 100.0).round() as i32
    } else {
        0
    };
    let rel_mitigated_pct = if rel_mitigated_cnt > 0 {
        ((rel_mitigated_sum / rel_mitigated_cnt as f64) * 100.0).round() as i32
    } else {
        0
    };
    let rel_cc_pct = if rel_cc_cnt > 0 {
        ((rel_cc_sum / rel_cc_cnt as f64) * 100.0).round() as i32
    } else {
        0
    };
    let overall_kda = round2((sum_kills + sum_assists) as f64 / sum_deaths.max(1) as f64);
    let avg_snowballs = if snowball_games > 0 {
        round1(snowballs_hit as f64 / snowball_games as f64)
    } else if upgraded_games > 0 {
        round1(snowballs_hit as f64 / upgraded_games as f64)
    } else {
        0.0
    };
    let kill_share = if kill_share_cnt > 0 {
        kill_share_sum / kill_share_cnt as f64
    } else {
        0.20
    };
    let turret_share_avg = if turret_share_cnt > 0 {
        turret_share_sum / turret_share_cnt as f64
    } else {
        0.20
    };

    let enchanter_agg = role_map.get("软辅功能");
    let enchanter_games = enchanter_agg.map(|r| r.games).unwrap_or(0);
    let enchanter_wins = enchanter_agg.map(|r| r.wins).unwrap_or(0);
    let enchanter_hs_sum = enchanter_agg.map(|r| r.hs_sum).unwrap_or(0.0);
    let enchanter_hs_present_games = enchanter_agg.map(|r| r.hs_present_games).unwrap_or(0);
    let enchanter_kp_sum = enchanter_agg.map(|r| r.kp_sum).unwrap_or(0.0);

    let hs_denom_all = ally_hs_present_games.max(1) as f64;
    let (persona_title, persona_subtitle) = derive_persona(&PersonaInput {
        total_games: total,
        overall_wr: win_rate,
        kda: overall_kda,
        rel_dmg: rel_dmg_pct,
        rel_tank: rel_tank_pct,
        rel_death: rel_death_pct,
        rel_mitigated: rel_mitigated_pct,
        rel_cc: rel_cc_pct,
        dmg_top_rate: dmg_top_games as f64 / total.max(1) as f64,
        kill_share,
        penta,
        quadra,
        ally_hs_present_games,
        avg_ally_heal_shield: ally_heal_shield_sum / hs_denom_all,
        ally_hs_rate: ally_hs_ge2k_games as f64 / hs_denom_all,
        enchanter_ratio: enchanter_games as f64 / total.max(1) as f64,
        turret_share_avg,
        snowball_games,
        avg_snowballs,
        snowball_rate: snowball_pick_games as f64 / total.max(1) as f64,
    });

    // P07 Role Breakdown (single source of truth from scoring::aram dominant_role)
    let mut role_entries: Vec<(String, RoleAgg)> = role_map.into_iter().collect();
    role_entries.sort_by(|a, b| {
        b.1.games
            .cmp(&a.1.games)
            .then_with(|| b.1.wins.cmp(&a.1.wins))
            .then_with(|| a.0.cmp(&b.0))
    });
    let top_role_name = role_entries.first().map(|(r, _)| r.clone());
    let role_total_games: usize = role_entries.iter().map(|(_, ra)| ra.games).sum::<usize>().max(1);
    const WR_EPS: f64 = 1e-6;
    let roles: Vec<AnnualRoleStat> = role_entries
        .into_iter()
        .filter(|(_, ra)| ra.games >= 1)
        .map(|(role_name, ra)| {
            let g_f = ra.games.max(1) as f64;
            let share_pct = round1((ra.games as f64 / role_total_games as f64) * 100.0);
            let r_wr = round1((ra.wins as f64 / g_f) * 100.0);
            let r_sc = round2(ra.score_sum / g_f);
            let r_kp = round1((ra.kp_sum / g_f) * 100.0);
            let primary_metric_text = match role_name.as_str() {
                "软辅功能" => {
                    if ra.hs_present_games > 0 {
                        format!(
                            "场均奶盾 {} · 参团 {:.1}%",
                            fmt_wan_or_int(ra.hs_sum / ra.hs_present_games as f64),
                            r_kp
                        )
                    } else {
                        format!(
                            "参团 {:.1}% · 场均助攻 {:.1}",
                            r_kp,
                            ra.assists_sum as f64 / g_f
                        )
                    }
                }
                "前排开团" | "战士半肉" => format!(
                    "场均承伤 {} · 参团 {:.1}%",
                    fmt_wan_or_int(ra.tank_sum / g_f),
                    r_kp
                ),
                _ => format!(
                    "场均输出 {} · 参团 {:.1}%",
                    fmt_wan_or_int(ra.dmg_sum / g_f),
                    r_kp
                ),
            };
            let mut ch_vec: Vec<(String, usize)> = ra.champs.into_iter().collect();
            ch_vec.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let top_champs: Vec<String> = ch_vec.into_iter().take(2).map(|(n, _)| n).collect();
            let can_tag = (ra.games >= 8 && total >= 25) || ra.games >= 12;
            let (tag, tag_tone) = if !can_tag {
                (None, None)
            } else if r_wr + WR_EPS >= win_rate + 6.0 && r_wr + WR_EPS >= 56.0 {
                (Some("高胜率".to_string()), Some("gold".to_string()))
            } else if (role_name == "软辅功能"
                && r_wr + WR_EPS >= win_rate + 2.0
                && r_wr + WR_EPS >= 52.0)
                || (r_wr + WR_EPS >= win_rate + 3.0 && r_wr + WR_EPS >= 54.0)
            {
                (Some("上分密码".to_string()), Some("emerald".to_string()))
            } else if r_wr - WR_EPS <= win_rate - 6.0 && r_wr - WR_EPS <= 45.0 {
                (Some("短板".to_string()), Some("rose".to_string()))
            } else {
                (None, None)
            };
            AnnualRoleStat {
                role: role_name,
                games: ra.games,
                share_pct,
                win_rate: r_wr,
                avg_score: r_sc,
                avg_kp: r_kp,
                primary_metric_text,
                top_champs,
                tag,
                tag_tone,
            }
        })
        .collect();

    let spotlight = select_playstyle_spotlight(&SpotlightInput {
        total_games: total,
        hs_sample_games: ally_hs_present_games,
        dmg_top_games,
        dmg_top_wins,
        tank_top_games,
        tank_top_wins,
        hs_top_games,
        hs_top_wins,
        top_role: top_role_name.as_deref(),
        persona_title: &persona_title,
    });

    let mut top_items_raw: Vec<(u32, usize, usize)> =
        item_map.into_iter().map(|(id, (g, w))| (id, g, w)).collect();
    top_items_raw.sort_by_key(|b| std::cmp::Reverse(b.1));
    let top_items: Vec<AnnualItemUsage> = top_items_raw
        .into_iter()
        .take(5)
        .map(|(id, g, w)| {
            let meta = catalog.get_item(id);
            AnnualItemUsage {
                id,
                name: meta.map(|m| m.name.clone()).unwrap_or_else(|| format!("#{id}")),
                icon_url: meta.map(|m| m.icon_url.clone()).unwrap_or_default(),
                games: g,
                win_rate: ((w as f64 / g.max(1) as f64) * 100.0).round() as u32,
            }
        })
        .collect();

    // P08 Quirk Dossier (8-rule empirically calibrated Top 3 + dynamic stamp)
    let quirks = build_quirks_dossier(&QuirksInput {
        total_games: total,
        overall_wr: win_rate,
        gw_needed,
        gw_zero_team,
        gw_zero_team_wins,
        gw_me_bought,
        gw_me_bought_wins,
        shield_needed,
        shield_zero_team,
        shield_me_bought,
        jg_no_crit,
        syh_no_hs,
        turret_carry_games,
        session_count,
        end_on_win_pct,
        stubborn_win_sessions,
        snowball_games,
        avg_snowballs,
        late_night_games,
        late_night_wins,
        ally_hs_present_games,
        hs_ge10k_games: ally_hs_ge10k_games,
        hs_ge15k_games: ally_hs_ge15k_games,
        enchanter_games,
        enchanter_wins,
        enchanter_hs_sum,
        enchanter_hs_present_games,
        enchanter_kp_sum,
    });

    // P12 Social Bonds
    let frequent_allies: HashSet<&String> = ally_map
        .iter()
        .filter(|(_, st)| st.games >= 3)
        .map(|(p, _)| p)
        .collect();
    let party_games = valid_entries
        .iter()
        .filter(|(m, me, _, _)| {
            m.participants
                .iter()
                .any(|p| p.team_id == me.team_id && frequent_allies.contains(&p.puuid))
        })
        .count();
    let party_pct = ((party_games as f64 / total as f64) * 100.0).round() as u32;

    let mut sorted_allies: Vec<(&String, &AllyAgg)> = ally_map.iter().collect();
    sorted_allies.sort_by(|a, b| b.1.games.cmp(&a.1.games).then_with(|| b.1.wins.cmp(&a.1.wins)));

    let mut excluded_duo_puuids: HashSet<&String> = HashSet::new();
    let duo1 = sorted_allies
        .first()
        .filter(|(_, a)| a.games >= 2)
        .map(|(pid, a)| {
            excluded_duo_puuids.insert(*pid);
            let fav_cid = a
                .champs
                .iter()
                .max_by_key(|(_, &c)| c)
                .map(|(&cid, _)| cid);
            TopDuoCard {
                name: if a.name.is_empty() {
                    "神秘搭子".to_string()
                } else {
                    a.name.clone()
                },
                games: a.games,
                win_rate: round1((a.wins as f64 / a.games as f64) * 100.0),
                fav_champ: fav_cid.map(|cid| champ_brief(cid, catalog)),
            }
        });

    let duo2 = sorted_allies
        .get(1)
        .filter(|(_, a)| a.games >= 2)
        .map(|(pid, a)| {
            excluded_duo_puuids.insert(*pid);
            SquadPersonStat {
                name: if a.name.is_empty() {
                    "神秘搭子".to_string()
                } else {
                    a.name.clone()
                },
                games: a.games,
                win_rate: round1((a.wins as f64 / a.games as f64) * 100.0),
            }
        });

    let lucky_stranger = ally_map
        .iter()
        .filter(|(pid, a)| {
            !excluded_duo_puuids.contains(pid) && (2..=6).contains(&a.games) && !a.name.is_empty()
        })
        .max_by(|a, b| {
            let wa = a.1.wins as f64 / a.1.games as f64;
            let wb = b.1.wins as f64 / b.1.games as f64;
            wa.total_cmp(&wb).then_with(|| a.1.games.cmp(&b.1.games))
        })
        .map(|(_, a)| SquadPersonStat {
            name: a.name.clone(),
            games: a.games,
            win_rate: round1((a.wins as f64 / a.games as f64) * 100.0),
        });

    let nemesis = enemy_player_map
        .values()
        .filter(|e| e.games >= 2 && !e.name.is_empty())
        .min_by(|a, b| {
            let wa = a.wins as f64 / a.games as f64;
            let wb = b.wins as f64 / b.games as f64;
            wa.total_cmp(&wb).then_with(|| b.games.cmp(&a.games))
        })
        .map(|e| SquadPersonStat {
            name: e.name.clone(),
            games: e.games,
            win_rate: round1((e.wins as f64 / e.games as f64) * 100.0),
        });

    let feared_min = if total >= 50 { 8 } else { 4 };
    let mut feared_vec: Vec<(i64, usize, usize)> = enemy_champ_map
        .into_iter()
        .filter(|(_, (g, _))| *g >= feared_min)
        .map(|(cid, (g, w))| (cid, g, w))
        .collect();
    feared_vec.sort_by(|a, b| {
        let wa = a.2 as f64 / a.1 as f64;
        let wb = b.2 as f64 / b.1 as f64;
        wa.total_cmp(&wb).then_with(|| b.1.cmp(&a.1))
    });
    let feared_champs: Vec<FearedEnemyChamp> = feared_vec
        .into_iter()
        .take(3)
        .map(|(cid, g, w)| FearedEnemyChamp {
            champ: champ_brief(cid, catalog),
            games: g,
            win_rate: ((w as f64 / g as f64) * 100.0).round() as u32,
        })
        .collect();

    // Cover splash uses hidden carry (if distinct) so P01 & P05 never repeat art
    let cover_champ = carry_card
        .as_ref()
        .map(|c| c.champ.clone())
        .or_else(|| top_card.as_ref().map(|c| c.champ.clone()));

    AnnualReportPayload {
        year,
        puuid: puuid.to_string(),
        game_name,
        tag_line,
        cover_champ,
        sync_meta,
        overview: AnnualOverview {
            games: total,
            wins,
            win_rate,
            total_hours,
            kda: overall_kda,
            penta,
            quadra,
            triple,
            double,
            max_win_streak: max_w,
            date_range,
            avg_score: if all_score_cnt > 0 {
                Some(round2(all_score_sum / all_score_cnt as f64))
            } else {
                None
            },
            avg_kp: if all_kp_cnt > 0 {
                Some(round1((all_kp_sum / all_kp_cnt as f64) * 100.0))
            } else {
                None
            },
            low_sample: total < 15,
        },
        rhythm: AnnualRhythmSection {
            session_count,
            end_on_win_pct,
            stubborn_win_sessions,
            busiest_day,
            busiest_games: bd_g,
            busiest_hours: round1(bd_sec as f64 / 3600.0),
            monthly,
        },
        mmr: AnnualMmrSection {
            est_mmr,
            tier_label: tier_label.to_string(),
            tier_step_index,
            ranked_pool_size: ranked_map.len(),
            pool_percentile,
            best_form_month: best_form.map(|(m, _)| m),
            best_form_score: best_form.map(|(_, s)| s),
        },
        schedule: AnnualScheduleSection {
            hourly: hourly.to_vec(),
            peak_hour,
            peak_hour_games,
            late_night_games,
            best_weekday: weekday_zh(best_wd_idx).to_string(),
            best_weekday_wr: best_wd_wr,
            latest_win: latest_win.map(|(_, b)| b),
            dead_hours,
            dead_movies,
        },
        champs: AnnualChampContrastSection {
            top: top_card,
            carry: carry_card,
            trap: trap_card,
            headline_kicker,
            same_as_carry,
            min_sample_threshold: champ_min_sample,
        },
        augments: AnnualAugmentsSection {
            favorite: favorite_aug,
            prismatic_pct,
            gold_pct,
            silver_pct,
            best: best_augs,
            worst: worst_augs,
            min_sample_threshold: aug_min_sample,
        },
        playstyle: AnnualPlaystyleSection {
            persona_title,
            persona_subtitle,
            dmg_top_games,
            dmg_top_wr: if dmg_top_games > 0 {
                round1((dmg_top_wins as f64 / dmg_top_games as f64) * 100.0)
            } else {
                0.0
            },
            rel_dmg_pct,
            rel_tank_pct,
            rel_death_pct,
            spotlight,
            roles,
            top_items,
        },
        quirks,
        highlights: AnnualHighlightsSection {
            best_game: best_game.map(|(_, _, h)| h),
            max_kills: max_kills.map(|(v, c, d)| SingleMatchRecord {
                value: v as f64,
                display_value: format!("{v} 杀"),
                champ_name: c,
                date: d,
            }),
            max_dmg: max_dmg.map(|(v, c, d)| SingleMatchRecord {
                value: v,
                display_value: format!("{:.2} 万", v / 10_000.0),
                champ_name: c,
                date: d,
            }),
            max_tank: max_tank.map(|(v, c, d)| SingleMatchRecord {
                value: v,
                display_value: format!("{:.2} 万", v / 10_000.0),
                champ_name: c,
                date: d,
            }),
            max_assists: max_assists.map(|(v, c, d)| SingleMatchRecord {
                value: v as f64,
                display_value: format!("{v} 次"),
                champ_name: c,
                date: d,
            }),
            max_ally_hs: max_ally_hs.map(|(v, c, d)| SingleMatchRecord {
                value: v,
                display_value: format!("{:.2} 万", v / 10_000.0),
                champ_name: c,
                date: d,
            }),
            max_turret: max_turret.map(|(v, c, d)| SingleMatchRecord {
                value: v,
                display_value: format!("{:.2} 万", v / 10_000.0),
                champ_name: c,
                date: d,
            }),
        },
        clutch: AnnualClutchSection {
            upgraded_games,
            total_games: total,
            max_crit: max_crit.map(|(v, c, d)| SingleMatchRecord {
                value: v as f64,
                display_value: format!("{v}"),
                champ_name: c,
                date: d,
            }),
            longest_life_sec: longest_life.0,
            longest_life_champ: longest_life.1,
            longest_life_date: longest_life.2,
            survived_single_digit_hp,
            survived_three_immobilizes,
            max_three_immobilizes_in_game: max_three_immob_game,
            outnumbered_kills,
            max_outnumbered_in_game: max_outnumbered_game,
            multikills_after_flash,
        },
        mechanics: AnnualMechanicsSection {
            upgraded_games,
            snowballs_hit,
            snowball_games,
            avg_snowballs_per_game: avg_snowballs,
            skillshots_dodged,
            flawless_aces,
            solo_kills,
            total_cc_min: round1(total_cc_sec / 60.0),
            q_casts,
            w_casts,
            e_casts,
            r_casts,
            flash_key: if flash_f >= flash_d {
                "F".to_string()
            } else {
                "D".to_string()
            },
            flash_key_games: flash_f.max(flash_d),
        },
        social: AnnualSocialSection {
            party_pct,
            duo1,
            duo2,
            lucky_stranger,
            nemesis,
            feared_champs,
        },
    }
}

struct PersonaInput {
    total_games: usize,
    overall_wr: f64,
    kda: f64,
    rel_dmg: i32,
    rel_tank: i32,
    rel_death: i32,
    rel_mitigated: i32,
    rel_cc: i32,
    dmg_top_rate: f64,
    kill_share: f64,
    penta: u32,
    quadra: u32,
    ally_hs_present_games: usize,
    avg_ally_heal_shield: f64,
    ally_hs_rate: f64,
    enchanter_ratio: f64,
    turret_share_avg: f64,
    snowball_games: usize,
    avg_snowballs: f64,
    snowball_rate: f64,
}

fn derive_persona(p: &PersonaInput) -> (String, String) {
    // Unified empirical quantile scale across all 11 combat archetypes:
    // passing an archetype's entry gate starts at 1.0, empirical P95 maps to 2.0, capped at 2.5.
    let norm = |val: f64, gate: f64, p95: f64| -> f64 {
        if !val.is_finite() || (p95 - gate).abs() < f64::EPSILON {
            1.0
        } else {
            (1.0 + (val - gate) / (p95 - gate)).clamp(1.0, 2.5)
        }
    };

    let mut cands: Vec<(&'static str, f64)> = Vec::new();

    // 1. 精准炮台主宰 (high dmg + disciplined survival)
    if p.rel_dmg >= 8 && p.rel_death <= 2 {
        let s = 0.65 * norm(p.rel_dmg as f64, 8.0, 22.0)
            + 0.35 * norm((-p.rel_death) as f64, -2.0, 12.0);
        cands.push(("精准炮台主宰", s));
    }
    // 2. 暴力输出狂想家 (high dmg + aggressive trades)
    if p.rel_dmg >= 8 && p.rel_death > 2 {
        let s = 0.70 * norm(p.rel_dmg as f64, 8.0, 24.0)
            + 0.30 * norm(p.rel_death as f64, 2.0, 16.0);
        cands.push(("暴力输出狂想家", s));
    }
    // 3. 绝对火力核心 (consistently tops team damage even if random supports dampen raw rel_dmg)
    if p.total_games >= 10 && p.dmg_top_rate >= 0.30 && p.rel_dmg >= 4 {
        let s = 0.75 * norm(p.dmg_top_rate, 0.30, 0.44) + 0.25 * norm(p.rel_dmg as f64, 4.0, 24.0);
        cands.push(("绝对火力核心", s));
    }
    // 4. 团战收割机器 (high kill share & multikill bursts)
    if p.total_games >= 10 && (p.kill_share >= 0.242 || (p.penta >= 2 && p.kill_share >= 0.22)) {
        let burst_rate =
            (p.penta as f64 * 2.5 + p.quadra as f64 * 0.7) / (p.total_games as f64).max(20.0);
        let s = 0.72 * norm(p.kill_share, 0.242, 0.275) + 0.28 * norm(burst_rate, 0.08, 0.42);
        cands.push(("团战收割机器", s));
    }
    // 5. 不死钢铁城墙 (high tank + high mitigation + controlled deaths)
    if p.rel_tank >= 8 && p.rel_mitigated >= 12 && p.rel_death <= 5 {
        let s =
            0.50 * norm(p.rel_tank as f64, 8.0, 23.0) + 0.50 * norm(p.rel_mitigated as f64, 12.0, 36.0);
        cands.push(("不死钢铁城墙", s));
    }
    // 6. 前排冲锋永动机 (high tank + fearless engage)
    if p.rel_tank >= 8 && (p.rel_death > 5 || p.rel_mitigated < 12) {
        let s =
            0.65 * norm(p.rel_tank as f64, 8.0, 23.0) + 0.35 * norm(p.rel_death as f64, 0.0, 15.0);
        cands.push(("前排冲锋永动机", s));
    }
    // 7. 雪球先手疯子 (high snowball pick rate & hit rate)
    if p.snowball_games >= 8 && p.avg_snowballs >= 8.8 && p.snowball_rate >= 0.65 {
        let s = 0.70 * norm(p.avg_snowballs, 8.8, 11.0) + 0.30 * norm(p.snowball_rate, 0.65, 0.96);
        cands.push(("雪球先手疯子", s));
    }
    // 8. 幕后控场大师 (standout CC + disciplined survival / high KDA)
    if p.rel_cc >= 14 && (p.rel_death <= 0 || p.kda >= 3.2) {
        let s = 0.75 * norm(p.rel_cc as f64, 14.0, 40.0) + 0.25 * norm(p.kda, 3.0, 4.1);
        cands.push(("幕后控场大师", s));
    }
    // 9. 团队奶盾后勤官 (requires BOTH high mean AND consistent support frequency to avoid outlier skew)
    if p.ally_hs_present_games >= 10
        && p.avg_ally_heal_shield >= 2_400.0
        && p.ally_hs_rate >= 0.22
    {
        // Enchanter mains naturally carry high KDA & low deaths as a side-effect of the role;
        // give genuine high-share enchanters a proportional identity bonus so 精致保命艺术家 doesn't overshadow them.
        let role_bonus = ((p.enchanter_ratio - 0.25).max(0.0) * 2.2).min(0.45);
        let s = (0.55 * norm(p.avg_ally_heal_shield, 2_400.0, 4_200.0)
            + 0.45 * norm(p.ally_hs_rate, 0.22, 0.36)
            + role_bonus)
            .min(2.5);
        cands.push(("团队奶盾后勤官", s));
    }
    // 10. 精致保命艺术家 (low deaths + silky KDA)
    if p.rel_death <= -6 || (p.rel_death <= -3 && p.kda >= 3.55) {
        let s = 0.55 * norm((-p.rel_death) as f64, 3.0, 14.0) + 0.45 * norm(p.kda, 3.4, 4.3);
        cands.push(("精致保命艺术家", s));
    }
    // 11. 拆塔工程狂魔 (carries tower destruction)
    if p.total_games >= 10 && p.turret_share_avg >= 0.260 {
        let s = norm(p.turret_share_avg, 0.260, 0.300);
        cands.push(("拆塔工程狂魔", s));
    }

    cands.sort_by(|a, b| b.1.total_cmp(&a.1));
    let title = match cands.first() {
        Some(&(best, _)) => best,
        _ => {
            if p.rel_death >= 6 {
                "血战到底狂战士"
            } else if p.overall_wr >= 52.0 && p.total_games >= 20 {
                "六边形稳健战神"
            } else {
                "海斗乐子发明家"
            }
        }
    };

    let subtitle = match title {
        "精准炮台主宰" => {
            let death_note = if p.rel_death < 0 {
                format!("阵亡压低到同场 {}%", p.rel_death)
            } else if p.rel_death == 0 {
                "阵亡稳稳守在同场均值线".to_string()
            } else {
                format!("阵亡稳控在同场 +{}% 以内", p.rel_death)
            };
            format!(
                "输出高于同场 +{}%，同时{}，兼具火力压制与拉扯纪律。",
                p.rel_dmg, death_note
            )
        }
        "暴力输出狂想家" => format!(
            "输出高于同场 +{}%、阵亡也高出 +{}%，宁可倒在输出位也要把伤害打满。",
            p.rel_dmg, p.rel_death
        ),
        "绝对火力核心" => format!(
            "{:.1}% 的对局拿下全队伤害第一（输出高于同场 +{}%），队伍想赢基本看你脸色。",
            p.dmg_top_rate * 100.0,
            p.rel_dmg
        ),
        "团战收割机器" => {
            if p.penta > 0 {
                format!(
                    "一人独揽全队 {:.1}% 击杀，全年斩获 {} 次五杀、{} 次四杀，残血进场就是你的收割秀。",
                    p.kill_share * 100.0,
                    p.penta,
                    p.quadra
                )
            } else if p.quadra > 0 {
                format!(
                    "一人独揽全队 {:.1}% 击杀并砍下 {} 次四杀，团战收尾总能精准收割人头。",
                    p.kill_share * 100.0,
                    p.quadra
                )
            } else {
                format!(
                    "一人独揽全队 {:.1}% 击杀，总能在混战里稳稳把人头装进口袋。",
                    p.kill_share * 100.0
                )
            }
        }
        "不死钢铁城墙" => format!(
            "承伤高于同场 +{}%、自我减伤 +{}%，顶在最前排还能稳控阵亡，堪称移动堡垒。",
            p.rel_tank, p.rel_mitigated
        ),
        "前排冲锋永动机" => format!(
            "承伤高于同场 +{}%，团战号角一响就第一个冲进人群替队友吃满技能。",
            p.rel_tank
        ),
        "雪球先手疯子" => format!(
            "{:.0}% 的对局必带雪球，场均精准砸中 {:.1} 发，有雪球就绝不手软的先手狂人。",
            p.snowball_rate * 100.0,
            p.avg_snowballs
        ),
        "幕后控场大师" => format!(
            "控制时长高出同场 +{}%（年度 KDA {:.2}），用连环控制把对面按在原地打。",
            p.rel_cc, p.kda
        ),
        "团队奶盾后勤官" => {
            let hs_txt = if p.avg_ally_heal_shield >= 10_000.0 {
                format!("{}治疗与护盾", fmt_wan_or_int(p.avg_ally_heal_shield))
            } else {
                format!("{} 点治疗与护盾", fmt_wan_or_int(p.avg_ally_heal_shield))
            };
            format!(
                "全对局场均给队友提供 {hs_txt}，{:.0}% 的对局奶盾 ≥2,000，队友续命全靠你兜底。",
                p.ally_hs_rate * 100.0
            )
        }
        "精致保命艺术家" => format!(
            "阵亡比同场少 {}%，年度 KDA 高达 {:.2}，懂得拉扯与止损，绝不白给一个多余人头。",
            -p.rel_death, p.kda
        ),
        "拆塔工程狂魔" => format!(
            "一人包办全队 {:.1}% 的防御塔伤害，别人忙着打架你眼里只有推平对面水晶。",
            p.turret_share_avg * 100.0
        ),
        "血战到底狂战士" => format!(
            "阵亡高出同场 +{}%，不管拿到什么英雄都绝不畏手畏脚，主打一个有团必接、干就完了。",
            p.rel_death
        ),
        "六边形稳健战神" => format!(
            "各项攻防数据均衡无短板，年度胜率稳居 {:.1}%（KDA {:.2}），团队最安心的兜底拼图。",
            p.overall_wr, p.kda
        ),
        _ => format!(
            "输出、承伤与阵亡都恰到好处，不被单一打法束缚（年度 KDA {:.2}），海斗本来就是怎么开心怎么玩。",
            p.kda
        ),
    };
    (title.to_string(), subtitle)
}

struct QuirksInput {
    total_games: usize,
    overall_wr: f64,
    gw_needed: usize,
    gw_zero_team: usize,
    gw_zero_team_wins: usize,
    gw_me_bought: usize,
    gw_me_bought_wins: usize,
    shield_needed: usize,
    shield_zero_team: usize,
    shield_me_bought: usize,
    jg_no_crit: usize,
    syh_no_hs: usize,
    turret_carry_games: usize,
    session_count: usize,
    end_on_win_pct: u32,
    stubborn_win_sessions: usize,
    snowball_games: usize,
    avg_snowballs: f64,
    late_night_games: usize,
    late_night_wins: usize,
    ally_hs_present_games: usize,
    hs_ge10k_games: usize,
    hs_ge15k_games: usize,
    enchanter_games: usize,
    enchanter_wins: usize,
    enchanter_hs_sum: f64,
    enchanter_hs_present_games: usize,
    enchanter_kp_sum: f64,
}

struct QuirkCandidate {
    score: f64,
    stamp: &'static str,
    headline: &'static str,
    entry: QuirkDossierEntry,
}

fn build_quirks_dossier(q: &QuirksInput) -> AnnualQuirksSection {
    let mut cands: Vec<QuirkCandidate> = Vec::new();
    let total_f = q.total_games.max(1) as f64;
    let ench_ratio = q.enchanter_games as f64 / total_f;

    // 1. Grievous Wounds (conscientious vs pure-DPS faith)
    if q.gw_needed >= 5 {
        let me_buy_ratio = q.gw_me_bought as f64 / q.gw_needed as f64;
        let zero_ratio = q.gw_zero_team as f64 / q.gw_needed as f64;
        let zero_wr = round1((q.gw_zero_team_wins as f64 / q.gw_zero_team.max(1) as f64) * 100.0);
        let me_wr = round1((q.gw_me_bought_wins as f64 / q.gw_me_bought.max(1) as f64) * 100.0);
        if me_buy_ratio >= 0.35 {
            cands.push(QuirkCandidate {
                score: 0.88 + ((me_buy_ratio - 0.35) * 1.8).min(0.65),
                stamp: "团队隐形保姆",
                headline: "别人忙着出神装\n你默默掏出重伤兜底",
                entry: QuirkDossierEntry {
                    badge: "团队最后的良心".to_string(),
                    tone: "emerald".to_string(),
                    stat_text: format!("{} / {} 场主动补重伤", q.gw_me_bought, q.gw_needed),
                    copy: format!(
                        "面对 {} 场敌方狂奶 2.2 万+ 的对局，有 {:.0}% 是你主动掏出重伤稳住团战（胜率 {me_wr}%）。",
                        q.gw_needed,
                        me_buy_ratio * 100.0
                    ),
                },
            });
        } else if q.gw_zero_team >= 4
            && zero_ratio >= 0.48
            && me_buy_ratio <= 0.15
            && ench_ratio < 0.35
        {
            let copy = if zero_wr >= q.overall_wr {
                if q.gw_me_bought == 0 {
                    format!(
                        "全年遇到 {} 场对面狂奶 2.2 万+ 的局，有 {} 场全队 0 重伤且你自己 1 件未出——妙的是靠纯伤害硬灌居然赢了 {zero_wr}%。",
                        q.gw_needed, q.gw_zero_team
                    )
                } else if me_wr < zero_wr {
                    format!(
                        "全年遇到 {} 场对面狂奶 2.2 万+ 的局，有 {} 场你们全队 0 重伤——妙的是硬灌居然赢了 {zero_wr}%；反倒自己肯掏重伤的 {} 场多在逆风救火（{me_wr}%）。",
                        q.gw_needed, q.gw_zero_team, q.gw_me_bought
                    )
                } else {
                    format!(
                        "全年遇到 {} 场对面狂奶 2.2 万+ 的局，有 {} 场你们全队 0 重伤却仍凭火力赢下 {zero_wr}%（自己掏重伤的 {} 场胜率也有 {me_wr}%）。",
                        q.gw_needed, q.gw_zero_team, q.gw_me_bought
                    )
                }
            } else {
                format!(
                    "全年遇到 {} 场对面狂奶 2.2 万+ 的局，有 {} 场全队一件重伤没出——嘴硬硬灌的胜率只有 {zero_wr}%，比你均值低了 {:.1}%。",
                    q.gw_needed,
                    q.gw_zero_team,
                    (q.overall_wr - zero_wr).max(0.0)
                )
            };
            cands.push(QuirkCandidate {
                score: 0.76 + ((zero_ratio - 0.48).max(0.0) * 2.4).min(0.65),
                stamp: "纯输出原教旨",
                headline: "只要秒得够快\n功能装就是多余",
                entry: QuirkDossierEntry {
                    badge: "高额伤害信仰者".to_string(),
                    tone: "red".to_string(),
                    stat_text: format!("{} / {} 场全队 0 重伤", q.gw_zero_team, q.gw_needed),
                    copy,
                },
            });
        }
    }

    // 2. Serpent's Fang
    if q.shield_needed >= 3 {
        let sf_zero_ratio = q.shield_zero_team as f64 / q.shield_needed as f64;
        if q.shield_needed >= 4
            && q.shield_zero_team >= 3
            && sf_zero_ratio >= 0.65
            && q.shield_me_bought * 4 <= q.shield_needed
        {
            cands.push(QuirkCandidate {
                score: 0.72 + ((sf_zero_ratio - 0.65).max(0.0) * 1.5).min(0.50),
                stamp: "徒手拆盾流",
                headline: "护盾面前众生平等\n一拳一拳纯手工砸穿",
                entry: QuirkDossierEntry {
                    badge: "直面厚盾的勇者".to_string(),
                    tone: "gold".to_string(),
                    stat_text: format!("{} / {} 场全队 0 破盾", q.shield_zero_team, q.shield_needed),
                    copy: format!(
                        "面对 {} 场敌方狂套 1.5 万+ 队友护盾的对局，有 {} 场全队 0 破盾，主打“护盾面前众生平等，一拳一拳纯手工砸穿”。",
                        q.shield_needed, q.shield_zero_team
                    ),
                },
            });
        } else if q.shield_me_bought >= 2 {
            let buy_ratio = q.shield_me_bought as f64 / q.shield_needed as f64;
            cands.push(QuirkCandidate {
                score: 0.86 + (buy_ratio * 0.75).min(0.60),
                stamp: "护盾粉碎机",
                headline: "敢在海斗叠厚盾\n一刀蛇牙撕成碎纸",
                entry: QuirkDossierEntry {
                    badge: "护盾粉碎机".to_string(),
                    tone: "emerald".to_string(),
                    stat_text: format!("{} 场精准出蛇牙", q.shield_me_bought),
                    copy: format!(
                        "面对 {} 场厚盾阵容，你果断亮出巨蛇之牙把对面护盾撕成碎纸。",
                        q.shield_needed
                    ),
                },
            });
        }
    }

    // 3. Augment x Item mismatch
    let aug_mismatch = q.jg_no_crit + q.syh_no_hs;
    let aug_ratio = aug_mismatch as f64 / total_f;
    if aug_mismatch >= 3 && aug_ratio >= 0.03 {
        let (stat_text, copy) = if q.jg_no_crit >= q.syh_no_hs {
            (
                format!("{} 场珠光 0 暴击", q.jg_no_crit),
                format!(
                    "有 {} 场拿了棱彩「珠光护手」却一件暴击装没补——符文和出装各打各的，但爽感绝不打折。",
                    q.jg_no_crit
                ),
            )
        } else {
            (
                format!("{} 场钢化没出心之钢", q.syh_no_hs),
                format!(
                    "有 {} 场拿了「钢化你心」却临阵变卦没买心之钢，主打一个随心所欲。",
                    q.syh_no_hs
                ),
            )
        };
        cands.push(QuirkCandidate {
            score: 0.78 + ((aug_ratio - 0.03).max(0.0) * 14.0).min(0.60),
            stamp: "海克斯随缘流",
            headline: "符文和出装各打各的\n但爽感绝不打折",
            entry: QuirkDossierEntry {
                badge: "海克斯随缘流大师".to_string(),
                tone: "gold".to_string(),
                stat_text,
                copy,
            },
        });
    }

    // 4. Stubborn "must end on a win" (不赢不睡强迫症)
    let stub_ratio = q.stubborn_win_sessions as f64 / q.session_count.max(1) as f64;
    if (q.stubborn_win_sessions >= 3 && stub_ratio >= 0.10 && q.session_count >= 6)
        || (q.end_on_win_pct >= 72 && q.session_count >= 10)
    {
        cands.push(QuirkCandidate {
            score: 0.80
                + (stub_ratio * 1.4).min(0.40)
                + (((q.end_on_win_pct as f64 - 65.0).max(0.0) / 30.0).min(0.35)),
            stamp: "不赢不睡战士",
            headline: "连跪绝不轻易下线\n必须赢一把才肯关机",
            entry: QuirkDossierEntry {
                badge: "不赢不睡强迫症".to_string(),
                tone: "gold".to_string(),
                stat_text: format!(
                    "{}% 赢局收尾 · {} 次逆转收官",
                    q.end_on_win_pct, q.stubborn_win_sessions
                ),
                copy: format!(
                    "全年 {} 次连开里有 {}% 以胜利收尾，其中 {} 次连输 2 场以上仍咬牙死磕到赢一把才肯下线。",
                    q.session_count, q.end_on_win_pct, q.stubborn_win_sessions
                ),
            },
        });
    }

    // 5. Snowball Maniac (雪球二段强迫症)
    if q.snowball_games >= 8 && q.avg_snowballs >= 9.2 {
        cands.push(QuirkCandidate {
            score: 0.84 + ((q.avg_snowballs - 9.0) / 2.5).min(0.65),
            stamp: "雪球二段狂魔",
            headline: "砸中雪球绝不犹豫\n二段不飞浑身难受",
            entry: QuirkDossierEntry {
                badge: "雪球二段强迫症".to_string(),
                tone: "emerald".to_string(),
                stat_text: format!("场均命中 {:.1} 发雪球", q.avg_snowballs),
                copy: format!(
                    "在 {} 场带雪球的深度记录对局里，你场均砸中 {:.1} 发——只要屏幕亮起雪球标记，手指就已经按下二段。",
                    q.snowball_games, q.avg_snowballs
                ),
            },
        });
    }

    // 6. Late-Night Owl (凌晨修仙战神 / 红温夜猫子)
    let late_ratio = q.late_night_games as f64 / total_f;
    if q.late_night_games >= 10 && late_ratio >= 0.20 {
        let late_wr = round1((q.late_night_wins as f64 / q.late_night_games as f64) * 100.0);
        let late_pct = (late_ratio * 100.0).round() as u32;
        if late_wr >= q.overall_wr + 2.0 {
            cands.push(QuirkCandidate {
                score: 0.80
                    + ((late_ratio - 0.20) * 1.8).min(0.45)
                    + ((late_wr - q.overall_wr) / 15.0).min(0.30),
                stamp: "凌晨修仙战神",
                headline: "越过零点手越发烫\n凌晨才是你的主场",
                entry: QuirkDossierEntry {
                    badge: "深夜手感暴走".to_string(),
                    tone: "emerald".to_string(),
                    stat_text: format!("凌晨 {} 场 ({late_pct}%) · 胜率 {late_wr}%", q.late_night_games),
                    copy: format!(
                        "0–5 点共打了 {} 场（占全年 {late_pct}%），深夜胜率高达 {late_wr}%，比日常还猛 {:.1}%。",
                        q.late_night_games,
                        (late_wr - q.overall_wr).max(0.0)
                    ),
                },
            });
        } else {
            cands.push(QuirkCandidate {
                score: 0.76 + ((late_ratio - 0.20) * 1.8).min(0.45),
                stamp: "红温夜猫子",
                headline: "凌晨三点还在匹配\n越困越想再来一把",
                entry: QuirkDossierEntry {
                    badge: "凌晨修仙上头党".to_string(),
                    tone: "gold".to_string(),
                    stat_text: format!("凌晨 {} 场 ({late_pct}%) · 胜率 {late_wr}%", q.late_night_games),
                    copy: format!(
                        "全年有 {} 场（{late_pct}%）在凌晨 0–5 点激战，深夜胜率 {late_wr}%，主打一个熬最深的夜打最野的团。",
                        q.late_night_games
                    ),
                },
            });
        }
    }

    // 7. Turret Carry (拆塔工程队长)
    let t_ratio = q.turret_carry_games as f64 / total_f;
    if q.turret_carry_games >= 4 && t_ratio >= 0.10 {
        cands.push(QuirkCandidate {
            score: 0.78 + ((t_ratio - 0.10) * 4.5).min(0.62),
            stamp: "拆塔工程队长",
            headline: "队友在前面疯狂打架\n你在后面偷偷拆家",
            entry: QuirkDossierEntry {
                badge: "拆塔工程队长".to_string(),
                tone: "emerald".to_string(),
                stat_text: format!("{} 场扛起半壁推塔", q.turret_carry_games),
                copy: format!(
                    "有 {} 场你一个人打了全队 45% 以上的防御塔伤害，队友在打架，你在偷偷拆家。",
                    q.turret_carry_games
                ),
            },
        });
    }

    // 8. Walking Fountain (团战移动泉水 — calibrated dual-gate for true enchanter / high-HS players)
    let hs_sample_f = q.ally_hs_present_games.max(1) as f64;
    let hs15_ratio = q.hs_ge15k_games as f64 / hs_sample_f;
    if q.total_games >= 15
        && ((q.hs_ge15k_games >= 8 && hs15_ratio >= 0.05)
            || (q.enchanter_games >= 10 && ench_ratio >= 0.22 && q.hs_ge10k_games >= 6))
    {
        let stat_text = if q.hs_ge15k_games >= 8 {
            format!("{} 场奶盾 1.5 万+", q.hs_ge15k_games)
        } else {
            format!("{} 场奶盾破万", q.hs_ge10k_games)
        };
        let copy = if q.enchanter_games >= 3 {
            let ench_wr = round1((q.enchanter_wins as f64 / q.enchanter_games as f64) * 100.0);
            let ench_kp = round1((q.enchanter_kp_sum / q.enchanter_games as f64) * 100.0);
            if q.enchanter_hs_present_games > 0 {
                let ench_hs = fmt_wan_or_int(
                    q.enchanter_hs_sum / q.enchanter_hs_present_games as f64,
                );
                if q.hs_ge15k_games >= 5 {
                    format!(
                        "全年 {} 场单局队友奶盾破万、{} 场突破 1.5 万；{} 场软辅局场均奶盾 {}、参团率 {:.1}%（胜率 {ench_wr}%）。",
                        q.hs_ge10k_games, q.hs_ge15k_games, q.enchanter_games, ench_hs, ench_kp
                    )
                } else {
                    format!(
                        "全年 {} 场单局队友奶盾破万；{} 场软辅局场均奶盾 {}、参团率 {:.1}%（胜率 {ench_wr}%）。",
                        q.hs_ge10k_games, q.enchanter_games, ench_hs, ench_kp
                    )
                }
            } else if q.hs_ge15k_games >= 5 {
                format!(
                    "全年 {} 场单局队友奶盾破万、{} 场突破 1.5 万；{} 场软辅局参团率 {:.1}%（胜率 {ench_wr}%）。",
                    q.hs_ge10k_games, q.hs_ge15k_games, q.enchanter_games, ench_kp
                )
            } else {
                format!(
                    "全年 {} 场单局队友奶盾破万；{} 场软辅局参团率 {:.1}%（胜率 {ench_wr}%）。",
                    q.hs_ge10k_games, q.enchanter_games, ench_kp
                )
            }
        } else {
            format!(
                "全年 {} 场单局给队友提供破万奶盾、{} 场突破 1.5 万，团战续命全靠你兜底。",
                q.hs_ge10k_games, q.hs_ge15k_games
            )
        };
        cands.push(QuirkCandidate {
            score: 0.84
                + ((hs15_ratio - 0.05).max(0.0) * 3.8).min(0.45)
                + ((ench_ratio - 0.10).max(0.0) * 0.8).min(0.25),
            stamp: "团战移动泉水",
            headline: "队友残血别慌\n你的奶盾永远在路上",
            entry: QuirkDossierEntry {
                badge: "移动泉水".to_string(),
                tone: "emerald".to_string(),
                stat_text,
                copy,
            },
        });
    }

    cands.sort_by(|a, b| b.score.total_cmp(&a.score));
    let (stamp, headline) = cands
        .first()
        .map(|c| (c.stamp, c.headline))
        .unwrap_or(("海斗随缘派", "胜负皆是过客\n快乐才是海斗本质"));
    let entries: Vec<QuirkDossierEntry> = cands.into_iter().take(3).map(|c| c.entry).collect();
    AnnualQuirksSection {
        stamp: stamp.to_string(),
        headline: headline.to_string(),
        entries,
    }
}

fn empty_annual_report(
    year: i32,
    puuid: &str,
    game_name: &str,
    tag_line: &str,
    sync_meta: AnnualSyncMeta,
) -> AnnualReportPayload {
    AnnualReportPayload {
        year,
        puuid: puuid.to_string(),
        game_name: game_name.to_string(),
        tag_line: tag_line.to_string(),
        cover_champ: None,
        sync_meta,
        overview: AnnualOverview {
            games: 0,
            wins: 0,
            win_rate: 0.0,
            total_hours: 0.0,
            kda: 0.0,
            penta: 0,
            quadra: 0,
            triple: 0,
            double: 0,
            max_win_streak: 0,
            date_range: format!("{year}.01.01 – {year}.12.31"),
            avg_score: None,
            avg_kp: None,
            low_sample: true,
        },
        rhythm: AnnualRhythmSection {
            session_count: 0,
            end_on_win_pct: 0,
            stubborn_win_sessions: 0,
            busiest_day: "—".to_string(),
            busiest_games: 0,
            busiest_hours: 0.0,
            monthly: (1..=12)
                .map(|m| AnnualMonthlyPoint {
                    month: m,
                    games: 0,
                    wins: 0,
                    win_rate: 0.0,
                    avg_score: None,
                })
                .collect(),
        },
        mmr: AnnualMmrSection {
            est_mmr: None,
            tier_label: "待估测".to_string(),
            tier_step_index: 4,
            ranked_pool_size: 0,
            pool_percentile: None,
            best_form_month: None,
            best_form_score: None,
        },
        schedule: AnnualScheduleSection {
            hourly: vec![0; 24],
            peak_hour: 21,
            peak_hour_games: 0,
            late_night_games: 0,
            best_weekday: "—".to_string(),
            best_weekday_wr: 0,
            latest_win: None,
            dead_hours: 0.0,
            dead_movies: 0,
        },
        champs: AnnualChampContrastSection {
            top: None,
            carry: None,
            trap: None,
            headline_kicker: "暂无对局记录".to_string(),
            same_as_carry: false,
            min_sample_threshold: 5,
        },
        augments: AnnualAugmentsSection {
            favorite: None,
            prismatic_pct: 0,
            gold_pct: 0,
            silver_pct: 0,
            best: Vec::new(),
            worst: Vec::new(),
            min_sample_threshold: 5,
        },
        playstyle: AnnualPlaystyleSection {
            persona_title: "等待解锁".to_string(),
            persona_subtitle: "今年还没有海克斯大乱斗记录。".to_string(),
            dmg_top_games: 0,
            dmg_top_wr: 0.0,
            rel_dmg_pct: 0,
            rel_tank_pct: 0,
            rel_death_pct: 0,
            spotlight: AnnualPlaystyleSpotlight {
                mode: "dmg".to_string(),
                accent: "gold".to_string(),
                games: 0,
                sample_games: 0,
                win_rate: 0.0,
                title_suffix: "伤害全队第一".to_string(),
                metric_label: "你打主输出时".to_string(),
                compare_badge: None,
            },
            roles: Vec::new(),
            top_items: Vec::new(),
        },
        quirks: AnnualQuirksSection {
            stamp: "待体检".to_string(),
            headline: "暂无诊断记录".to_string(),
            entries: Vec::new(),
        },
        highlights: AnnualHighlightsSection {
            best_game: None,
            max_kills: None,
            max_dmg: None,
            max_tank: None,
            max_assists: None,
            max_ally_hs: None,
            max_turret: None,
        },
        clutch: AnnualClutchSection {
            upgraded_games: 0,
            total_games: 0,
            max_crit: None,
            longest_life_sec: 0,
            longest_life_champ: String::new(),
            longest_life_date: String::new(),
            survived_single_digit_hp: 0,
            survived_three_immobilizes: 0,
            max_three_immobilizes_in_game: 0,
            outnumbered_kills: 0,
            max_outnumbered_in_game: 0,
            multikills_after_flash: 0,
        },
        mechanics: AnnualMechanicsSection {
            upgraded_games: 0,
            snowballs_hit: 0,
            snowball_games: 0,
            avg_snowballs_per_game: 0.0,
            skillshots_dodged: 0,
            flawless_aces: 0,
            solo_kills: 0,
            total_cc_min: 0.0,
            q_casts: 0,
            w_casts: 0,
            e_casts: 0,
            r_casts: 0,
            flash_key: "F".to_string(),
            flash_key_games: 0,
        },
        social: AnnualSocialSection {
            party_pct: 0,
            duo1: None,
            duo2: None,
            lucky_stranger: None,
            nemesis: None,
            feared_champs: Vec::new(),
        },
    }
}

// ---------------------------------------------------------------------------
// 3. Lossless Vertical PNG Slice Stitcher & Desktop Saver
// ---------------------------------------------------------------------------

pub fn stitch_png_slices_to_bytes(slices_base64: &[String]) -> Result<Vec<u8>, String> {
    if slices_base64.is_empty() {
        return Err("没有可导出的画布切片".to_string());
    }
    let mut decoded = Vec::with_capacity(slices_base64.len());
    let mut max_w: u32 = 0;
    let mut total_h: u32 = 0;

    for (idx, raw) in slices_base64.iter().enumerate() {
        let b64 = raw.split_once(',').map(|(_, s)| s).unwrap_or(raw.as_str());
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .map_err(|e| format!("切片 #{idx} Base64 解码失败: {e}"))?;
        let img = image::load_from_memory_with_format(&bytes, ImageFormat::Png)
            .map_err(|e| format!("切片 #{idx} PNG 解析失败: {e}"))?
            .to_rgba8();
        max_w = max_w.max(img.width());
        total_h = total_h
            .checked_add(img.height())
            .ok_or_else(|| "拼接图片高度溢出".to_string())?;
        decoded.push(img);
    }

    if max_w == 0 || total_h == 0 {
        return Err("导出图片尺寸为空".to_string());
    }
    if max_w > 4096 || total_h > 48_000 {
        return Err(format!("导出图片尺寸超出安全上限 ({max_w}x{total_h})"));
    }

    let mut canvas = RgbaImage::from_pixel(max_w, total_h, image::Rgba([246, 242, 233, 255]));
    let mut y_offset = 0u32;
    for slice in &decoded {
        let x_offset = (max_w.saturating_sub(slice.width())) / 2;
        canvas
            .copy_from(slice, x_offset, y_offset)
            .map_err(|e| format!("拼接图像失败: {e}"))?;
        y_offset += slice.height();
    }

    let mut out_buf = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(canvas)
        .write_to(&mut out_buf, ImageFormat::Png)
        .map_err(|e| format!("PNG 编码失败: {e}"))?;
    Ok(out_buf.into_inner())
}

pub fn save_stitched_report_png(
    slices_base64: &[String],
    filename: &str,
) -> Result<String, String> {
    let png_bytes = stitch_png_slices_to_bytes(slices_base64)?;
    let safe_name: String = filename
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' || c == '-' || c == '.' || ('\u{4e00}'..='\u{9fff}').contains(&c) {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    let stem = safe_name
        .strip_suffix(".png")
        .or_else(|| safe_name.strip_suffix(".PNG"))
        .unwrap_or(&safe_name)
        .replace("..", "_")
        .trim_matches(|c| c == '.' || c == ' ')
        .to_string();
    let final_name = if stem.is_empty() {
        "LeagueKit_AnnualReport.png".to_string()
    } else {
        format!("{stem}.png")
    };

    let base_dir: PathBuf = dirs::desktop_dir()
        .or_else(dirs::picture_dir)
        .or_else(dirs::download_dir)
        .ok_or_else(|| "无法定位桌面或图片保存目录".to_string())?;
    let target = base_dir.join(final_name);
    std::fs::write(&target, &png_bytes).map_err(|e| format!("写入 PNG 失败: {e}"))?;
    Ok(target.to_string_lossy().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scoring::DataSourceKind;
    use crate::sources::ddragon::ChampionMeta;
    use crate::storage::AnnualParticipantExtras;

    #[test]
    fn cst_year_boundaries_and_date_conversion_are_exact() {
        let (start_ms, end_ms) = year_range_cst_ms(2026);
        let s = ms_to_cst(start_ms);
        assert_eq!((s.year, s.month, s.day, s.hour, s.minute), (2026, 1, 1, 0, 0));
        let last_sec = ms_to_cst(end_ms - 1000);
        assert_eq!((last_sec.year, last_sec.month, last_sec.day, last_sec.hour), (2026, 12, 31, 23));
        assert_eq!(today_day_key_cst(start_ms), "2026-01-01");
    }

    #[test]
    fn png_stitcher_combines_vertical_slices_losslessly() {
        let img1 = RgbaImage::from_pixel(20, 10, image::Rgba([255, 0, 0, 255]));
        let img2 = RgbaImage::from_pixel(20, 15, image::Rgba([0, 0, 255, 255]));
        let mut b1 = std::io::Cursor::new(Vec::new());
        let mut b2 = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img1)
            .write_to(&mut b1, ImageFormat::Png)
            .unwrap();
        image::DynamicImage::ImageRgba8(img2)
            .write_to(&mut b2, ImageFormat::Png)
            .unwrap();
        let s1 = base64::engine::general_purpose::STANDARD.encode(b1.into_inner());
        let s2 = base64::engine::general_purpose::STANDARD.encode(b2.into_inner());
        let stitched = stitch_png_slices_to_bytes(&[s1, s2]).unwrap();
        let out = image::load_from_memory(&stitched).unwrap().to_rgba8();
        assert_eq!((out.width(), out.height()), (20, 25));
        assert_eq!(out.get_pixel(5, 2).0, [255, 0, 0, 255]);
        assert_eq!(out.get_pixel(5, 20).0, [0, 0, 255, 255]);
    }

    #[test]
    fn annual_aggregation_handles_sessions_clutch_and_quirks() {
        let mut champs = HashMap::new();
        champs.insert(
            81,
            ChampionMeta {
                id: 81,
                key: "Ezreal".into(),
                name: "探险家".into(),
                title: "伊泽瑞尔".into(),
                tags: vec!["Marksman".into()],
                icon_url: "https://ddragon.leagueoflegends.com/cdn/16.24.1/img/champion/Ezreal.png".into(),
                attack_rating: 7,
                magic_rating: 6,
            },
        );
        let cat = DDragonCatalog::from_parts("16.24.1".into(), champs, HashMap::new());
        let (y_start, _) = year_range_cst_ms(2026);
        let mk_p = |puuid: &str, team: u32, win: bool, crit: u32| NormalizedParticipant {
            puuid: puuid.into(),
            game_name: puuid.into(),
            tag_line: "001".into(),
            champion_id: 81,
            team_id: team,
            win,
            kills: 12,
            deaths: 4,
            assists: 18,
            champ_level: 18,
            damage_to_champions: 38_000.0,
            damage_taken: 18_000.0,
            damage_self_mitigated: 6_000.0,
            damage_to_turrets: 3_000.0,
            time_ccing_others: 18.0,
            enemy_champion_immobilizations: Some(4.0),
            heals_on_teammates: Some(0.0),
            shielded_on_teammates: Some(0.0),
            gold_earned: 17_000.0,
            gold_spent: 16_000.0,
            total_time_spent_dead_sec: 70.0,
            spell1_id: 32,
            spell2_id: 4,
            items: [3031, 0, 0, 0, 0, 0, 0],
            augments: vec![],
            cs: 45,
            vision_score: 0.0,
            damage_to_objectives: 0.0,
            team_position: String::new(),
            penta_kills: 0,
            quadra_kills: 1,
            first_blood_kill: false,
            double_kills: 2,
            triple_kills: 1,
            total_heal: 5_000.0,
            magic_damage_to_champions: 10_000.0,
            physical_damage_to_champions: 28_000.0,
            true_damage_to_champions: 0.0,
            solo_kills: 2,
            knock_enemy_into_team_and_kill: 0,
            kills_near_enemy_turret: 0,
            kills_under_own_turret: 0,
            annual_extras: AnnualParticipantExtras {
                schema_ver: ANNUAL_EXTRAS_SCHEMA_VER,
                largest_critical_strike: crit,
                longest_time_spent_living: 240,
                snowballs_hit: 5,
                outnumbered_kills: 3,
                survived_single_digit_hp: 1,
                survived_three_immobilizes: 2,
                multikills_after_aggressive_flash: 1,
                spell1_casts: 80,
                ..Default::default()
            },
        };
        let matches = vec![
            NormalizedMatch {
                game_id: 1,
                platform_match_id: "HN1_1".into(),
                queue_id: 2400,
                game_creation_ms: y_start + 21 * 3600 * 1000,
                game_duration_sec: 900,
                game_mode: "KIWI".into(),
                data_source: DataSourceKind::SgpFull,
                participants: vec![mk_p("me", 100, false, 1200), mk_p("e1", 200, true, 500)],
            },
            NormalizedMatch {
                game_id: 2,
                platform_match_id: "HN1_2".into(),
                queue_id: 2400,
                game_creation_ms: y_start + 21 * 3600 * 1000 + 1_200_000,
                game_duration_sec: 900,
                game_mode: "KIWI".into(),
                data_source: DataSourceKind::SgpFull,
                participants: vec![mk_p("me", 100, false, 1500), mk_p("e1", 200, true, 500)],
            },
            NormalizedMatch {
                game_id: 3,
                platform_match_id: "HN1_3".into(),
                queue_id: 2400,
                game_creation_ms: y_start + 21 * 3600 * 1000 + 2_400_000,
                game_duration_sec: 900,
                game_mode: "KIWI".into(),
                data_source: DataSourceKind::SgpFull,
                participants: vec![mk_p("me", 100, true, 2450), mk_p("e1", 200, false, 500)],
            },
        ];

        let report = aggregate_annual_report_from_matches(
            &matches,
            &HashMap::new(),
            &cat,
            &HexDataSnapshot::default(),
            "me",
            2026,
            "Faker",
            "86543",
            AnnualSyncMeta {
                mode: "cache_only".into(),
                synced_count: 0,
                quota_limited: false,
                quota_unlimited: false,
                cancelled: false,
                hit_match_cap: false,
                notice: None,
                today_deep_sync_used: 0,
                daily_deep_sync_limit: 5,
            },
        );

        assert_eq!(report.overview.games, 3);
        assert_eq!(report.rhythm.session_count, 1);
        assert_eq!(report.rhythm.stubborn_win_sessions, 1);
        assert_eq!(report.clutch.max_crit.as_ref().unwrap().value, 2450.0);
        assert_eq!(report.clutch.outnumbered_kills, 9);
        assert_eq!(report.mechanics.snowballs_hit, 15);
        assert_eq!(report.mechanics.q_casts, 240);
    }

    #[test]
    fn lucky_stranger_excludes_top_duos_and_weekday_prefers_three_plus_games() {
        let cat = DDragonCatalog::default();
        let (y_start, _) = year_range_cst_ms(2026);
        // 2026-01-01 is Thursday; +1 day is Friday
        let thu_ms = y_start + 12 * 3600 * 1000;
        let fri_ms = y_start + 36 * 3600 * 1000;

        let mk_p = |puuid: &str, team: u32, win: bool| NormalizedParticipant {
            puuid: puuid.into(),
            game_name: puuid.into(),
            tag_line: "001".into(),
            champion_id: 81,
            team_id: team,
            win,
            kills: 8,
            deaths: 4,
            assists: 12,
            champ_level: 16,
            damage_to_champions: 25_000.0,
            damage_taken: 15_000.0,
            damage_self_mitigated: 5_000.0,
            damage_to_turrets: 1_000.0,
            time_ccing_others: 10.0,
            enemy_champion_immobilizations: Some(2.0),
            heals_on_teammates: Some(0.0),
            shielded_on_teammates: Some(0.0),
            gold_earned: 14_000.0,
            gold_spent: 13_000.0,
            total_time_spent_dead_sec: 60.0,
            spell1_id: 32,
            spell2_id: 4,
            items: [0; 7],
            augments: vec![],
            cs: 30,
            vision_score: 0.0,
            damage_to_objectives: 0.0,
            team_position: String::new(),
            penta_kills: 0,
            quadra_kills: 0,
            first_blood_kill: false,
            double_kills: 0,
            triple_kills: 0,
            total_heal: 1_000.0,
            magic_damage_to_champions: 10_000.0,
            physical_damage_to_champions: 15_000.0,
            true_damage_to_champions: 0.0,
            solo_kills: 0,
            knock_enemy_into_team_and_kill: 0,
            kills_near_enemy_turret: 0,
            kills_under_own_turret: 0,
            annual_extras: AnnualParticipantExtras::default(),
        };

        // 3 games on Thursday (2W 1L -> 67%) with duoA (3g) & duoB (2g), plus 1 lucky win on Friday (100% but <3 games)
        let matches = vec![
            NormalizedMatch {
                game_id: 11,
                platform_match_id: "HN1_11".into(),
                queue_id: 2400,
                game_creation_ms: thu_ms,
                game_duration_sec: 900,
                game_mode: "KIWI".into(),
                data_source: DataSourceKind::SgpFull,
                participants: vec![mk_p("me", 100, true), mk_p("duoA", 100, true), mk_p("duoB", 100, true), mk_p("e1", 200, false)],
            },
            NormalizedMatch {
                game_id: 12,
                platform_match_id: "HN1_12".into(),
                queue_id: 2400,
                game_creation_ms: thu_ms + 1_200_000,
                game_duration_sec: 900,
                game_mode: "KIWI".into(),
                data_source: DataSourceKind::SgpFull,
                participants: vec![mk_p("me", 100, true), mk_p("duoA", 100, true), mk_p("duoB", 100, true), mk_p("e1", 200, false)],
            },
            NormalizedMatch {
                game_id: 13,
                platform_match_id: "HN1_13".into(),
                queue_id: 2400,
                game_creation_ms: thu_ms + 2_400_000,
                game_duration_sec: 900,
                game_mode: "KIWI".into(),
                data_source: DataSourceKind::SgpFull,
                participants: vec![mk_p("me", 100, false), mk_p("duoA", 100, false), mk_p("e1", 200, true)],
            },
            NormalizedMatch {
                game_id: 14,
                platform_match_id: "HN1_14".into(),
                queue_id: 2400,
                game_creation_ms: fri_ms,
                game_duration_sec: 900,
                game_mode: "KIWI".into(),
                data_source: DataSourceKind::SgpFull,
                participants: vec![mk_p("me", 100, true), mk_p("e1", 200, false)],
            },
        ];

        let report = aggregate_annual_report_from_matches(
            &matches,
            &HashMap::new(),
            &cat,
            &HexDataSnapshot::default(),
            "me",
            2026,
            "Faker",
            "86543",
            AnnualSyncMeta {
                mode: "cache_only".into(),
                synced_count: 0,
                quota_limited: false,
                quota_unlimited: false,
                cancelled: false,
                hit_match_cap: false,
                notice: None,
                today_deep_sync_used: 0,
                daily_deep_sync_limit: 5,
            },
        );

        assert_eq!(report.social.duo1.as_ref().unwrap().name, "duoA");
        assert_eq!(report.social.duo2.as_ref().unwrap().name, "duoB");
        // Neither duoA nor duoB should leak into lucky_stranger
        assert!(report.social.lucky_stranger.is_none());
        // Thursday (3g, 67%) beats Friday (1g, 100%) due to >=3 game weekday sample floor
        assert_eq!(report.schedule.best_weekday, "周四");
    }

    #[test]
    fn sgp_parser_extracts_float_encoded_challenges_for_annual_report() {
        let raw = serde_json::json!({
            "games": [{
                "metadata": { "match_id": "HN1_999" },
                "json": {
                    "gameId": 999,
                    "queueId": 2400,
                    "gameCreation": 1770000000000i64,
                    "gameDuration": 900,
                    "gameMode": "KIWI",
                    "participants": [{
                        "puuid": "p-1",
                        "riotIdGameName": "Faker",
                        "riotIdTagline": "86543",
                        "championId": 81,
                        "teamId": 100,
                        "win": true,
                        "kills": 10,
                        "deaths": 3,
                        "assists": 15,
                        "champLevel": 18,
                        "spell1Id": 32,
                        "spell2Id": 4,
                        "largestCriticalStrike": 1850,
                        "longestTimeSpentLiving": 305,
                        "spell1Casts": 92,
                        "challenges": {
                            "snowballsHit": 11.0,
                            "skillshotsDodged": 97.0,
                            "survivedSingleDigitHpCount": 1.0,
                            "survivedThreeImmobilizesInFight": 9.0,
                            "outnumberedKills": 7.0,
                            "multikillsAfterAggressiveFlash": 2.0,
                            "flawlessAces": 3.0,
                            "soloKills": 4.0
                        }
                    }]
                }
            }]
        });
        let parsed = parse_sgp_match_history(&raw);
        assert_eq!(parsed.len(), 1);
        let p = &parsed[0].participants[0];
        assert_eq!(p.solo_kills, 4);
        assert_eq!(p.annual_extras.schema_ver, ANNUAL_EXTRAS_SCHEMA_VER);
        assert_eq!(p.annual_extras.snowballs_hit, 11);
        assert_eq!(p.annual_extras.skillshots_dodged, 97);
        assert_eq!(p.annual_extras.survived_single_digit_hp, 1);
        assert_eq!(p.annual_extras.survived_three_immobilizes, 9);
        assert_eq!(p.annual_extras.outnumbered_kills, 7);
        assert_eq!(p.annual_extras.multikills_after_aggressive_flash, 2);
        assert_eq!(p.annual_extras.flawless_aces, 3);
        assert_eq!(p.annual_extras.largest_critical_strike, 1850);
        assert_eq!(p.annual_extras.longest_time_spent_living, 305);
        assert_eq!(p.annual_extras.spell1_casts, 92);
    }

    #[test]
    fn persona_engine_differentiates_archetypes_instead_of_collapsing_to_fallback() {
        let base = PersonaInput {
            total_games: 120,
            overall_wr: 51.0,
            kda: 3.1,
            rel_dmg: 0,
            rel_tank: 0,
            rel_death: 0,
            rel_mitigated: 0,
            rel_cc: 0,
            dmg_top_rate: 0.20,
            kill_share: 0.20,
            penta: 0,
            quadra: 1,
            ally_hs_present_games: 120,
            avg_ally_heal_shield: 600.0,
            ally_hs_rate: 0.05,
            enchanter_ratio: 0.05,
            turret_share_avg: 0.20,
            snowball_games: 40,
            avg_snowballs: 4.0,
            snowball_rate: 0.45,
        };

        let (t_carry, sub_carry) = derive_persona(&PersonaInput {
            rel_dmg: 10,
            rel_death: -3,
            dmg_top_rate: 0.32,
            ..base
        });
        assert!(
            t_carry == "绝对火力核心" || t_carry == "精准炮台主宰",
            "expected carry archetype, got {t_carry}"
        );
        assert!(sub_carry.contains("输出"));

        let (t_tank, _) = derive_persona(&PersonaInput {
            rel_tank: 9,
            rel_mitigated: 14,
            rel_death: 1,
            ..base
        });
        assert_eq!(t_tank, "不死钢铁城墙");

        // True enchanter: high avg AND high frequency (>=22%) wins 团队奶盾后勤官
        let (t_sup, sub_sup) = derive_persona(&PersonaInput {
            avg_ally_heal_shield: 3_600.0,
            ally_hs_rate: 0.30,
            enchanter_ratio: 0.35,
            rel_dmg: -12,
            ..base
        });
        assert_eq!(t_sup, "团队奶盾后勤官");
        assert!(sub_sup.contains("全对局场均"));
        assert!(sub_sup.contains("治疗与护盾"));

        // Enchanter with naturally low deaths & high KDA still wins 团队奶盾后勤官 over 精致保命艺术家
        let (t_sup_kda, _) = derive_persona(&PersonaInput {
            avg_ally_heal_shield: 4_500.0,
            ally_hs_rate: 0.35,
            enchanter_ratio: 0.42,
            rel_death: -18,
            kda: 5.0,
            ..base
        });
        assert_eq!(t_sup_kda, "团队奶盾后勤官");

        // Pure enchanter with >= 10k overall avg HS formats cleanly in 万 units
        let (t_sup_wan, sub_sup_wan) = derive_persona(&PersonaInput {
            avg_ally_heal_shield: 14_250.0,
            ally_hs_rate: 0.65,
            enchanter_ratio: 0.70,
            ..base
        });
        assert_eq!(t_sup_wan, "团队奶盾后勤官");
        assert!(sub_sup_wan.contains("1.43 万治疗与护盾"));

        // Insufficient SGP HS sample (<10 present games) must not trigger 团队奶盾后勤官
        let (t_low_sgp, _) = derive_persona(&PersonaInput {
            ally_hs_present_games: 4,
            avg_ally_heal_shield: 5_000.0,
            ally_hs_rate: 0.50,
            ..base
        });
        assert_ne!(t_low_sgp, "团队奶盾后勤官");

        // Outlier-skewed ranged player (avg 2501 from rare Soraka games, only 18.8% freq)
        // must NOT be misclassified as 团队奶盾后勤官; low deaths + high KDA wins 精致保命艺术家
        let (t_kiter, sub_kiter) = derive_persona(&PersonaInput {
            avg_ally_heal_shield: 2_501.0,
            ally_hs_rate: 0.188,
            rel_death: -4,
            kda: 3.57,
            ..base
        });
        assert_eq!(t_kiter, "精致保命艺术家");
        assert!(sub_kiter.contains("阵亡比同场少 4%"));

        let (t_steady, _) = derive_persona(&PersonaInput {
            overall_wr: 54.0,
            ..base
        });
        assert_eq!(t_steady, "六边形稳健战神");

        let (t_fun, _) = derive_persona(&PersonaInput {
            total_games: 15,
            ..base
        });
        assert_eq!(t_fun, "海斗乐子发明家");

        // Median snowball player (8.4 hits / 64% pick) must NOT win 雪球先手疯子
        let (t_mid_sb, _) = derive_persona(&PersonaInput {
            snowball_games: 40,
            avg_snowballs: 8.4,
            snowball_rate: 0.64,
            dmg_top_rate: 0.31,
            rel_dmg: 4,
            ..base
        });
        assert_eq!(t_mid_sb, "绝对火力核心");

        // True snowball maniac (10.5 hits / 82% pick) wins 雪球先手疯子
        let (t_hi_sb, sub_sb) = derive_persona(&PersonaInput {
            snowball_games: 40,
            avg_snowballs: 10.5,
            snowball_rate: 0.82,
            ..base
        });
        assert_eq!(t_hi_sb, "雪球先手疯子");
        assert!(sub_sb.contains("雪球"));
    }

    #[test]
    fn quirks_dossier_ranks_distinct_habits_and_links_top_stamp() {
        let base = QuirksInput {
            total_games: 100,
            overall_wr: 51.0,
            gw_needed: 15,
            gw_zero_team: 4,
            gw_zero_team_wins: 2,
            gw_me_bought: 2,
            gw_me_bought_wins: 1,
            shield_needed: 4,
            shield_zero_team: 2,
            shield_me_bought: 0,
            jg_no_crit: 0,
            syh_no_hs: 0,
            turret_carry_games: 3,
            session_count: 25,
            end_on_win_pct: 52,
            stubborn_win_sessions: 1,
            snowball_games: 40,
            avg_snowballs: 8.2,
            late_night_games: 8,
            late_night_wins: 4,
            ally_hs_present_games: 100,
            hs_ge10k_games: 1,
            hs_ge15k_games: 0,
            enchanter_games: 2,
            enchanter_wins: 1,
            enchanter_hs_sum: 20_000.0,
            enchanter_hs_present_games: 2,
            enchanter_kp_sum: 1.6,
        };

        // Median player with no extreme quirks falls back cleanly with 0 false positives
        let q_mid = build_quirks_dossier(&base);
        assert_eq!(q_mid.stamp, "海斗随缘派");
        assert!(q_mid.entries.is_empty());

        // True snowball maniac (>=9.2 avg hits) wins top stamp
        let q_sb = build_quirks_dossier(&QuirksInput {
            avg_snowballs: 10.4,
            turret_carry_games: 12,
            ..base
        });
        assert_eq!(q_sb.stamp, "雪球二段狂魔");
        assert_eq!(q_sb.entries.len(), 2);
        assert_eq!(q_sb.entries[0].badge, "雪球二段强迫症");

        // Stubborn end-on-win player wins 不赢不睡战士
        let q_stub = build_quirks_dossier(&QuirksInput {
            session_count: 20,
            end_on_win_pct: 80,
            stubborn_win_sessions: 5,
            ..base
        });
        assert_eq!(q_stub.stamp, "不赢不睡战士");
        assert_eq!(q_stub.entries[0].badge, "不赢不睡强迫症");

        // Zero personal GW purchases with high zero-GW win rate must not emit "0 场多在逆风救火（0%）"
        let q_zero_gw = build_quirks_dossier(&QuirksInput {
            gw_needed: 10,
            gw_zero_team: 8,
            gw_zero_team_wins: 6,
            gw_me_bought: 0,
            gw_me_bought_wins: 0,
            ..base
        });
        assert_eq!(q_zero_gw.entries[0].badge, "高额伤害信仰者");
        assert!(!q_zero_gw.entries[0].copy.contains("逆风救火"));
        assert!(q_zero_gw.entries[0].copy.contains("1 件未出"));

        // Enchanter walking fountain quirk triggers cleanly for high-HS support players
        let q_ench = build_quirks_dossier(&QuirksInput {
            total_games: 54,
            hs_ge10k_games: 18,
            hs_ge15k_games: 12,
            enchanter_games: 24,
            enchanter_wins: 14,
            enchanter_hs_sum: 420_000.0,
            enchanter_hs_present_games: 20,
            enchanter_kp_sum: 19.8,
            ..base
        });
        assert_eq!(q_ench.stamp, "团战移动泉水");
        assert_eq!(q_ench.entries[0].badge, "移动泉水");
        assert!(q_ench.entries[0].copy.contains("24 场软辅局"));
        // Average HS uses hs_present_games (420_000 / 20 = 2.10 万), matching P07 role breakdown
        assert!(q_ench.entries[0].copy.contains("2.10 万"));

        // High-HS non-enchanter edge case (enchanter_games == 0) must not divide by zero
        let q_hs_no_ench = build_quirks_dossier(&QuirksInput {
            total_games: 100,
            hs_ge10k_games: 12,
            hs_ge15k_games: 9,
            enchanter_games: 0,
            enchanter_wins: 0,
            enchanter_hs_sum: 0.0,
            enchanter_hs_present_games: 0,
            enchanter_kp_sum: 0.0,
            ..base
        });
        assert!(q_hs_no_ench.entries.iter().any(|e| e.badge == "移动泉水"));
        assert!(!q_hs_no_ench.entries[0].copy.contains("NaN"));

        // Pure LCU enchanter rows (enchanter_hs_present_games == 0) must not emit fake "场均奶盾 0"
        let q_lcu_ench = build_quirks_dossier(&QuirksInput {
            total_games: 100,
            hs_ge10k_games: 12,
            hs_ge15k_games: 9,
            enchanter_games: 5,
            enchanter_wins: 3,
            enchanter_hs_sum: 0.0,
            enchanter_hs_present_games: 0,
            enchanter_kp_sum: 4.1,
            ..base
        });
        let fountain = q_lcu_ench
            .entries
            .iter()
            .find(|e| e.badge == "移动泉水")
            .expect("expected 移动泉水 quirk");
        assert!(!fountain.copy.contains("场均奶盾 0"));
        assert!(fountain.copy.contains("5 场软辅局参团率"));

        // Heavy enchanter (>=35% enchanter games) with 0 team GW must not be labeled 纯输出原教旨
        let q_ench_no_gw = build_quirks_dossier(&QuirksInput {
            total_games: 60,
            gw_needed: 10,
            gw_zero_team: 8,
            gw_zero_team_wins: 6,
            gw_me_bought: 0,
            gw_me_bought_wins: 0,
            enchanter_games: 25,
            enchanter_wins: 14,
            hs_ge10k_games: 14,
            hs_ge15k_games: 10,
            ..base
        });
        assert!(!q_ench_no_gw.entries.iter().any(|e| e.badge == "高额伤害信仰者"));

        // Serpent's Fang quirk reports team-level 0-shield-break count instead of blaming personal purchases
        let q_shield = build_quirks_dossier(&QuirksInput {
            shield_needed: 8,
            shield_zero_team: 7,
            shield_me_bought: 0,
            ..base
        });
        let sf = q_shield
            .entries
            .iter()
            .find(|e| e.badge == "直面厚盾的勇者")
            .expect("expected 直面厚盾的勇者 quirk");
        assert_eq!(sf.stat_text, "7 / 8 场全队 0 破盾");

        // Mixed SGP/LCU (200 total, 50 SGP, 9 games >=15k HS -> 18% of SGP) still triggers 移动泉水
        let q_mixed_sgp = build_quirks_dossier(&QuirksInput {
            total_games: 200,
            ally_hs_present_games: 50,
            hs_ge10k_games: 12,
            hs_ge15k_games: 9,
            enchanter_games: 6,
            enchanter_wins: 4,
            enchanter_hs_sum: 96_000.0,
            enchanter_hs_present_games: 6,
            enchanter_kp_sum: 4.8,
            ..base
        });
        assert!(q_mixed_sgp.entries.iter().any(|e| e.badge == "移动泉水"));
    }

    #[test]
    fn playstyle_spotlight_adapts_by_role_and_handles_zero_games() {
        // Pure enchanter with 0 top-damage games -> switches to HS spotlight with non-awkward badge
        let sp_ench = select_playstyle_spotlight(&SpotlightInput {
            total_games: 54,
            hs_sample_games: 54,
            dmg_top_games: 0,
            dmg_top_wins: 0,
            tank_top_games: 2,
            tank_top_wins: 1,
            hs_top_games: 26,
            hs_top_wins: 15,
            top_role: Some("软辅功能"),
            persona_title: "团队奶盾后勤官",
        });
        assert_eq!(sp_ench.mode, "hs");
        assert_eq!(sp_ench.games, 26);
        assert_eq!(sp_ench.sample_games, 54);
        assert_eq!(sp_ench.compare_badge.as_deref(), Some("团队核心奶盾"));

        // Hybrid player whose HS-top exceeds DMG-top -> highlights HS and compares against DMG-top
        let sp_hyb = select_playstyle_spotlight(&SpotlightInput {
            total_games: 607,
            hs_sample_games: 607,
            dmg_top_games: 85,
            dmg_top_wins: 41,
            tank_top_games: 63,
            tank_top_wins: 27,
            hs_top_games: 103,
            hs_top_wins: 57,
            top_role: Some("输出位"),
            persona_title: "精致保命艺术家",
        });
        assert_eq!(sp_hyb.mode, "hs");
        assert_eq!(sp_hyb.compare_badge.as_deref(), Some("多于伤害第一 85 场"));
        assert_eq!(sp_hyb.win_rate, 55.3);

        // Frontline main -> switches to tank spotlight
        let sp_tank = select_playstyle_spotlight(&SpotlightInput {
            total_games: 80,
            hs_sample_games: 80,
            dmg_top_games: 8,
            dmg_top_wins: 4,
            tank_top_games: 30,
            tank_top_wins: 17,
            hs_top_games: 1,
            hs_top_wins: 1,
            top_role: Some("前排开团"),
            persona_title: "不死钢铁城墙",
        });
        assert_eq!(sp_tank.mode, "tank");
        assert_eq!(sp_tank.games, 30);

        // Heavy frontline tank with incidental HS-top games (35 tank vs 6 HS vs 4 DMG) must NOT be hijacked by HS mode
        let sp_tank_vs_hs = select_playstyle_spotlight(&SpotlightInput {
            total_games: 80,
            hs_sample_games: 80,
            dmg_top_games: 4,
            dmg_top_wins: 2,
            tank_top_games: 35,
            tank_top_wins: 19,
            hs_top_games: 6,
            hs_top_wins: 4,
            top_role: Some("前排开团"),
            persona_title: "不死钢铁城墙",
        });
        assert_eq!(sp_tank_vs_hs.mode, "tank");
        assert_eq!(sp_tank_vs_hs.games, 35);

        // Mixed LCU/SGP enchanter whose DMG-top far outweighs SGP-only HS-top (18 vs 6) stays dmg
        let sp_ench_vs_dmg = select_playstyle_spotlight(&SpotlightInput {
            total_games: 60,
            hs_sample_games: 20,
            dmg_top_games: 18,
            dmg_top_wins: 10,
            tank_top_games: 3,
            tank_top_wins: 1,
            hs_top_games: 6,
            hs_top_wins: 4,
            top_role: Some("软辅功能"),
            persona_title: "团队奶盾后勤官",
        });
        assert_eq!(sp_ench_vs_dmg.mode, "dmg");
        assert_eq!(sp_ench_vs_dmg.games, 18);

        // Low-sample pure enchanter (8 games, 3 HS-top, 0 DMG-top) must still get HS spotlight
        let sp_low_ench = select_playstyle_spotlight(&SpotlightInput {
            total_games: 8,
            hs_sample_games: 8,
            dmg_top_games: 0,
            dmg_top_wins: 0,
            tank_top_games: 0,
            tank_top_wins: 0,
            hs_top_games: 3,
            hs_top_wins: 2,
            top_role: Some("软辅功能"),
            persona_title: "海斗乐子发明家",
        });
        assert_eq!(sp_low_ench.mode, "hs");
        assert_eq!(sp_low_ench.games, 3);

        // Low-sample 0-top edge case -> stays dmg with 0.0 win_rate, no NaN
        let sp_zero = select_playstyle_spotlight(&SpotlightInput {
            total_games: 5,
            hs_sample_games: 5,
            dmg_top_games: 0,
            dmg_top_wins: 0,
            tank_top_games: 0,
            tank_top_wins: 0,
            hs_top_games: 0,
            hs_top_wins: 0,
            top_role: Some("输出位"),
            persona_title: "海斗乐子发明家",
        });
        assert_eq!(sp_zero.mode, "dmg");
        assert_eq!(sp_zero.games, 0);
        assert_eq!(sp_zero.win_rate, 0.0);
    }

    #[test]
    fn owner_unlock_key_verification_uses_salted_sha256() {
        let mut hasher = Sha256::new();
        hasher.update(ANNUAL_OWNER_KEY_SALT.as_bytes());
        hasher.update(b"synthetic-test-secret-key");
        let expected: [u8; 32] = hasher.finalize().into();

        assert!(verify_key_against_digest("synthetic-test-secret-key", &expected));
        assert!(verify_key_against_digest("  synthetic-test-secret-key\r\n", &expected));
        assert!(!verify_key_against_digest("wrong-key", &expected));
        assert!(!verify_key_against_digest("", &expected));
        assert!(!verify_key_against_digest("   \n", &expected));
        assert!(!verify_key_against_digest(&"a".repeat(257), &expected));
        assert!(!verify_key_against_digest(
            "synthetic-test-secret-key",
            &ANNUAL_OWNER_UNLOCK_SHA256
        ));
    }
}
