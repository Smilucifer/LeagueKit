//! Live game roster (ChampSelect & InProgress LCU session) + Live Client Data API (127.0.0.1:2999).
//!
//! Strictly read-only, zero memory reading, zero process injection.
//! - ChampSelect: GET /lol-champ-select/v1/session (+ /lol-summoner/v2/summoners/puuid/{puuid})
//! - InProgress:  GET /lol-gameflow/v1/session
//! - Live Client: GET https://127.0.0.1:2999/liveclientdata/allgamedata

use crate::lcu::matches::{
    evaluate_live_player_from_storage, queue_filter_for_queue_id, sync_and_score_live_player,
    LivePlayerScoredBundle, LiveRecentMatch, SgpTagCursor,
};
use crate::lcu::{auth_header, now_ms, GameflowPhase, LcuCredentials};
use crate::ocr::tactics::{BuildAdvisory, LiveTeamTactics};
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
    pub spell1_id: i32,
    pub spell2_id: i32,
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
    #[serde(default)]
    pub my_bans: Vec<i64>,
    #[serde(default)]
    pub their_bans: Vec<i64>,
    pub blue_team: Vec<LivePlayerCard>,
    pub red_team: Vec<LivePlayerCard>,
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
            my_bans: Vec::new(),
            their_bans: Vec::new(),
            blue_team: Vec::new(),
            red_team: Vec::new(),
            loading_players: false,
            updated_at_ms: now_ms(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveClientPlayerState {
    pub riot_id: String,
    pub game_name: String,
    pub tag_line: String,
    pub champion_name: String,
    pub team: String, // "ORDER" | "CHAOS"
    pub level: i32,
    pub is_dead: bool,
    pub respawn_timer: f64,
    pub kills: i32,
    pub deaths: i32,
    pub assists: i32,
    pub creep_score: i32,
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

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveClientSnapshot {
    pub connected: bool,
    pub game_time: f64,
    pub game_mode: String,
    pub active_riot_id: String,
    pub active_champion_name: String,
    pub active_champion_id: i64,
    pub active_level: i32,
    pub current_gold: f64,
    pub is_dead: bool,
    pub respawn_timer: f64,
    pub owned_item_ids: Vec<u32>,
    pub next_item_goal: Option<NextItemGoal>,
    pub tactics: Option<LiveTeamTactics>,
    pub build_advisories: Vec<BuildAdvisory>,
    pub picked_augments: Vec<u32>,
    pub current_round: u8,
    #[serde(default)]
    pub death_audit_count: u32,
    #[serde(default)]
    pub last_death_audit_time: f64,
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
        spell1_id: 0,
        spell2_id: 0,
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
    let spell1_id = v.get("spell1Id").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
    let spell2_id = v.get("spell2Id").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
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
    card.spell1_id = spell1_id;
    card.spell2_id = spell2_id;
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

    let mut my_bans: Vec<i64> = root
        .get("bans")
        .and_then(|b| b.get("myTeamBans"))
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_i64()).filter(|&id| id > 0).collect())
        .unwrap_or_default();
    let mut their_bans: Vec<i64> = root
        .get("bans")
        .and_then(|b| b.get("theirTeamBans"))
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_i64()).filter(|&id| id > 0).collect())
        .unwrap_or_default();

    // Also harvest completed ban actions in case bans arrays lag behind actions
    let my_cells: HashSet<i64> = my_cards.iter().map(|c| c.cell_id).collect();
    if let Some(action_groups) = root.get("actions").and_then(|v| v.as_array()) {
        for group in action_groups {
            if let Some(actions) = group.as_array() {
                for act in actions {
                    let kind = act.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    let completed = act.get("completed").and_then(|v| v.as_bool()).unwrap_or(false);
                    let cid = act.get("championId").and_then(|v| v.as_i64()).unwrap_or(0);
                    let actor = act.get("actorCellId").and_then(|v| v.as_i64()).unwrap_or(-1);
                    if kind.eq_ignore_ascii_case("ban") && completed && cid > 0 {
                        if my_cells.contains(&actor) {
                            if !my_bans.contains(&cid) {
                                my_bans.push(cid);
                            }
                        } else if !their_bans.contains(&cid) {
                            their_bans.push(cid);
                        }
                    }
                }
            }
        }
    }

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
        my_bans,
        their_bans,
        blue_team,
        red_team,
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
        my_bans: Vec::new(),
        their_bans: Vec::new(),
        blue_team,
        red_team,
        loading_players: false,
        updated_at_ms: now_ms(),
    }
}

/// Pure parser for Riot Live Client Data API (`https://127.0.0.1:2999/liveclientdata/allgamedata`).
pub fn parse_live_client_allgamedata(
    root: &Value,
    ddragon: &DDragonCatalog,
    fallback_champ_id: i64,
    hero_build: Option<&HexHeroBuildDetail>,
) -> LiveClientSnapshot {
    let active = root.get("activePlayer");
    let game_data = root.get("gameData");
    let all_players: &[Value] = root
        .get("allPlayers")
        .and_then(|v| v.as_array())
        .map(|v| v.as_slice())
        .unwrap_or(&[]);

    let active_riot_id = active
        .and_then(|a| a.get("riotId").and_then(|v| v.as_str()))
        .or_else(|| active.and_then(|a| a.get("summonerName").and_then(|v| v.as_str())))
        .unwrap_or("")
        .to_string();
    let active_game_name = active
        .and_then(|a| a.get("riotIdGameName").and_then(|v| v.as_str()))
        .unwrap_or("")
        .to_string();
    let current_gold = active
        .and_then(|a| a.get("currentGold").and_then(|v| v.as_f64()))
        .unwrap_or(0.0);
    let active_level = active
        .and_then(|a| a.get("level").and_then(|v| v.as_i64()))
        .unwrap_or(0) as i32;

    let mut players = Vec::with_capacity(all_players.len());
    let mut exact_me_idx: Option<usize> = None;
    let mut fallback_me_idx: Option<usize> = None;

    for p in all_players {
        let riot_id = p
            .get("riotId")
            .and_then(|v| v.as_str())
            .or_else(|| p.get("summonerName").and_then(|v| v.as_str()))
            .unwrap_or("")
            .to_string();
        let game_name = p
            .get("riotIdGameName")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| riot_id.split('#').next().unwrap_or("").to_string());
        let tag_line = p
            .get("riotIdTagLine")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let champion_name = p
            .get("championName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let team = p
            .get("team")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let level = p.get("level").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let dead = p.get("isDead").and_then(|v| v.as_bool()).unwrap_or(false);
        let respawn = p
            .get("respawnTimer")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let scores = p.get("scores");
        let kills = scores
            .and_then(|s| s.get("kills").and_then(|v| v.as_i64()))
            .unwrap_or(0) as i32;
        let deaths = scores
            .and_then(|s| s.get("deaths").and_then(|v| v.as_i64()))
            .unwrap_or(0) as i32;
        let assists = scores
            .and_then(|s| s.get("assists").and_then(|v| v.as_i64()))
            .unwrap_or(0) as i32;
        let creep_score = scores
            .and_then(|s| s.get("creepScore").and_then(|v| v.as_i64()))
            .unwrap_or(0) as i32;
        let item_ids: Vec<u32> = p
            .get("items")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|it| it.get("itemID").and_then(|id| id.as_u64()).map(|id| id as u32))
                    .filter(|&id| id > 0)
                    .collect()
            })
            .unwrap_or_default();

        let idx = players.len();
        if exact_me_idx.is_none()
            && !active_riot_id.is_empty()
            && riot_id.eq_ignore_ascii_case(&active_riot_id)
        {
            exact_me_idx = Some(idx);
        } else if fallback_me_idx.is_none()
            && !active_game_name.is_empty()
            && game_name.eq_ignore_ascii_case(&active_game_name)
        {
            fallback_me_idx = Some(idx);
        }

        players.push(LiveClientPlayerState {
            riot_id,
            game_name,
            tag_line,
            champion_name,
            team,
            level,
            is_dead: dead,
            respawn_timer: respawn,
            kills,
            deaths,
            assists,
            creep_score,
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

    let next_item_goal =
        compute_next_item_goal(current_gold, &owned_item_ids, hero_build, &[], ddragon);

    LiveClientSnapshot {
        connected: true,
        game_time: game_data
            .and_then(|g| g.get("gameTime").and_then(|v| v.as_f64()))
            .unwrap_or(0.0),
        game_mode: game_data
            .and_then(|g| g.get("gameMode").and_then(|v| v.as_str()))
            .unwrap_or("")
            .to_string(),
        active_riot_id,
        active_champion_name,
        active_champion_id: resolved_champ_id,
        active_level,
        current_gold,
        is_dead,
        respawn_timer,
        owned_item_ids,
        next_item_goal,
        tactics: None,
        build_advisories: Vec::new(),
        picked_augments: Vec::new(),
        current_round: 1,
        death_audit_count: 0,
        last_death_audit_time: 0.0,
        players,
        updated_at_ms: now_ms(),
    }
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
    if let Some(first) = build.first_items.first() {
        candidates.extend(first.item_ids.iter().copied());
    }
    if let Some(core) = build.core.first() {
        candidates.extend(core.item_ids.iter().copied());
    }
    // Late-game situational pool (skip boots & cheap starters from 6-item itemover_rec rows)
    for row in &build.situational {
        for &iid in &row.item_ids {
            let is_boot_or_cheap = ddragon
                .get_item(iid)
                .map(|m| m.tags.iter().any(|t| t == "Boots") || (m.gold_total > 0 && m.gold_total < 1800))
                .unwrap_or(false);
            if !is_boot_or_cheap {
                candidates.push(iid);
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

    hydrate_missing_summoner_names(lcu_http, creds, &mut snap.blue_team).await;
    hydrate_missing_summoner_names(lcu_http, creds, &mut snap.red_team).await;
    Some(snap)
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
    snap.loading_players = snap
        .blue_team
        .iter()
        .chain(snap.red_team.iter())
        .any(|c| c.is_loading);
    snap.updated_at_ms = now_ms();
}

/// Phase 2 (throttled background): Sync up to 1 page per player from SGP/LCU (concurrency 3) & recompute premades.
#[allow(clippy::too_many_arguments)]
pub async fn enrich_snapshot_network(
    snap: &mut LiveGameSnapshot,
    lcu_http: &Client,
    sgp_http: &Client,
    sgp_cursors: &RwLock<HashMap<(String, String), SgpTagCursor>>,
    creds: Option<&LcuCredentials>,
    storage: &MatchStorage,
    catalog: &DDragonCatalog,
    hex_data: &HexDataSnapshot,
    force_refresh: bool,
) {
    let sgp_ctx = match creds {
        Some(c) => crate::lcu::matches::fetch_sgp_context(lcu_http, c).await,
        None => None,
    };
    let sgp_ref = sgp_ctx
        .as_ref()
        .map(|(host, tok, _)| (*host, tok.as_str()));

    let qf = snap.queue_filter.clone();
    let puuids: Vec<String> = snap
        .blue_team
        .iter()
        .chain(snap.red_team.iter())
        .filter(|c| !c.puuid.is_empty())
        .map(|c| c.puuid.clone())
        .collect();

    let mut bundles: HashMap<String, LivePlayerScoredBundle> = HashMap::new();
    // Bounded chunks of 3 concurrent requests to stay polite to SGP/LCU rate limits
    for chunk in puuids.chunks(3) {
        let futs = chunk.iter().map(|puuid| {
            let p = puuid.clone();
            let q = qf.clone();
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

    for card in snap.blue_team.iter_mut().chain(snap.red_team.iter_mut()) {
        card.premade_group = None;
        if let Some(b) = bundles.remove(&card.puuid) {
            apply_bundle(card, b, false);
        } else {
            card.is_loading = false;
        }
    }

    let next_gid = assign_premade_groups(&mut snap.blue_team, &mate_maps, 1);
    assign_premade_groups(&mut snap.red_team, &mate_maps, next_gid);
    snap.loading_players = false;
    snap.updated_at_ms = now_ms();
}

pub async fn poll_live_client_data(
    live_http: &Client,
    ddragon: &DDragonCatalog,
    fallback_champ_id: i64,
    hero_build: Option<&HexHeroBuildDetail>,
) -> Option<LiveClientSnapshot> {
    let resp = live_http.get(LIVE_CLIENT_URL).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().await.ok()?;
    Some(parse_live_client_allgamedata(
        &val,
        ddragon,
        fallback_champ_id,
        hero_build,
    ))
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

        let snap = parse_live_client_allgamedata(&raw, &ddragon, 223, Some(&build));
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
}
