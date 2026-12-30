//! Live game roster (ChampSelect & InProgress LCU session) + Live Client Data API (127.0.0.1:2999).
//!
//! Strictly read-only, zero memory reading, zero process injection.
//! - ChampSelect: GET /lol-champ-select/v1/session (+ /lol-summoner/v2/summoners/puuid/{puuid})
//! - InProgress:  GET /lol-gameflow/v1/session
//! - Live Client: GET https://127.0.0.1:2999/liveclientdata/allgamedata

use crate::lcu::analytics::{
    compute_familiar_encounters, compute_personal_champion_stats, FamiliarEncounter,
    PersonalChampionMemory,
};
use crate::lcu::matches::{
    evaluate_live_player_from_storage, queue_filter_for_queue_id, queue_ids_for_filter,
    sync_and_score_live_player, LivePlayerScoredBundle, LiveRecentMatch, SgpTagCursor,
};
use crate::lcu::{auth_header, now_ms, GameflowPhase, LcuCredentials};
use crate::tactics::{BuildAdvisory, LiveTeamTactics};
use crate::scoring::tags::PlayerFunTag;
use crate::scoring::AggregatedPlayerEval;
use crate::sources::ddragon::DDragonCatalog;
use crate::sources::hex101::{HexDataSnapshot, HexHeroBuildDetail};
use crate::storage::MatchStorage;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use tokio::sync::RwLock;

const LIVE_CLIENT_URL: &str = "https://127.0.0.1:2999/liveclientdata/allgamedata";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LivePlayerCard {
    pub team_id: i32, // 100 = blue, 200 = red
    pub cell_id: i64,
    pub puuid: String,
    pub game_name: String,
    pub tag_line: String,
    pub champion_id: i64,
    pub assigned_position: String,
    pub is_self: bool,
    pub is_loading: bool,
    pub premade_group: Option<u32>,
    pub cached_ranked_tier: Option<String>,
    pub player_note: Option<String>,
    pub recent_wins: usize,
    pub recent_losses: usize,
    pub total_stored: usize,
    pub evaluation: Option<AggregatedPlayerEval>,
    pub fun_tags: Vec<PlayerFunTag>,
    pub recent_matches: Vec<LiveRecentMatch>,
    #[serde(default)]
    pub familiar: Option<FamiliarEncounter>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveGameSnapshot {
    pub phase: GameflowPhase,
    pub queue_id: Option<i64>,
    pub queue_filter: String,
    pub mode_label: String,
    pub my_team_id: i32, // 100 or 200 (0 when unknown)
    pub local_puuid: Option<String>,
    pub local_champion_id: i64,
    /// Offered ARAM/KIWI Champion Cards (2-3 initial choices shown BEFORE picking the first champion)
    #[serde(default)]
    pub offered_champion_ids: Vec<i64>,
    pub bench_champion_ids: Vec<i64>,
    pub blue_team: Vec<LivePlayerCard>,
    pub red_team: Vec<LivePlayerCard>,
    #[serde(default)]
    pub personal_champion_stats: HashMap<i64, PersonalChampionMemory>,
    pub loading_players: bool,
    pub updated_at_ms: u64,
}

impl Default for LiveGameSnapshot {
    fn default() -> Self {
        Self {
            phase: GameflowPhase::None,
            queue_id: None,
            queue_filter: "kiwi".to_string(),
            mode_label: "等待对局".to_string(),
            my_team_id: 0,
            local_puuid: None,
            local_champion_id: 0,
            offered_champion_ids: Vec::new(),
            bench_champion_ids: Vec::new(),
            blue_team: Vec::new(),
            red_team: Vec::new(),
            personal_champion_stats: HashMap::new(),
            loading_players: false,
            updated_at_ms: now_ms(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LiveClientPlayerState {
    pub riot_id: String,
    pub champion_name: String,
    pub team: String, // "ORDER" | "CHAOS"
    pub is_dead: bool,
    pub respawn_timer: f64,
    pub item_ids: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NextItemGoal {
    pub item_id: u32,
    pub item_name: String,
    pub icon_url: String,
    pub total_cost: u32,
    pub gold_deficit: u32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct LiveChampionStats {
    pub current_health: f64,
    pub max_health: f64,
    pub crit_chance: f64,
    pub ability_haste: f64,
    pub armor_pen_percent: f64,
    pub bonus_armor_pen_percent: f64,
    pub physical_lethality: f64,
    pub magic_pen_flat: f64,
    pub magic_pen_percent: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveEconomyHint {
    /// "reset_buy" | "bounty_hold"
    pub kind: String,
    pub hp_pct: u8,
    pub kill_streak: u32,
    pub headline: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveStatWarning {
    /// "danger" | "warn" | "info"
    pub severity: String,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingGrant {
    pub source_id: u32,
    /// Unrecognized future transmute variants require explicit confirmation.
    pub remaining: Option<u8>,
}

/// Main only needs an entry point and a reminder, not the HUD's regular telemetry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveAugmentStatus {
    live_sequence: u64,
    can_correct_augments: bool,
    has_pending: bool,
    pending_augment_count: Option<u8>,
}

impl LiveClientSnapshot {
    pub fn augment_status(&self) -> LiveAugmentStatus {
        LiveAugmentStatus {
            live_sequence: self.live_sequence,
            can_correct_augments: self.can_correct_augments,
            has_pending: !self.pending_grants.is_empty(),
            pending_augment_count: self.pending_augment_count,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveClientSnapshot {
    pub live_sequence: u64,
    pub can_correct_augments: bool,
    pub pending_grants: Vec<PendingGrant>,
    pub pending_augment_count: Option<u8>,
    pub connected: bool,
    pub game_time: f64,
    #[serde(skip_serializing)]
    pub game_mode: String,
    #[serde(skip_serializing)]
    pub active_riot_id: String,
    #[serde(skip_serializing)]
    pub active_champion_name: String,
    pub active_champion_id: i64,
    #[serde(skip_serializing)]
    pub active_level: i32,
    pub current_gold: f64,
    pub is_dead: bool,
    pub respawn_timer: f64,
    pub owned_item_ids: Vec<u32>,
    pub next_item_goal: Option<NextItemGoal>,
    #[serde(default)]
    pub active_archetype_key: Option<String>,
    #[serde(default)]
    pub archetype_switch_notice: Option<String>,
    pub tactics: Option<LiveTeamTactics>,
    pub build_advisories: Vec<BuildAdvisory>,
    pub picked_augments: Vec<u32>,
    pub pending_transmutes: Vec<u32>,
    pub augment_revision: u64,
    pub current_round: u8,
    #[serde(default)]
    pub death_audit_count: u32,
    #[serde(skip_serializing)]
    pub live_stats: LiveChampionStats,
    #[serde(skip_serializing)]
    pub kill_streak: u32,
    #[serde(default)]
    pub economy_hint: Option<LiveEconomyHint>,
    #[serde(default)]
    pub stat_warnings: Vec<LiveStatWarning>,
    #[serde(skip_serializing)]
    pub players: Vec<LiveClientPlayerState>,
    pub updated_at_ms: u64,
}

pub fn build_live_client_http() -> Result<Client, reqwest::Error> {
    Client::builder()
        .danger_accept_invalid_certs(true)
        .timeout(Duration::from_millis(850))
        .no_proxy()
        .build()
}

pub fn queue_mode_label(queue_id: Option<i64>) -> String {
    match queue_id {
        Some(2400) => "海克斯大乱斗 (KIWI)".to_string(),
        Some(3270) => "海克斯大乱斗 · 限时 (KIWI)".to_string(),
        Some(450) => "极地大乱斗 (ARAM)".to_string(),
        Some(420) => "单双排位 (Solo/Duo)".to_string(),
        Some(440) => "灵活组排 (Flex)".to_string(),
        Some(400) | Some(430) | Some(490) => "召唤师峡谷匹配".to_string(),
        Some(1700) | Some(1710) => "斗魂竞技场".to_string(),
        Some(id) => format!("队列 #{id}"),
        None => "当前对局".to_string(),
    }
}

fn empty_player_card(team_id: i32) -> LivePlayerCard {
    LivePlayerCard {
        team_id,
        cell_id: 0,
        puuid: String::new(),
        game_name: String::new(),
        tag_line: String::new(),
        champion_id: 0,
        assigned_position: String::new(),
        is_self: false,
        is_loading: false,
        premade_group: None,
        cached_ranked_tier: None,
        player_note: None,
        recent_wins: 0,
        recent_losses: 0,
        total_stored: 0,
        evaluation: None,
        fun_tags: Vec::new(),
        recent_matches: Vec::new(),
        familiar: None,
    }
}

fn parse_champ_select_member(
    v: &Value,
    default_team_id: i32,
    local_cell_id: i64,
    local_puuid: Option<&str>,
) -> LivePlayerCard {
    let team_raw = v.get("team").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
    let team_id = match team_raw {
        1 | 100 => 100,
        2 | 200 => 200,
        _ => default_team_id,
    };
    let cell_id = v.get("cellId").and_then(|x| x.as_i64()).unwrap_or(-1);
    let puuid = v
        .get("puuid")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let champion_id = v
        .get("championId")
        .and_then(|x| x.as_i64())
        .filter(|&id| id > 0)
        .or_else(|| {
            v.get("championPickIntent")
                .and_then(|x| x.as_i64())
                .filter(|&id| id > 0)
        })
        .unwrap_or(0);
    let assigned_position = v
        .get("assignedPosition")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let game_name = v
        .get("gameName")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let tag_line = v
        .get("tagLine")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let is_self = (local_cell_id >= 0 && cell_id == local_cell_id)
        || (local_puuid.is_some() && !puuid.is_empty() && Some(puuid.as_str()) == local_puuid);

    let mut card = empty_player_card(team_id);
    card.cell_id = cell_id;
    card.puuid = puuid;
    card.game_name = game_name;
    card.tag_line = tag_line;
    card.champion_id = champion_id;
    card.assigned_position = assigned_position;
    card.is_self = is_self;
    card
}

/// Pure parser for `/lol-champ-select/v1/session` JSON.
pub fn parse_champ_select_session(
    root: &Value,
    queue_id: Option<i64>,
    local_puuid: Option<&str>,
) -> LiveGameSnapshot {
    let local_cell_id = root
        .get("localPlayerCellId")
        .and_then(|v| v.as_i64())
        .unwrap_or(-1);

    let mut my_cards: Vec<LivePlayerCard> = root
        .get("myTeam")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .map(|m| parse_champ_select_member(m, 100, local_cell_id, local_puuid))
                .collect()
        })
        .unwrap_or_default();

    let my_team_id = root
        .get("myTeam")
        .and_then(|v| v.as_array())
        .and_then(|arr| {
            arr.iter().find_map(|m| match m.get("team").and_then(|x| x.as_i64()) {
                Some(1 | 100) => Some(100),
                Some(2 | 200) => Some(200),
                _ => None,
            })
        })
        .unwrap_or(100);
    let enemy_team_id = if my_team_id == 100 { 200 } else { 100 };

    let mut their_cards: Vec<LivePlayerCard> = root
        .get("theirTeam")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .map(|m| parse_champ_select_member(m, enemy_team_id, -1, None))
                .collect()
        })
        .unwrap_or_default();

    // Ensure consistent team_id on each side
    for c in &mut my_cards {
        c.team_id = my_team_id;
    }
    for c in &mut their_cards {
        c.team_id = enemy_team_id;
    }

    let local_champion_id = my_cards
        .iter()
        .find(|c| c.is_self)
        .map(|c| c.champion_id)
        .unwrap_or(0);

    let mut offered_champion_ids: Vec<i64> = Vec::new();
    let mut push_offered = |cid: i64| {
        if cid > 0 && !offered_champion_ids.contains(&cid) {
            offered_champion_ids.push(cid);
        }
    };

    // Extract any pre-pick offered ARAM/KIWI champion cards exposed inside session JSON
    if let Some(arr) = root.get("subsetChampionList").and_then(|v| v.as_array()) {
        for v in arr {
            if let Some(cid) = v.as_i64().or_else(|| v.get("championId").and_then(|x| x.as_i64())) {
                push_offered(cid);
            }
        }
    }
    if let Some(arr) = root.get("championCards").and_then(|v| v.as_array()) {
        for v in arr {
            if let Some(cid) = v.as_i64().or_else(|| v.get("championId").and_then(|x| x.as_i64())) {
                push_offered(cid);
            }
        }
    }
    if let Some(arr) = root.get("benchChampions").and_then(|v| v.as_array()) {
        for item in arr {
            let is_prio = item
                .get("isPriority")
                .and_then(|b| b.as_bool())
                .unwrap_or(false);
            if is_prio {
                if let Some(cid) = item.get("championId").and_then(|id| id.as_i64()) {
                    push_offered(cid);
                }
            }
        }
    }

    let bench_champion_ids: Vec<i64> = root
        .get("benchChampions")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.get("championId").and_then(|id| id.as_i64()))
                .filter(|&id| id > 0)
                .collect()
        })
        .unwrap_or_default();

    let (blue_team, red_team) = if my_team_id == 200 {
        (their_cards, my_cards)
    } else {
        (my_cards, their_cards)
    };

    LiveGameSnapshot {
        phase: GameflowPhase::ChampSelect,
        queue_id,
        queue_filter: queue_filter_for_queue_id(queue_id).to_string(),
        mode_label: queue_mode_label(queue_id),
        my_team_id,
        local_puuid: local_puuid.map(|s| s.to_string()),
        local_champion_id,
        offered_champion_ids,
        bench_champion_ids,
        blue_team,
        red_team,
        personal_champion_stats: HashMap::new(),
        loading_players: false,
        updated_at_ms: now_ms(),
    }
}

fn parse_gameflow_team_member(
    v: &Value,
    team_id: i32,
    idx: usize,
    local_puuid: Option<&str>,
) -> LivePlayerCard {
    let puuid = v
        .get("puuid")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let raw_name = v
        .get("riotIdGameName")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| v.get("gameName").and_then(|x| x.as_str()).filter(|s| !s.is_empty()))
        .or_else(|| v.get("summonerName").and_then(|x| x.as_str()).filter(|s| !s.is_empty()))
        .unwrap_or("");
    let raw_tag = v
        .get("riotIdTagLine")
        .and_then(|x| x.as_str())
        .or_else(|| v.get("tagLine").and_then(|x| x.as_str()))
        .unwrap_or("");

    let (game_name, tag_line) = if raw_tag.is_empty() && raw_name.contains('#') {
        let mut parts = raw_name.splitn(2, '#');
        (
            parts.next().unwrap_or("").to_string(),
            parts.next().unwrap_or("").to_string(),
        )
    } else {
        (raw_name.to_string(), raw_tag.to_string())
    };

    let champion_id = v.get("championId").and_then(|x| x.as_i64()).unwrap_or(0);
    let assigned_position = v
        .get("selectedPosition")
        .and_then(|x| x.as_str())
        .filter(|s| !s.eq_ignore_ascii_case("NONE"))
        .unwrap_or("")
        .to_string();
    let is_self =
        local_puuid.is_some() && !puuid.is_empty() && Some(puuid.as_str()) == local_puuid;

    let mut card = empty_player_card(team_id);
    card.cell_id = idx as i64;
    card.puuid = puuid;
    card.game_name = game_name;
    card.tag_line = tag_line;
    card.champion_id = champion_id;
    card.assigned_position = assigned_position;
    card.is_self = is_self;
    card
}

/// Pure parser for `/lol-gameflow/v1/session` JSON during InProgress.
pub fn parse_gameflow_session(root: &Value, local_puuid: Option<&str>) -> LiveGameSnapshot {
    let game_data = root.get("gameData").unwrap_or(root);
    let queue_id = game_data
        .get("queue")
        .and_then(|q| q.get("id"))
        .and_then(|id| id.as_i64());

    let blue_team: Vec<LivePlayerCard> = game_data
        .get("teamOne")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .enumerate()
                .map(|(i, m)| parse_gameflow_team_member(m, 100, i, local_puuid))
                .collect()
        })
        .unwrap_or_default();

    let red_team: Vec<LivePlayerCard> = game_data
        .get("teamTwo")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .enumerate()
                .map(|(i, m)| parse_gameflow_team_member(m, 200, i + 5, local_puuid))
                .collect()
        })
        .unwrap_or_default();

    let my_team_id = if blue_team.iter().any(|c| c.is_self) {
        100
    } else if red_team.iter().any(|c| c.is_self) {
        200
    } else {
        100
    };

    let local_champion_id = blue_team
        .iter()
        .chain(red_team.iter())
        .find(|c| c.is_self)
        .map(|c| c.champion_id)
        .unwrap_or(0);

    LiveGameSnapshot {
        phase: GameflowPhase::InProgress,
        queue_id,
        queue_filter: queue_filter_for_queue_id(queue_id).to_string(),
        mode_label: queue_mode_label(queue_id),
        my_team_id,
        local_puuid: local_puuid.map(|s| s.to_string()),
        local_champion_id,
        offered_champion_ids: Vec::new(),
        bench_champion_ids: Vec::new(),
        blue_team,
        red_team,
        personal_champion_stats: HashMap::new(),
        loading_players: false,
        updated_at_ms: now_ms(),
    }
}

fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Default, Deserialize)]
struct RawAllGameData {
    #[serde(rename = "activePlayer", default)]
    active_player: Option<RawActivePlayer>,
    #[serde(rename = "allPlayers", default, deserialize_with = "null_as_default")]
    all_players: Vec<RawAllPlayer>,
    #[serde(rename = "gameData", default)]
    game_data: Option<RawGameData>,
    #[serde(default)]
    events: Option<RawEventsWrap>,
}

#[derive(Debug, Default, Deserialize)]
struct RawActivePlayer {
    #[serde(rename = "riotId", default)]
    riot_id: Option<String>,
    #[serde(rename = "summonerName", default)]
    summoner_name: Option<String>,
    #[serde(rename = "riotIdGameName", default)]
    riot_id_game_name: Option<String>,
    #[serde(rename = "currentGold", default, deserialize_with = "null_as_default")]
    current_gold: f64,
    #[serde(default, deserialize_with = "null_as_default")]
    level: i32,
    #[serde(rename = "championStats", default)]
    champion_stats: Option<RawChampionStats>,
}

#[derive(Debug, Default, Deserialize)]
struct RawChampionStats {
    #[serde(rename = "currentHealth", default, deserialize_with = "null_as_default")]
    current_health: f64,
    #[serde(rename = "maxHealth", default, deserialize_with = "null_as_default")]
    max_health: f64,
    #[serde(rename = "critChance", default, deserialize_with = "null_as_default")]
    crit_chance: f64,
    #[serde(rename = "abilityHaste", default, deserialize_with = "null_as_default")]
    ability_haste: f64,
    #[serde(rename = "armorPenetrationPercent", default, deserialize_with = "null_as_default")]
    armor_penetration_percent: f64,
    #[serde(rename = "bonusArmorPenetrationPercent", default, deserialize_with = "null_as_default")]
    bonus_armor_penetration_percent: f64,
    #[serde(rename = "physicalLethality", default, deserialize_with = "null_as_default")]
    physical_lethality: f64,
    #[serde(rename = "magicPenetrationFlat", default, deserialize_with = "null_as_default")]
    magic_penetration_flat: f64,
    #[serde(rename = "magicPenetrationPercent", default, deserialize_with = "null_as_default")]
    magic_penetration_percent: f64,
}

#[derive(Debug, Default, Deserialize)]
struct RawAllPlayer {
    #[serde(rename = "riotId", default)]
    riot_id: Option<String>,
    #[serde(rename = "summonerName", default)]
    summoner_name: Option<String>,
    #[serde(rename = "riotIdGameName", default)]
    riot_id_game_name: Option<String>,
    #[serde(rename = "championName", default, deserialize_with = "null_as_default")]
    champion_name: String,
    #[serde(default, deserialize_with = "null_as_default")]
    team: String,
    #[serde(rename = "isDead", default, deserialize_with = "null_as_default")]
    is_dead: bool,
    #[serde(rename = "respawnTimer", default, deserialize_with = "null_as_default")]
    respawn_timer: f64,
    #[serde(default, deserialize_with = "null_as_default")]
    items: Vec<RawLiveItem>,
}

#[derive(Debug, Default, Deserialize)]
struct RawLiveItem {
    #[serde(rename = "itemID", default, deserialize_with = "null_as_default")]
    item_id: u32,
}

#[derive(Debug, Default, Deserialize)]
struct RawGameData {
    #[serde(rename = "gameTime", default, deserialize_with = "null_as_default")]
    game_time: f64,
    #[serde(rename = "gameMode", default, deserialize_with = "null_as_default")]
    game_mode: String,
}

#[derive(Debug, Default, Deserialize)]
struct RawEventsWrap {
    #[serde(rename = "Events", default, deserialize_with = "null_as_default")]
    events: Vec<RawGameEvent>,
}

#[derive(Debug, Default, Deserialize)]
struct RawGameEvent {
    #[serde(rename = "EventName", default, deserialize_with = "null_as_default")]
    event_name: String,
    #[serde(rename = "KillerName", default, deserialize_with = "null_as_default")]
    killer_name: String,
    #[serde(rename = "VictimName", default, deserialize_with = "null_as_default")]
    victim_name: String,
}

#[inline]
fn finite_or_zero(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

/// Zero-DOM typed parser for Riot Live Client Data API (`https://127.0.0.1:2999/liveclientdata/allgamedata`).
fn parse_live_client_raw(
    root: RawAllGameData,
    ddragon: &DDragonCatalog,
    fallback_champ_id: i64,
) -> LiveClientSnapshot {
    let active = root.active_player;
    let game_data = root.game_data;

    let active_summoner_name = active
        .as_ref()
        .and_then(|a| a.summoner_name.as_deref())
        .unwrap_or("")
        .to_string();
    let active_riot_id = active
        .as_ref()
        .and_then(|a| a.riot_id.as_deref())
        .or(if active_summoner_name.is_empty() {
            None
        } else {
            Some(active_summoner_name.as_str())
        })
        .unwrap_or("")
        .to_string();
    let active_game_name = active
        .as_ref()
        .and_then(|a| a.riot_id_game_name.as_deref())
        .unwrap_or("")
        .to_string();
    let current_gold = active
        .as_ref()
        .map(|a| finite_or_zero(a.current_gold))
        .unwrap_or(0.0);
    let active_level = active.as_ref().map(|a| a.level).unwrap_or(0);

    let mut players = Vec::with_capacity(root.all_players.len());
    let mut exact_me_idx: Option<usize> = None;
    let mut fallback_me_idx: Option<usize> = None;

    for p in root.all_players {
        let riot_id = p.riot_id.or(p.summoner_name).unwrap_or_default();
        let game_name_ref = p
            .riot_id_game_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| riot_id.split('#').next().unwrap_or(""));
        let item_ids: Vec<u32> = p
            .items
            .into_iter()
            .map(|it| it.item_id)
            .filter(|&id| id > 0)
            .collect();

        let idx = players.len();
        if exact_me_idx.is_none()
            && !active_riot_id.is_empty()
            && riot_id.eq_ignore_ascii_case(&active_riot_id)
        {
            exact_me_idx = Some(idx);
        } else if fallback_me_idx.is_none()
            && !active_game_name.is_empty()
            && game_name_ref.eq_ignore_ascii_case(&active_game_name)
        {
            fallback_me_idx = Some(idx);
        }

        players.push(LiveClientPlayerState {
            riot_id,
            champion_name: p.champion_name,
            team: p.team,
            is_dead: p.is_dead,
            respawn_timer: finite_or_zero(p.respawn_timer),
            item_ids,
        });
    }

    let (is_dead, respawn_timer, active_champion_name, owned_item_ids) =
        if let Some(me) = exact_me_idx.or(fallback_me_idx).and_then(|i| players.get(i)) {
            (
                me.is_dead,
                me.respawn_timer,
                me.champion_name.clone(),
                me.item_ids.clone(),
            )
        } else {
            (false, 0.0, String::new(), Vec::new())
        };

    let resolved_champ_id = if fallback_champ_id > 0 {
        fallback_champ_id
    } else {
        ddragon.find_champion_id(&active_champion_name).unwrap_or(0)
    };

    let live_stats = if let Some(s) = active.and_then(|a| a.champion_stats) {
        let raw_crit = finite_or_zero(s.crit_chance);
        let crit_chance = if raw_crit > 1.5 {
            (raw_crit / 100.0).clamp(0.0, 2.0)
        } else {
            raw_crit.clamp(0.0, 2.0)
        };
        LiveChampionStats {
            current_health: finite_or_zero(s.current_health),
            max_health: finite_or_zero(s.max_health),
            crit_chance,
            ability_haste: finite_or_zero(s.ability_haste),
            armor_pen_percent: finite_or_zero(s.armor_penetration_percent),
            bonus_armor_pen_percent: finite_or_zero(s.bonus_armor_penetration_percent),
            physical_lethality: finite_or_zero(s.physical_lethality),
            magic_pen_flat: finite_or_zero(s.magic_penetration_flat),
            magic_pen_percent: finite_or_zero(s.magic_penetration_percent),
        }
    } else {
        LiveChampionStats::default()
    };

    let game_time = game_data
        .as_ref()
        .map(|g| finite_or_zero(g.game_time))
        .unwrap_or(0.0);
    let game_mode = game_data.map(|g| g.game_mode).unwrap_or_default();

    // Only scan events.Events when alive & economy hint could actually trigger (>= 3:00 & >= 2200G)
    let mut kill_streak = 0u32;
    if !is_dead && game_time >= 180.0 && current_gold >= 2200.0 {
        let matches_me_name = |name: &str| -> bool {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return false;
            }
            (!active_game_name.is_empty() && trimmed.eq_ignore_ascii_case(&active_game_name))
                || (!active_riot_id.is_empty() && trimmed.eq_ignore_ascii_case(&active_riot_id))
                || (!active_summoner_name.is_empty()
                    && trimmed.eq_ignore_ascii_case(&active_summoner_name))
        };
        if let Some(wrap) = root.events {
            for ev in wrap.events {
                if ev.event_name == "ChampionKill" {
                    if matches_me_name(&ev.victim_name) {
                        kill_streak = 0;
                    } else if matches_me_name(&ev.killer_name) {
                        kill_streak = kill_streak.saturating_add(1);
                    }
                }
            }
        }
    }

    LiveClientSnapshot {
        connected: true,
        game_time,
        game_mode,
        active_riot_id,
        active_champion_name,
        active_champion_id: resolved_champ_id,
        active_level,
        current_gold,
        is_dead,
        respawn_timer,
        owned_item_ids,
        next_item_goal: None,
        active_archetype_key: None,
        archetype_switch_notice: None,
        tactics: None,
        build_advisories: Vec::new(),
        picked_augments: Vec::new(),
        pending_transmutes: Vec::new(),
        live_sequence: 0,
        can_correct_augments: false,
        pending_grants: Vec::new(),
        pending_augment_count: Some(0),
        augment_revision: 0,
        current_round: 1,
        death_audit_count: 0,
        live_stats,
        kill_streak,
        economy_hint: None,
        stat_warnings: Vec::new(),
        players,
        updated_at_ms: now_ms(),
    }
}

#[cfg(test)]
pub fn parse_live_client_allgamedata(
    root: &Value,
    ddragon: &DDragonCatalog,
    fallback_champ_id: i64,
) -> LiveClientSnapshot {
    let typed: RawAllGameData = serde_json::from_value(root.clone()).unwrap_or_default();
    parse_live_client_raw(typed, ddragon, fallback_champ_id)
}

/// ARAM / KIWI-specific reset-to-buy window detector (only active while alive after 3:00).
pub fn compute_live_economy_hint(lc: &LiveClientSnapshot) -> Option<LiveEconomyHint> {
    if !lc.connected || lc.is_dead || lc.game_time < 180.0 {
        return None;
    }
    // Restrict reset-to-buy prompts to no-recall bridge modes (ARAM / KIWI)
    let mode_upper = lc.game_mode.to_ascii_uppercase();
    let is_no_recall_mode = mode_upper.is_empty()
        || mode_upper.contains("ARAM")
        || mode_upper.contains("KIWI")
        || mode_upper.contains("MAYHEM");
    if !is_no_recall_mode {
        return None;
    }
    if lc.live_stats.max_health <= 1.0 {
        return None;
    }
    let hp_ratio = (lc.live_stats.current_health / lc.live_stats.max_health).clamp(0.0, 1.0);
    let hp_pct = (hp_ratio * 100.0).round() as u8;

    let can_buy_goal = lc
        .next_item_goal
        .as_ref()
        .map(|g| g.gold_deficit == 0 && lc.current_gold >= 2200.0)
        .unwrap_or(false);
    let sitting_on_pile = lc.current_gold >= 3200.0 && lc.owned_item_ids.len() < 6;
    if !can_buy_goal && !sitting_on_pile {
        return None;
    }
    // Trigger on low HP (<=35%) when able to complete an item, OR massive gold hoard (>=4200G) at <=55% HP
    let should_trigger = hp_pct <= 35 || (lc.current_gold >= 4200.0 && hp_pct <= 55);
    if !should_trigger {
        return None;
    }

    let goal_label = lc
        .next_item_goal
        .as_ref()
        .map(|g| format!("「{}」", g.item_name))
        .unwrap_or_else(|| "关键成装".to_string());

    if lc.kill_streak >= 4 {
        return Some(LiveEconomyHint {
            kind: "bounty_hold".to_string(),
            hp_pct,
            kill_streak: lc.kill_streak,
            headline: format!("{}连杀大赏金 · 慎送", lc.kill_streak),
            detail: format!("够买{goal_label}但赏金高 · 优先断线送塔，避免白给对面赏金"),
        });
    }

    Some(LiveEconomyHint {
        kind: "reset_buy".to_string(),
        hp_pct,
        kill_streak: lc.kill_streak,
        headline: "买装窗口".to_string(),
        detail: format!("✓ 够买{goal_label} · 残血可寻机换人/送塔更新装备"),
    })
}

/// Riot Live Client Data API reports percentage penetration in live matches as a remaining-resist
/// multiplier (`1.0` = 0% pen, `0.65` = 35% pen), whereas legacy/offline fixtures may use `0.0`.
/// Values strictly within `(0.04, 0.96)` indicate real percentage penetration.
fn has_effective_pct_pen(raw: f64) -> bool {
    raw.is_finite() && raw > 0.04 && raw < 0.96
}

/// Real-time `championStats` overflow & zero-penetration gap warnings (capped at 2 concise items).
pub fn compute_live_stat_warnings(
    lc: &LiveClientSnapshot,
    tactics: Option<&LiveTeamTactics>,
    ddragon: &DDragonCatalog,
) -> Vec<LiveStatWarning> {
    if !lc.connected {
        return Vec::new();
    }
    let mut warnings = Vec::new();
    let st = &lc.live_stats;

    // 1. Crit overflow warning (skip Yasuo 157 / Yone 777 who convert excess crit into AD)
    let converts_excess_crit = matches!(lc.active_champion_id, 157 | 777);
    if !converts_excess_crit && st.crit_chance >= 0.75 {
        let crit_pct = (st.crit_chance * 100.0).round() as u32;
        if st.crit_chance >= 0.99 {
            warnings.push(LiveStatWarning {
                severity: "warn".to_string(),
                title: "暴击率已 100%（溢出预警）".to_string(),
                detail: "再拿暴击符文或补暴击装将直接溢出，优先转穿甲 / 吸血 / 保命".to_string(),
            });
        } else {
            warnings.push(LiveStatWarning {
                severity: "warn".to_string(),
                title: format!("暴击率已 {crit_pct}%（临近溢出）"),
                detail: "只需 1 件暴击装即满爆，注意避免重复叠加暴击符文与装备".to_string(),
            });
        }
    }

    // 2. Zero-penetration gap against enemy stacked resists
    if let Some(t) = tactics {
        let is_ad_carry = matches!(
            t.self_damage_profile,
            crate::ocr::tactics::DamageProfile::Ad
        ) && t.self_archetype.is_carry();
        let is_ap_carry = matches!(
            t.self_damage_profile,
            crate::ocr::tactics::DamageProfile::Ap
        ) && t.self_archetype.is_carry();

        let owned_has_pct_armor_pen = lc.owned_item_ids.iter().copied().any(|iid| {
            ddragon
                .get_item(iid)
                .map(|it| it.has_pct_armor_pen)
                .unwrap_or(false)
        });
        let owned_has_pct_magic_pen = lc.owned_item_ids.iter().copied().any(|iid| {
            ddragon
                .get_item(iid)
                .map(|it| it.has_pct_magic_pen)
                .unwrap_or(false)
        });

        let has_pct_armor_pen = has_effective_pct_pen(st.armor_pen_percent)
            || has_effective_pct_pen(st.bonus_armor_pen_percent)
            || owned_has_pct_armor_pen;
        let has_pct_magic_pen =
            has_effective_pct_pen(st.magic_pen_percent) || owned_has_pct_magic_pen;

        if is_ad_carry && t.enemy_stacked_armor >= 2 && !has_pct_armor_pen && lc.game_time >= 360.0 {
            warnings.push(LiveStatWarning {
                severity: "danger".to_string(),
                title: format!("敌方 {} 人高护甲 · 当前百分比护穿 0%", t.enemy_stacked_armor),
                detail: "下件优先补「多米尼克领主的致意 / 凡性的提醒 / 赛瑞尔达」".to_string(),
            });
        } else if is_ap_carry && t.enemy_stacked_mr >= 2 && !has_pct_magic_pen && lc.game_time >= 360.0 {
            warnings.push(LiveStatWarning {
                severity: "danger".to_string(),
                title: format!("敌方 {} 人高魔抗 · 当前百分比法穿 0%", t.enemy_stacked_mr),
                detail: "下件优先补「虚空之杖 / 焚天之花」打穿魔抗".to_string(),
            });
        }
    }

    // 3. Diminishing returns on ultra-high Ability Haste (low priority, only if < 2 warnings)
    if warnings.len() < 2 && st.ability_haste >= 135.0 {
        let ah = st.ability_haste.round() as u32;
        let cdr_pct = ((st.ability_haste / (100.0 + st.ability_haste)) * 100.0).round() as u32;
        warnings.push(LiveStatWarning {
            severity: "info".to_string(),
            title: format!("技能急速已 {ah}（CD 减免 {cdr_pct}%）"),
            detail: "技能急速进入边际递减区间，后续优先补穿透 / 法强 / 生存装".to_string(),
        });
    }

    warnings.truncate(2);
    warnings
}

/// Recursively compute remaining gold cost of `target_id` after deducting already-owned
/// recipe sub-components (consuming each owned item at most once via normalized base IDs).
fn remaining_recipe_cost(
    target_id: u32,
    owned_pool: &mut HashMap<u32, usize>,
    ddragon: &DDragonCatalog,
    depth: u8,
) -> u32 {
    let Some(meta) = ddragon.get_item(target_id) else {
        return 0;
    };
    if depth >= 5 || meta.from.is_empty() {
        return meta.gold_total;
    }
    let mut sub_credit: u32 = 0;
    for &sub_id in &meta.from {
        let base_sub = sub_id % 10000;
        let consumed = owned_pool.get_mut(&base_sub).and_then(|c| {
            if *c > 0 {
                *c -= 1;
                Some(base_sub)
            } else {
                None
            }
        });
        if let Some(cid) = consumed {
            if let Some(sm) = ddragon.get_item(cid) {
                sub_credit = sub_credit.saturating_add(sm.gold_total);
            }
        } else if let Some(sm) = ddragon.get_item(sub_id) {
            let sub_rem = remaining_recipe_cost(sub_id, owned_pool, ddragon, depth + 1);
            sub_credit = sub_credit.saturating_add(sm.gold_total.saturating_sub(sub_rem));
        }
    }
    meta.gold_total.saturating_sub(sub_credit)
}

/// Determine the next recommended item not yet owned and compute gold deficit.
/// Honors `priority_before_core` tactical advisories (e.g. Armor Crash -> Chain Vest 800G) first,
/// normalizes `% 10000` item variants, and deducts owned recipe sub-components without double-counting.
pub fn compute_next_item_goal(
    current_gold: f64,
    owned_item_ids: &[u32],
    hero_build: Option<&HexHeroBuildDetail>,
    active_archetype_key: Option<&str>,
    advisories: &[BuildAdvisory],
    ddragon: &DDragonCatalog,
) -> Option<NextItemGoal> {
    let owned_base: HashSet<u32> = owned_item_ids.iter().map(|&id| id % 10000).collect();
    let have = current_gold.max(0.0).floor() as u32;

    let build_goal = |item_id: u32, deduct_components: bool| -> Option<NextItemGoal> {
        let meta = ddragon.get_item(item_id)?;
        if meta.gold_total == 0 {
            return None;
        }
        let effective_cost = if deduct_components {
            let mut pool: HashMap<u32, usize> = HashMap::new();
            for &oid in owned_item_ids {
                *pool.entry(oid % 10000).or_insert(0) += 1;
            }
            remaining_recipe_cost(item_id, &mut pool, ddragon, 0)
        } else {
            meta.gold_total
        };
        Some(NextItemGoal {
            item_id,
            item_name: meta.name.clone(),
            icon_url: meta.icon_url.clone(),
            total_cost: effective_cost,
            gold_deficit: effective_cost.saturating_sub(have),
        })
    };

    // 1. Special priority_before_core rule items (e.g. Destiny Weapon, Quest items, Armor Crash Chain Vest)
    for adv in advisories {
        if adv.priority_before_core && !adv.satisfied {
            let target_item = adv.item_ids.iter().copied().find(|&iid| {
                let base = iid % 10000;
                base == 1031 || !owned_base.contains(&base)
            });
            if let Some(item_id) = target_item {
                let deduct_components = (item_id % 10000) != 1031;
                if let Some(goal) = build_goal(item_id, deduct_components) {
                    return Some(goal);
                }
            }
        }
    }

    let build = hero_build?;
    let mut candidates: Vec<u32> = Vec::new();
    // Prioritize the dynamically resolved active archetype's full core routes first; when pivoted away
    // from the default archetype, also prioritize archetype-aligned situational items so late-game
    // goals never revert to the default archetype (e.g. AP Karma never told to buy Moonstone 4th).
    let mut is_pivoted = false;
    if let Some(active_key) = active_archetype_key {
        if let Some(arch) = build
            .build_archetypes
            .iter()
            .find(|a| a.key == active_key)
        {
            is_pivoted = build
                .build_archetypes
                .first()
                .map(|def| def.key != arch.key)
                .unwrap_or(false);
            for core in &arch.core {
                candidates.extend(core.item_ids.iter().copied());
            }
            if is_pivoted {
                for row in build.situational.iter().chain(build.first_items.iter()) {
                    for &iid in &row.item_ids {
                        let is_boot_or_cheap = ddragon
                            .get_item(iid)
                            .map(|m| {
                                m.tags.iter().any(|t| t == "Boots")
                                    || (m.gold_total > 0 && m.gold_total < 1800)
                            })
                            .unwrap_or(false);
                        if !is_boot_or_cheap
                            && crate::sources::kiwi_guides::item_fits_archetype(
                                iid,
                                &arch.key,
                                ddragon,
                            )
                        {
                            candidates.push(iid);
                        }
                    }
                }
            }
        }
    }
    if !is_pivoted {
        if let Some(core) = build.core.first() {
            candidates.extend(core.item_ids.iter().copied());
        }
        if let Some(first) = build.first_items.first() {
            candidates.extend(first.item_ids.iter().copied());
        }
        // Late-game situational pool (skip boots & cheap starters from 6-item itemover_rec rows)
        for row in &build.situational {
            for &iid in &row.item_ids {
                let is_boot_or_cheap = ddragon
                    .get_item(iid)
                    .map(|m| {
                        m.tags.iter().any(|t| t == "Boots")
                            || (m.gold_total > 0 && m.gold_total < 1800)
                    })
                    .unwrap_or(false);
                if !is_boot_or_cheap {
                    candidates.push(iid);
                }
            }
        }
    }

    for item_id in candidates {
        if item_id == 0 || owned_base.contains(&(item_id % 10000)) {
            continue;
        }
        if let Some(goal) = build_goal(item_id, true) {
            return Some(goal);
        }
    }
    None
}

/// Detect confirmed same-team premade groups (>= 3 shared recent matches in SQLite) without guessing.
pub fn assign_premade_groups(
    team: &mut [LivePlayerCard],
    teammate_maps: &HashMap<String, HashMap<String, usize>>,
    start_group_id: u32,
) -> u32 {
    let n = team.len();
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for i in 0..n {
        let p_i = &team[i].puuid;
        if p_i.is_empty() {
            continue;
        }
        for j in (i + 1)..n {
            let p_j = &team[j].puuid;
            if p_j.is_empty() {
                continue;
            }
            let c_ij = teammate_maps
                .get(p_i)
                .and_then(|m| m.get(p_j))
                .copied()
                .unwrap_or(0);
            let c_ji = teammate_maps
                .get(p_j)
                .and_then(|m| m.get(p_i))
                .copied()
                .unwrap_or(0);
            if c_ij.max(c_ji) >= 3 {
                adj[i].push(j);
                adj[j].push(i);
            }
        }
    }

    let mut visited = vec![false; n];
    let mut next_gid = start_group_id;
    for i in 0..n {
        if visited[i] || adj[i].is_empty() {
            continue;
        }
        let mut stack = vec![i];
        let mut comp = Vec::new();
        visited[i] = true;
        while let Some(u) = stack.pop() {
            comp.push(u);
            for &v in &adj[u] {
                if !visited[v] {
                    visited[v] = true;
                    stack.push(v);
                }
            }
        }
        if comp.len() >= 2 {
            for idx in comp {
                team[idx].premade_group = Some(next_gid);
            }
            next_gid += 1;
        }
    }
    next_gid
}

fn apply_bundle(card: &mut LivePlayerCard, bundle: LivePlayerScoredBundle, still_loading: bool) {
    card.is_loading = still_loading;
    card.cached_ranked_tier = bundle.cached_ranked_tier;
    card.player_note = bundle.player_note;
    card.recent_wins = bundle.recent_wins;
    card.recent_losses = bundle.recent_losses;
    card.total_stored = bundle.total_stored;
    card.evaluation = Some(bundle.evaluation);
    card.fun_tags = bundle.fun_tags;
    card.recent_matches = bundle.recent_matches;
}

async fn hydrate_missing_summoner_names(
    lcu_http: &Client,
    creds: &LcuCredentials,
    cards: &mut [LivePlayerCard],
) {
    let base = format!("https://127.0.0.1:{}", creds.port);
    let auth = auth_header(&creds.token);
    let missing: Vec<(usize, String)> = cards
        .iter()
        .enumerate()
        .filter(|(_, c)| !c.puuid.is_empty() && c.game_name.is_empty())
        .map(|(idx, c)| (idx, c.puuid.clone()))
        .collect();
    if missing.is_empty() {
        return;
    }

    let futs = missing.into_iter().map(|(idx, puuid)| {
        let url = format!("{base}/lol-summoner/v2/summoners/puuid/{puuid}");
        let auth = auth.clone();
        async move {
            let resp = lcu_http.get(&url).header("Authorization", &auth).send().await.ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let v: Value = resp.json().await.ok()?;
            let gn = v
                .get("gameName")
                .and_then(|x| x.as_str())
                .filter(|s| !s.is_empty())
                .or_else(|| v.get("displayName").and_then(|x| x.as_str()))
                .unwrap_or("")
                .to_string();
            let tl = v
                .get("tagLine")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            Some((idx, gn, tl))
        }
    });

    for res in futures_util::future::join_all(futs).await.into_iter().flatten() {
        let (idx, gn, tl) = res;
        if let Some(card) = cards.get_mut(idx) {
            if !gn.is_empty() {
                card.game_name = gn;
            }
            if !tl.is_empty() {
                card.tag_line = tl;
            }
        }
    }
}

pub async fn fetch_live_roster(
    lcu_http: &Client,
    creds: &LcuCredentials,
    phase: &GameflowPhase,
    queue_id: Option<i64>,
    local_puuid: Option<&str>,
    known_names: &HashMap<String, (String, String)>,
) -> Option<LiveGameSnapshot> {
    let base = format!("https://127.0.0.1:{}", creds.port);
    let auth = auth_header(&creds.token);

    let mut snap = match phase {
        GameflowPhase::ChampSelect => {
            let url = format!("{base}/lol-champ-select/v1/session");
            let resp = lcu_http.get(&url).header("Authorization", &auth).send().await.ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let val: Value = resp.json().await.ok()?;
            // Backfill queue_id from /lol-gameflow/v1/session if caller didn't have it yet
            let effective_qid = match queue_id {
                Some(q) if q > 0 => Some(q),
                _ => {
                    let gf_url = format!("{base}/lol-gameflow/v1/session");
                    if let Ok(r) = lcu_http.get(&gf_url).header("Authorization", &auth).send().await {
                        r.json::<Value>()
                            .await
                            .ok()
                            .and_then(|v| {
                                v.get("gameData")
                                    .and_then(|g| g.get("queue"))
                                    .and_then(|q| q.get("id"))
                                    .and_then(|id| id.as_i64())
                            })
                    } else {
                        None
                    }
                }
            };
            let mut parsed = parse_champ_select_session(&val, effective_qid, local_puuid);

            // In ARAM / KIWI Champion Cards mode, fetch `/lol-champ-select/v1/pickable-champion-ids`
            // so the 2-3 initial offered champion cards are visible BEFORE picking the first champion.
            let is_aram_like = matches!(effective_qid, Some(2400) | Some(3270) | Some(450))
                || val
                    .get("benchEnabled")
                    .and_then(|b| b.as_bool())
                    .unwrap_or(false);
            if is_aram_like {
                let pickable_url = format!("{base}/lol-champ-select/v1/pickable-champion-ids");
                if let Ok(pr) = lcu_http.get(&pickable_url).header("Authorization", &auth).send().await {
                    if pr.status().is_success() {
                        if let Ok(ids) = pr.json::<Vec<i64>>().await {
                            // Only treat as offered Champion Cards when scoped (1..=15), never full 170+ pool
                            let clean: Vec<i64> = ids.into_iter().filter(|&id| id > 0).collect();
                            if !clean.is_empty() && clean.len() <= 15 {
                                for cid in clean {
                                    if !parsed.offered_champion_ids.contains(&cid) {
                                        parsed.offered_champion_ids.push(cid);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            parsed
        }
        GameflowPhase::InProgress => {
            let url = format!("{base}/lol-gameflow/v1/session");
            let resp = lcu_http.get(&url).header("Authorization", &auth).send().await.ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let val: Value = resp.json().await.ok()?;
            parse_gameflow_session(&val, local_puuid)
        }
        _ => return None,
    };

    // Backfill already-known summoner names from RAM before hitting LCU `/lol-summoner/v2/summoners/puuid`
    for card in snap.blue_team.iter_mut().chain(snap.red_team.iter_mut()) {
        if !card.puuid.is_empty() && card.game_name.is_empty() {
            if let Some((gn, tl)) = known_names.get(&card.puuid) {
                if !gn.is_empty() {
                    card.game_name = gn.clone();
                }
                if card.tag_line.is_empty() && !tl.is_empty() {
                    card.tag_line = tl.clone();
                }
            }
        }
    }

    hydrate_missing_summoner_names(lcu_http, creds, &mut snap.blue_team).await;
    hydrate_missing_summoner_names(lcu_http, creds, &mut snap.red_team).await;
    Some(snap)
}

/// Reuse already-hydrated player cards (history, scores, fun tags, notes, premade groups, familiar radar)
/// from `prev` when `snap` is an incremental update in the same phase & queue (e.g. ChampSelect rerolls / swaps).
/// Returns `true` when EVERY card with a non-empty PUUID was reused from RAM, allowing Phase 1 SQLite re-scoring
/// to be skipped completely.
pub fn reuse_cached_roster_cards(snap: &mut LiveGameSnapshot, prev: &LiveGameSnapshot) -> bool {
    if prev.updated_at_ms == 0
        || snap.phase != prev.phase
        || snap.queue_filter != prev.queue_filter
        || snap.local_puuid != prev.local_puuid
    {
        return false;
    }
    let mut prev_by_puuid: HashMap<&str, &LivePlayerCard> = HashMap::new();
    for c in prev.blue_team.iter().chain(prev.red_team.iter()) {
        if !c.puuid.is_empty() {
            prev_by_puuid.insert(c.puuid.as_str(), c);
        }
    }
    if prev_by_puuid.is_empty() {
        return false;
    }
    let mut any_puuid = false;
    let mut all_reused = true;
    for card in snap.blue_team.iter_mut().chain(snap.red_team.iter_mut()) {
        if card.puuid.is_empty() {
            continue;
        }
        any_puuid = true;
        if let Some(old) = prev_by_puuid.get(card.puuid.as_str()) {
            if card.game_name.is_empty() && !old.game_name.is_empty() {
                card.game_name = old.game_name.clone();
            }
            if card.tag_line.is_empty() && !old.tag_line.is_empty() {
                card.tag_line = old.tag_line.clone();
            }
            card.is_loading = old.is_loading;
            card.premade_group = old.premade_group;
            card.cached_ranked_tier = old.cached_ranked_tier.clone();
            card.player_note = old.player_note.clone();
            card.recent_wins = old.recent_wins;
            card.recent_losses = old.recent_losses;
            card.total_stored = old.total_stored;
            card.evaluation = old.evaluation.clone();
            card.fun_tags = old.fun_tags.clone();
            card.recent_matches = old.recent_matches.clone();
            card.familiar = old.familiar.clone();
        } else {
            all_reused = false;
        }
    }
    if any_puuid && all_reused {
        snap.personal_champion_stats = prev.personal_champion_stats.clone();
        snap.loading_players = snap
            .blue_team
            .iter()
            .chain(snap.red_team.iter())
            .any(|c| c.is_loading);
        snap.updated_at_ms = now_ms();
        true
    } else {
        false
    }
}

/// Incrementally populate `personal_champion_stats` ONLY for ChampSelect hero IDs not yet cached in `snap`.
pub fn backfill_missing_personal_champ_stats(
    snap: &mut LiveGameSnapshot,
    storage: &MatchStorage,
    catalog: &DDragonCatalog,
) {
    if snap.phase != GameflowPhase::ChampSelect {
        return;
    }
    let Some(ref local_puuid) = snap.local_puuid else {
        return;
    };
    if local_puuid.trim().is_empty() {
        return;
    }
    let mut missing: Vec<i64> = Vec::new();
    let mut check = |cid: i64| {
        if cid > 0 && !snap.personal_champion_stats.contains_key(&cid) && !missing.contains(&cid) {
            missing.push(cid);
        }
    };
    check(snap.local_champion_id);
    for &cid in &snap.offered_champion_ids {
        check(cid);
    }
    for &cid in &snap.bench_champion_ids {
        check(cid);
    }
    if missing.is_empty() {
        return;
    }
    let q_ids = queue_ids_for_filter(&snap.queue_filter);
    let extra = compute_personal_champion_stats(storage, local_puuid, &q_ids, &missing, catalog);
    snap.personal_champion_stats.extend(extra);
}

/// Phase 1 (0ms): Immediately hydrate all players in the snapshot from local SQLite cache.
pub fn hydrate_snapshot_from_cache(
    snap: &mut LiveGameSnapshot,
    storage: &MatchStorage,
    catalog: &DDragonCatalog,
    hex_data: &HexDataSnapshot,
) {
    let qf = snap.queue_filter.clone();
    let mut mate_maps: HashMap<String, HashMap<String, usize>> = HashMap::new();

    for card in snap.blue_team.iter_mut().chain(snap.red_team.iter_mut()) {
        if card.puuid.is_empty() {
            continue;
        }
        let bundle = evaluate_live_player_from_storage(storage, catalog, hex_data, &card.puuid, &qf);
        let mates: HashMap<String, usize> = bundle
            .recent_teammates
            .iter()
            .map(|m| (m.puuid.clone(), m.games))
            .collect();
        mate_maps.insert(card.puuid.clone(), mates);
        let needs_sync = bundle.total_stored < 15;
        apply_bundle(card, bundle, needs_sync);
    }

    let next_gid = assign_premade_groups(&mut snap.blue_team, &mate_maps, 1);
    assign_premade_groups(&mut snap.red_team, &mate_maps, next_gid);

    refresh_personal_memory_for_snapshot(snap, storage, catalog);

    snap.loading_players = snap
        .blue_team
        .iter()
        .chain(snap.red_team.iter())
        .any(|c| c.is_loading);
    snap.updated_at_ms = now_ms();
}

/// Populate personal champion mastery (offered + bench + local champion) & familiar player radar
/// strictly from local SQLite (<5ms, zero network).
pub fn refresh_personal_memory_for_snapshot(
    snap: &mut LiveGameSnapshot,
    storage: &MatchStorage,
    catalog: &DDragonCatalog,
) {
    let Some(ref local_puuid) = snap.local_puuid else {
        return;
    };
    if local_puuid.trim().is_empty() {
        return;
    }

    // Personal champion mastery is ONLY displayed in ChampSelect (OverlayDraft).
    // Skipping it during InProgress avoids unnecessary SQLite reads at match entry.
    if snap.phase == GameflowPhase::ChampSelect {
        let mut champ_ids: Vec<i64> = Vec::new();
        if snap.local_champion_id > 0 {
            champ_ids.push(snap.local_champion_id);
        }
        champ_ids.extend(snap.offered_champion_ids.iter().copied());
        champ_ids.extend(snap.bench_champion_ids.iter().copied());
        let q_ids = queue_ids_for_filter(&snap.queue_filter);
        snap.personal_champion_stats =
            compute_personal_champion_stats(storage, local_puuid, &q_ids, &champ_ids, catalog);
    }

    let other_puuids: Vec<String> = snap
        .blue_team
        .iter()
        .chain(snap.red_team.iter())
        .filter(|c| !c.puuid.is_empty() && c.puuid != *local_puuid)
        .map(|c| c.puuid.clone())
        .collect();
    let familiar_map = compute_familiar_encounters(storage, local_puuid, &other_puuids);
    for card in snap.blue_team.iter_mut().chain(snap.red_team.iter_mut()) {
        if !card.puuid.is_empty() && card.puuid != *local_puuid {
            card.familiar = familiar_map.get(&card.puuid).cloned();
        }
    }
}

/// Phase 2 (throttled background): Sync up to 1 page (capped at 20 matches) per loading player
/// from SGP/LCU with dynamic concurrency (faster during loading screen before 3D Live Client
/// connects, automatically stepping down to gentle EcoQoS concurrency once 3D gameplay starts).
#[allow(clippy::too_many_arguments)]
pub async fn enrich_snapshot_network(
    snap: &mut LiveGameSnapshot,
    lcu_http: &Client,
    sgp_http: &Client,
    sgp_cursors: &RwLock<HashMap<(String, String), SgpTagCursor>>,
    creds: Option<&LcuCredentials>,
    storage: &std::sync::Arc<MatchStorage>,
    catalog: &std::sync::Arc<DDragonCatalog>,
    hex_data: &std::sync::Arc<HexDataSnapshot>,
    force_refresh: bool,
    loading_concurrency: usize,
    in_game_concurrency: usize,
    live_client_connected: Option<&std::sync::atomic::AtomicBool>,
    skip_puuids: &HashSet<String>,
    cancel_gen: Option<(&std::sync::atomic::AtomicU64, u64)>,
) {
    let qf = snap.queue_filter.clone();
    let puuids: Vec<String> = snap
        .blue_team
        .iter()
        .chain(snap.red_team.iter())
        .filter(|c| {
            !c.puuid.is_empty()
                && (force_refresh || (c.is_loading && !skip_puuids.contains(&c.puuid)))
        })
        .map(|c| c.puuid.clone())
        .collect();
    if puuids.is_empty() {
        for card in snap.blue_team.iter_mut().chain(snap.red_team.iter_mut()) {
            if skip_puuids.contains(&card.puuid) {
                card.is_loading = false;
            }
        }
        snap.loading_players = false;
        return;
    }

    let sgp_ctx = match creds {
        Some(c) => crate::lcu::matches::fetch_sgp_context(lcu_http, c).await,
        None => None,
    };
    let sgp_ref = sgp_ctx
        .as_ref()
        .map(|(host, tok, _)| (*host, tok.as_str()));

    let mut bundles: HashMap<String, LivePlayerScoredBundle> = HashMap::new();
    let local_puuid_ref = snap.local_puuid.as_deref();
    let mut cursor = 0usize;
    while cursor < puuids.len() {
        if let Some((gen_atom, expected)) = cancel_gen {
            if gen_atom.load(std::sync::atomic::Ordering::SeqCst) != expected {
                return;
            }
        }
        let in_3d = live_client_connected
            .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire));
        let chunk_size = if in_3d {
            in_game_concurrency
        } else {
            loading_concurrency
        }
        .clamp(1, 3);
        let end = (cursor + chunk_size).min(puuids.len());
        let chunk = &puuids[cursor..end];
        cursor = end;
        let futs = chunk.iter().map(|puuid| {
            let p = puuid.clone();
            let q = qf.clone();
            let is_self = local_puuid_ref == Some(puuid.as_str());
            async move {
                let b = sync_and_score_live_player(
                    lcu_http,
                    sgp_http,
                    sgp_cursors,
                    sgp_ref,
                    creds,
                    storage,
                    catalog,
                    hex_data,
                    &p,
                    is_self,
                    &q,
                    force_refresh,
                )
                .await;
                (p, b)
            }
        });
        let results = futures_util::future::join_all(futs).await;
        for (p, b) in results {
            bundles.insert(p, b);
        }
    }

    let mut mate_maps: HashMap<String, HashMap<String, usize>> = HashMap::new();
    for (puuid, b) in &bundles {
        mate_maps.insert(
            puuid.clone(),
            b.recent_teammates
                .iter()
                .map(|m| (m.puuid.clone(), m.games))
                .collect(),
        );
    }

    let blue_touched = snap.blue_team.iter().any(|c| bundles.contains_key(&c.puuid));
    let red_touched = snap.red_team.iter().any(|c| bundles.contains_key(&c.puuid));

    // Backfill cached (non-bundle) teammates on touched teams from SQLite so Phase 2
    // recomputation never wipes premade links among already-cached players (e.g. local duo).
    let mut missing_queries: Vec<(String, Vec<String>)> = Vec::new();
    if blue_touched {
        let blue_puuids: Vec<String> = snap
            .blue_team
            .iter()
            .filter(|c| !c.puuid.is_empty())
            .map(|c| c.puuid.clone())
            .collect();
        for p in &blue_puuids {
            if !mate_maps.contains_key(p) {
                missing_queries.push((p.clone(), blue_puuids.clone()));
            }
        }
    }
    if red_touched {
        let red_puuids: Vec<String> = snap
            .red_team
            .iter()
            .filter(|c| !c.puuid.is_empty())
            .map(|c| c.puuid.clone())
            .collect();
        for p in &red_puuids {
            if !mate_maps.contains_key(p) {
                missing_queries.push((p.clone(), red_puuids.clone()));
            }
        }
    }
    if !missing_queries.is_empty() {
        let st = std::sync::Arc::clone(storage);
        let q_ids = queue_ids_for_filter(&qf);
        let backfilled = tokio::task::spawn_blocking(move || {
            let _prio = crate::ocr::BgThreadPriorityGuard::enter();
            let mut extra: HashMap<String, HashMap<String, usize>> = HashMap::new();
            for (p, team_puuids) in missing_queries {
                if let Ok(m) = st.query_recent_teammate_counts_sql(&p, &q_ids, &team_puuids, 300, 36) {
                    extra.insert(p, m);
                }
            }
            extra
        })
        .await
        .unwrap_or_default();
        for (p, m) in backfilled {
            mate_maps.entry(p).or_insert(m);
        }
    }

    for card in snap.blue_team.iter_mut().chain(snap.red_team.iter_mut()) {
        if let Some(b) = bundles.remove(&card.puuid) {
            apply_bundle(card, b, false);
        } else {
            card.is_loading = false;
        }
    }

    recompute_touched_premade_groups(
        &mut snap.blue_team,
        &mut snap.red_team,
        &mate_maps,
        blue_touched,
        red_touched,
    );
    snap.loading_players = false;
    snap.updated_at_ms = now_ms();
}

fn recompute_touched_premade_groups(
    blue_team: &mut [LivePlayerCard],
    red_team: &mut [LivePlayerCard],
    mate_maps: &HashMap<String, HashMap<String, usize>>,
    blue_touched: bool,
    red_touched: bool,
) {
    if blue_touched {
        for c in blue_team.iter_mut() {
            c.premade_group = None;
        }
        let next_gid = assign_premade_groups(blue_team, mate_maps, 1);
        // If red was untouched, renumber any existing red premade IDs cleanly after blue's range
        // so both teams never share the same group number (e.g. both displaying "黑1").
        if !red_touched {
            let mut remap: HashMap<u32, u32> = HashMap::new();
            let mut cur = next_gid;
            for c in red_team.iter_mut() {
                if let Some(old_gid) = c.premade_group {
                    let mapped = *remap.entry(old_gid).or_insert_with(|| {
                        let g = cur;
                        cur += 1;
                        g
                    });
                    c.premade_group = Some(mapped);
                }
            }
        }
    }
    if red_touched {
        for c in red_team.iter_mut() {
            c.premade_group = None;
        }
        let next_gid = blue_team
            .iter()
            .filter_map(|c| c.premade_group)
            .max()
            .unwrap_or(0)
            + 1;
        assign_premade_groups(red_team, mate_maps, next_gid);
    }
}

pub async fn poll_live_client_data(
    live_http: &Client,
    ddragon: &DDragonCatalog,
    fallback_champ_id: i64,
) -> Option<LiveClientSnapshot> {
    let resp = live_http.get(LIVE_CLIENT_URL).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let raw: RawAllGameData = resp.json().await.ok()?;
    Some(parse_live_client_raw(raw, ddragon, fallback_champ_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::ddragon::{ChampionMeta, ItemMeta};
    use crate::sources::hex101::HexBuildItemRow;

    #[test]
    fn parses_champ_select_bench_and_local_team() {
        let json = serde_json::json!({
            "localPlayerCellId": 1,
            "myTeam": [
                { "cellId": 0, "team": 2, "puuid": "p-ally", "championId": 103, "spell1Id": 4, "spell2Id": 32 },
                { "cellId": 1, "team": 2, "puuid": "p-me", "championId": 223, "spell1Id": 4, "spell2Id": 32 }
            ],
            "theirTeam": [],
            "benchChampions": [
                { "championId": 145 },
                { "championId": 81 }
            ]
        });
        let snap = parse_champ_select_session(&json, Some(2400), Some("p-me"));
        assert_eq!(snap.my_team_id, 200);
        assert_eq!(snap.local_champion_id, 223);
        assert_eq!(snap.red_team.len(), 2);
        assert!(snap.blue_team.is_empty());
        assert_eq!(snap.bench_champion_ids, vec![145, 81]);
        assert_eq!(snap.queue_filter, "kiwi");
    }

    #[test]
    fn parses_gameflow_session_ten_players() {
        let json = serde_json::json!({
            "gameData": {
                "queue": { "id": 2400 },
                "teamOne": [
                    { "puuid": "b1", "riotIdGameName": "BlueOne", "riotIdTagLine": "111", "championId": 223 }
                ],
                "teamTwo": [
                    { "puuid": "r1", "summonerName": "RedOne#222", "championId": 81 }
                ]
            }
        });
        let snap = parse_gameflow_session(&json, Some("r1"));
        assert_eq!(snap.my_team_id, 200);
        assert_eq!(snap.local_champion_id, 81);
        assert_eq!(snap.blue_team[0].game_name, "BlueOne");
        assert_eq!(snap.red_team[0].game_name, "RedOne");
        assert_eq!(snap.red_team[0].tag_line, "222");
    }

    #[test]
    fn parses_live_client_and_computes_next_item_deficit() {
        let mut ddragon = DDragonCatalog::default();
        ddragon.champions.insert(
            223,
            ChampionMeta {
                id: 223,
                key: "TahmKench".into(),
                name: "河流之王".into(),
                title: "塔姆".into(),
                tags: vec!["Tank".into()],
                icon_url: String::new(),
                ..Default::default()
            },
        );
        ddragon.items.insert(
            3084,
            ItemMeta {
                id: 3084,
                name: "心之钢".into(),
                gold_total: 3000,
                icon_url: "https://img/3084.png".into(),
                hp: 900.0,
                ..Default::default()
            },
        );
        ddragon.items.insert(
            3083,
            ItemMeta {
                id: 3083,
                name: "狂徒铠甲".into(),
                gold_total: 3100,
                icon_url: "https://img/3083.png".into(),
                hp: 1000.0,
                ..Default::default()
            },
        );

        let build = HexHeroBuildDetail {
            champion_id: 223,
            core: vec![HexBuildItemRow {
                item_ids: vec![3084, 3083],
                pick_rate: Some(0.32),
                win_rate: Some(0.58),
            }],
            ..Default::default()
        };

        let raw = serde_json::json!({
            "activePlayer": { "riotId": "Me#CN1", "riotIdGameName": "Me", "currentGold": 2450.5, "level": 11 },
            "gameData": { "gameMode": "KIWI", "gameTime": 612.4 },
            "allPlayers": [
                {
                    "riotId": "Me#CN1",
                    "riotIdGameName": "Me",
                    "riotIdTagLine": "CN1",
                    "championName": "河流之王",
                    "team": "ORDER",
                    "level": 11,
                    "isDead": true,
                    "respawnTimer": 16.2,
                    "scores": { "kills": 4, "deaths": 3, "assists": 12, "creepScore": 28 },
                    "items": [{ "itemID": 3084 }]
                }
            ]
        });

        let mut snap = parse_live_client_allgamedata(&raw, &ddragon, 223);
        snap.next_item_goal = compute_next_item_goal(
            snap.current_gold,
            &snap.owned_item_ids,
            Some(&build),
            None,
            &[],
            &ddragon,
        );
        assert!(snap.connected);
        assert!(snap.is_dead);
        assert!((snap.respawn_timer - 16.2).abs() < 1e-3);
        // 3084 is already owned -> next item should be 3083 (3100 - 2450 = 650)
        let goal = snap.next_item_goal.expect("next item goal");
        assert_eq!(goal.item_id, 3083);
        assert_eq!(goal.item_name, "狂徒铠甲");
        assert_eq!(goal.gold_deficit, 650);
    }

    #[test]
    fn detects_confirmed_premade_groups_only_above_threshold() {
        let mut team = vec![
            empty_player_card(100),
            empty_player_card(100),
            empty_player_card(100),
        ];
        team[0].puuid = "a".into();
        team[1].puuid = "b".into();
        team[2].puuid = "c".into();

        let mut mates: HashMap<String, HashMap<String, usize>> = HashMap::new();
        mates.insert("a".into(), HashMap::from([("b".into(), 4), ("c".into(), 2)]));
        let next = assign_premade_groups(&mut team, &mates, 1);
        assert_eq!(next, 2);
        assert_eq!(team[0].premade_group, Some(1));
        assert_eq!(team[1].premade_group, Some(1));
        assert_eq!(team[2].premade_group, None);
    }

    #[test]
    fn computes_economy_reset_and_bounty_hold_and_stat_overflow_warnings() {
        let mut lc = LiveClientSnapshot {
            connected: true,
            game_time: 420.0,
            game_mode: "KIWI".into(),
            active_champion_id: 222,
            current_gold: 3450.0,
            is_dead: false,
            owned_item_ids: vec![3006, 3031],
            next_item_goal: Some(NextItemGoal {
                item_id: 3085,
                item_name: "卢安娜的飓风".into(),
                icon_url: String::new(),
                total_cost: 2650,
                gold_deficit: 0,
            }),
            live_stats: LiveChampionStats {
                current_health: 400.0,
                max_health: 1800.0,
                crit_chance: 1.0,
                ability_haste: 40.0,
                ..Default::default()
            },
            kill_streak: 2,
            ..Default::default()
        };

        let hint = compute_live_economy_hint(&lc).expect("reset buy window");
        assert_eq!(hint.kind, "reset_buy");
        assert_eq!(hint.hp_pct, 22);

        lc.kill_streak = 5;
        let bounty = compute_live_economy_hint(&lc).expect("bounty hold");
        assert_eq!(bounty.kind, "bounty_hold");
        assert_eq!(bounty.kill_streak, 5);

        let tactics = LiveTeamTactics {
            ally_summary: String::new(),
            enemy_summary: String::new(),
            enemy_damage_hint: String::new(),
            self_archetype: crate::ocr::tactics::KiwiArchetype::Marksman,
            self_damage_profile: crate::ocr::tactics::DamageProfile::Ad,
            self_archetype_label: "持续射手".into(),
            enemy_tanks: 2,
            enemy_bruisers: 1,
            enemy_squishies: 2,
            enemy_poke: 1,
            enemy_enchanters: 0,
            enemy_ap_count: 2,
            enemy_ad_count: 3,
            enemy_stacked_armor: 3,
            enemy_stacked_mr: 0,
            ally_frontline_count: 1,
            enemy_sustain_count: 0,
            enemy_hp_stackers: 1,
            enemy_shield_count: 0,
            enemy_crit_count: 1,
            enemy_cc_count: 2,
            enemy_armor_names: vec![],
            enemy_mr_names: vec![],
            enemy_sustain_names: vec![],
            enemy_shield_names: vec![],
            enemy_crit_names: vec![],
            threat_tags: vec![],
        };
        let dd = DDragonCatalog::default();
        // Live Riot client sends 1.0 multiplier when player has 0% penetration!
        lc.live_stats.armor_pen_percent = 1.0;
        lc.live_stats.bonus_armor_pen_percent = 1.0;
        let warns = compute_live_stat_warnings(&lc, Some(&tactics), &dd);
        assert_eq!(warns.len(), 2);
        assert!(warns[0].title.contains("100%"));
        assert!(warns[1].title.contains("高护甲"));

        // With real 35% armor pen (multiplier 0.65), penetration warning clears
        lc.live_stats.armor_pen_percent = 0.65;
        let warns_with_pen = compute_live_stat_warnings(&lc, Some(&tactics), &dd);
        assert!(!warns_with_pen.iter().any(|w| w.title.contains("高护甲")));
        lc.live_stats.armor_pen_percent = 1.0;

        // Yasuo (157) converts excess crit -> must not warn on crit overflow
        lc.active_champion_id = 157;
        let yasuo_warns = compute_live_stat_warnings(&lc, Some(&tactics), &dd);
        assert!(!yasuo_warns.iter().any(|w| w.title.contains("暴击")));
    }

    #[test]
    fn next_item_goal_follows_active_archetype_over_stale_101_first_item() {
        use crate::sources::hex101::HexBuildArchetype;

        let mut dd = DDragonCatalog::default();
        for (id, name, gold, ap) in [
            (6617, "月石再生器", 2200, 25.0),
            (2526, "耳语头环", 2250, 0.0),
            (3118, "残疫", 2700, 85.0),
            (3089, "灭世者的死亡之帽", 3600, 130.0),
            (4645, "影焰", 3200, 110.0),
        ] {
            dd.items.insert(
                id,
                ItemMeta {
                    id,
                    name: name.into(),
                    gold_total: gold,
                    ap,
                    tags: if ap >= 50.0 {
                        vec!["SpellDamage".into()]
                    } else {
                        vec![]
                    },
                    ..Default::default()
                },
            );
        }
        let build = HexHeroBuildDetail {
            champion_id: 43,
            first_items: vec![HexBuildItemRow {
                item_ids: vec![3118], // stale 101 AP first item
                pick_rate: Some(0.65),
                win_rate: Some(0.487),
            }],
            core: vec![HexBuildItemRow {
                item_ids: vec![6617, 2526],
                pick_rate: Some(0.24),
                win_rate: Some(0.591),
            }],
            build_archetypes: vec![
                HexBuildArchetype {
                    key: "utility".into(),
                    label: "软辅流".into(),
                    pick_rate: 0.33,
                    win_rate: 0.559,
                    core: vec![HexBuildItemRow {
                        item_ids: vec![6617, 2526],
                        pick_rate: Some(0.13),
                        win_rate: Some(0.591),
                    }],
                },
                HexBuildArchetype {
                    key: "ap".into(),
                    label: "法术流".into(),
                    pick_rate: 0.26,
                    win_rate: 0.461,
                    core: vec![
                        HexBuildItemRow {
                            item_ids: vec![3118, 3089],
                            pick_rate: Some(0.31),
                            win_rate: Some(0.470),
                        },
                        HexBuildItemRow {
                            item_ids: vec![3118, 4645],
                            pick_rate: Some(0.18),
                            win_rate: Some(0.468),
                        },
                    ],
                },
            ],
            ..Default::default()
        };

        // 0 items -> targets Moonstone (6617), NOT stale 101 Malignance (3118)
        let g0 = compute_next_item_goal(1000.0, &[], Some(&build), Some("utility"), &[], &dd)
            .expect("utility goal");
        assert_eq!(g0.item_id, 6617);

        // Player buys Malignance (3118) -> active archetype becomes "ap" -> targets Rabadon (3089)
        let g_ap = compute_next_item_goal(1000.0, &[3118], Some(&build), Some("ap"), &[], &dd)
            .expect("ap goal");
        assert_eq!(g_ap.item_id, 3089);

        // After finishing 3118 + 3089 on pivoted AP Karma, next goal stays AP (Shadowflame 4645), NOT Moonstone (6617)
        let g_ap3 =
            compute_next_item_goal(1000.0, &[3118, 3089], Some(&build), Some("ap"), &[], &dd)
                .expect("ap 3rd goal");
        assert_eq!(g_ap3.item_id, 4645);

        // Once all AP items are owned on pivoted AP Karma, must NOT leak default Utility Moonstone (6617)
        let g_ap_done = compute_next_item_goal(
            1000.0,
            &[3118, 3089, 4645],
            Some(&build),
            Some("ap"),
            &[],
            &dd,
        );
        assert!(g_ap_done.is_none());
    }

    #[test]
    fn recompute_touched_premade_groups_preserves_cached_duos_and_disjoint_team_ids() {
        let mk = |puuid: &str, premade: Option<u32>| LivePlayerCard {
            team_id: 100,
            cell_id: 0,
            puuid: puuid.into(),
            game_name: String::new(),
            tag_line: String::new(),
            champion_id: 0,
            assigned_position: String::new(),
            is_self: false,
            is_loading: false,
            premade_group: premade,
            cached_ranked_tier: None,
            player_note: None,
            recent_wins: 0,
            recent_losses: 0,
            total_stored: 0,
            evaluation: None,
            fun_tags: Vec::new(),
            recent_matches: Vec::new(),
            familiar: None,
        };
        // Blue had cached duo (b1, b2) plus newly-synced solo (b3); Red already had premade group 1.
        let mut blue = vec![mk("b1", Some(1)), mk("b2", Some(1)), mk("b3", None)];
        let mut red = vec![mk("r1", Some(1)), mk("r2", Some(1))];
        let mut mate_maps: HashMap<String, HashMap<String, usize>> = HashMap::new();
        // Backfilled cached b1<->b2 SQLite count = 5
        mate_maps.insert("b1".into(), HashMap::from([("b2".into(), 5)]));
        mate_maps.insert("b3".into(), HashMap::new());

        recompute_touched_premade_groups(&mut blue, &mut red, &mate_maps, true, false);

        assert_eq!(blue[0].premade_group, Some(1));
        assert_eq!(blue[1].premade_group, Some(1));
        assert_eq!(blue[2].premade_group, None);
        // Untouched red group must be shifted to 2 so blue & red never collide on group 1
        assert_eq!(red[0].premade_group, Some(2));
        assert_eq!(red[1].premade_group, Some(2));
    }

    #[test]
    fn raw_all_game_data_tolerates_explicit_null_fields() {
        let payload = r#"{
            "activePlayer": {
                "riotId": "Me#1",
                "currentGold": null,
                "level": null,
                "championStats": {
                    "currentHealth": null,
                    "maxHealth": 1200.0,
                    "critChance": null
                }
            },
            "allPlayers": [
                {
                    "riotId": "Me#1",
                    "championName": null,
                    "team": "ORDER",
                    "isDead": null,
                    "respawnTimer": null,
                    "items": [{"itemID": null}, {"itemID": 3031}]
                }
            ],
            "gameData": {"gameTime": null, "gameMode": null},
            "events": {"Events": [{"EventName": "ChampionKill", "KillerName": null, "VictimName": null}]}
        }"#;
        let parsed: RawAllGameData = serde_json::from_str(payload).expect("should tolerate explicit nulls");
        assert_eq!(parsed.all_players.len(), 1);
        assert_eq!(parsed.all_players[0].items.len(), 2);
        assert_eq!(parsed.all_players[0].items[0].item_id, 0);
        assert_eq!(parsed.all_players[0].items[1].item_id, 3031);
    }
}
