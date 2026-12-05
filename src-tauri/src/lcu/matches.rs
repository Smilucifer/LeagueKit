//! M1 Dual-Channel Match History Engine (Tencent/Riot SGP Primary + LCU Fallback)
//! with SQLite incremental caching, Scoring Engine v2 integration, and rate-limited Haidou MMR anchor estimation.

use crate::lcu::{auth_header, now_ms, LcuCredentials, SummonerBrief};
use crate::scoring::{
    aggregate_player_score, compute_player_fun_tags, score_match_for_queue, AggregatedPlayerEval,
    DataSourceKind, ParticipantMatchStats, PlayerFunTag, SingleMatchScore,
};
use crate::sources::ddragon::DDragonCatalog;
use crate::sources::hex101::HexDataSnapshot;
use crate::storage::{MatchStorage, NormalizedMatch, NormalizedParticipant, RankedCacheEntry};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

const RANKED_CACHE_TTL_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const MAX_UNCACHED_RANKED_LOOKUPS_PER_SYNC: usize = 12;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoredParticipant {
    #[serde(flatten)]
    pub participant: NormalizedParticipant,
    pub score: Option<SingleMatchScore>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueRankBrief {
    pub tier: String,
    pub tier_zh: String,
    pub division: String,
    pub lp: i32,
    pub wins: u32,
    pub losses: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerRankedSummary {
    pub solo: Option<QueueRankBrief>,
    pub flex: Option<QueueRankBrief>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoredMatchItem {
    pub game_id: i64,
    pub platform_match_id: String,
    pub queue_id: i64,
    pub game_creation_ms: i64,
    pub game_duration_sec: u32,
    pub game_mode: String,
    pub is_remake: bool,
    pub data_source: DataSourceKind,
    pub me: ScoredParticipant,
    pub participants: Vec<ScoredParticipant>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HaidouMmrEstimate {
    pub available: bool,
    pub estimated_score: Option<i32>,
    pub confidence_half_width: Option<i32>,
    pub tier_label: Option<String>,
    pub valid_kiwi_games: usize,
    pub total_coplayers: usize,
    pub ranked_anchors: usize,
    pub coverage_pct: f64,
    pub pending_lookups: usize,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChampionUsageStat {
    pub champion_id: i64,
    pub games: usize,
    pub wins: usize,
    pub losses: usize,
    pub avg_kills: f64,
    pub avg_deaths: f64,
    pub avg_assists: f64,
    pub avg_score: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentTeammateStat {
    pub puuid: String,
    pub game_name: String,
    pub tag_line: String,
    pub games: usize,
    pub wins: usize,
    pub losses: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentProfileStats {
    pub sample_games: usize,
    pub wins: usize,
    pub losses: usize,
    pub avg_kills: f64,
    pub avg_deaths: f64,
    pub avg_assists: f64,
    pub kda_ratio: f64,
    pub avg_kp_pct: f64,
    pub avg_dmg_share_pct: f64,
    pub avg_tank_share_pct: f64,
    pub avg_gold_share_pct: f64,
    pub avg_cs_per_min: f64,
    pub avg_vision_per_min: f64,
    pub blue_wins: usize,
    pub blue_losses: usize,
    pub red_wins: usize,
    pub red_losses: usize,
    pub top_champions: Vec<ChampionUsageStat>,
    pub recent_teammates: Vec<RecentTeammateStat>,
    pub fun_tags: Vec<PlayerFunTag>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerMatchOverview {
    pub puuid: String,
    pub queue_filter: String,
    pub channel_used: String,
    pub channel_notice: Option<String>,
    pub synced_new_matches: usize,
    pub total_stored_in_queue: usize,
    pub can_load_more: bool,
    pub recent_wins: usize,
    pub recent_losses: usize,
    pub profile_stats: RecentProfileStats,
    pub evaluation: AggregatedPlayerEval,
    pub ranked_summary: Option<PlayerRankedSummary>,
    pub haidou_mmr: Option<HaidouMmrEstimate>,
    pub player_note: Option<String>,
    pub matches: Vec<ScoredMatchItem>,
}

pub fn queue_ids_for_filter(filter: &str) -> Vec<i64> {
    match filter {
        "kiwi" => vec![2400, 3270],
        "ranked" => vec![420, 440],
        "aram" => vec![450],
        _ => Vec::new(),
    }
}

pub fn sgp_tags_for_filter(filter: &str) -> Vec<(Option<i64>, Option<&'static str>)> {
    match filter {
        "kiwi" => vec![(Some(2400), Some("q_2400")), (Some(3270), Some("q_3270"))],
        "ranked" => vec![(Some(420), Some("q_420")), (Some(440), Some("q_440"))],
        "aram" => vec![(Some(450), Some("q_450"))],
        _ => vec![(None, None)],
    }
}

/// Resolve SGP Match History base URL from LCU region + crash-reporting environment (e.g. TENCENT + HN1).
pub fn resolve_sgp_match_history_host(
    region: &str,
    environment: Option<&str>,
) -> Option<&'static str> {
    let reg = region.trim().to_ascii_uppercase();
    let env = environment.unwrap_or("").trim().to_ascii_uppercase();
    let key = if reg == "TENCENT" && !env.is_empty() {
        format!("TENCENT_{env}")
    } else {
        reg
    };

    match key.as_str() {
        "TENCENT_HN1" => Some("https://hn1-k8s-sgp.lol.qq.com:21019"),
        "TENCENT_HN10" => Some("https://hn10-k8s-sgp.lol.qq.com:21019"),
        "TENCENT_TJ100" => Some("https://tj100-sgp.lol.qq.com:21019"),
        "TENCENT_TJ101" => Some("https://tj101-sgp.lol.qq.com:21019"),
        "TENCENT_NJ100" => Some("https://nj100-sgp.lol.qq.com:21019"),
        "TENCENT_GZ100" => Some("https://gz100-sgp.lol.qq.com:21019"),
        "TENCENT_CQ100" => Some("https://cq100-sgp.lol.qq.com:21019"),
        "TENCENT_BGP2" => Some("https://bgp2-k8s-sgp.lol.qq.com:21019"),
        "TENCENT_PBE" => Some("https://pbe-sgp.lol.qq.com:21019"),
        "TENCENT_PREPBE" => Some("https://prepbe-sgp.lol.qq.com:21019"),
        "TW2" | "SG2" | "PH2" | "VN2" | "OC1" => Some("https://apse1-red.pp.sgp.pvp.net"),
        "EUW" | "EUW1" | "EUN1" | "RU" | "TR1" => Some("https://euc1-red.pp.sgp.pvp.net"),
        "JP" | "JP1" | "KR" => Some("https://apne1-red.pp.sgp.pvp.net"),
        "NA1" | "BR1" | "LA1" | "LA2" | "PBE" | "PBE1" => Some("https://usw2-red.pp.sgp.pvp.net"),
        _ => None,
    }
}

#[derive(Deserialize)]
struct RawCrashEnv {
    environment: Option<String>,
}

#[derive(Deserialize)]
struct RawRegionLocale {
    region: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawEntitlements {
    access_token: Option<String>,
}

pub(crate) async fn fetch_sgp_context(
    lcu_http: &Client,
    creds: &LcuCredentials,
) -> Option<(&'static str, String, String)> {
    let base = format!("https://127.0.0.1:{}", creds.port);
    let auth = auth_header(&creds.token);

    let (ent_res, reg_res, env_res) = tokio::join!(
        lcu_http
            .get(format!("{base}/entitlements/v1/token"))
            .header("Authorization", &auth)
            .send(),
        lcu_http
            .get(format!("{base}/riotclient/region-locale"))
            .header("Authorization", &auth)
            .send(),
        lcu_http
            .get(format!("{base}/riotclient/v1/crash-reporting/environment"))
            .header("Authorization", &auth)
            .send(),
    );

    let token = ent_res
        .ok()
        .filter(|r| r.status().is_success())?
        .json::<RawEntitlements>()
        .await
        .ok()?
        .access_token
        .filter(|t| !t.is_empty())?;

    let region = reg_res
        .ok()
        .filter(|r| r.status().is_success())?
        .json::<RawRegionLocale>()
        .await
        .ok()?
        .region
        .unwrap_or_default();

    let environment = match env_res {
        Ok(r) if r.status().is_success() => r
            .json::<RawCrashEnv>()
            .await
            .ok()
            .and_then(|e| e.environment),
        _ => None,
    };

    let host = resolve_sgp_match_history_host(&region, environment.as_deref())?;
    let platform_id = environment
        .filter(|e| !e.trim().is_empty())
        .unwrap_or(region);
    Some((host, token, platform_id.to_ascii_uppercase()))
}

fn val_i64(v: &Value, key: &str) -> i64 {
    v.get(key).and_then(|x| x.as_i64()).unwrap_or(0)
}

fn val_u32(v: &Value, key: &str) -> u32 {
    v.get(key)
        .and_then(|x| x.as_u64())
        .map(|n| n as u32)
        .unwrap_or(0)
}

fn val_f64(v: &Value, key: &str) -> f64 {
    v.get(key)
        .and_then(|x| x.as_f64().or_else(|| x.as_i64().map(|i| i as f64)))
        .unwrap_or(0.0)
}

fn val_opt_f64(v: &Value, key: &str) -> Option<f64> {
    v.get(key)
        .and_then(|x| x.as_f64().or_else(|| x.as_i64().map(|i| i as f64)))
}

fn val_str(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

/// Parse Tencent/Riot SGP /match-history-query/v1/products/lol/player/{puuid}/SUMMARY payload.
pub fn parse_sgp_match_history(root: &Value) -> Vec<NormalizedMatch> {
    let Some(games) = root.get("games").and_then(|g| g.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(games.len());
    for g in games {
        let Some(json) = g.get("json") else {
            continue;
        };
        let game_id = val_i64(json, "gameId");
        if game_id <= 0 {
            continue;
        }
        let platform_match_id = g
            .get("metadata")
            .map(|m| val_str(m, "match_id"))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                let pid = val_str(json, "platformId");
                if pid.is_empty() { String::new() } else { format!("{pid}_{game_id}") }
            });
        let queue_id = val_i64(json, "queueId");
        let game_creation_ms = val_i64(json, "gameCreation");
        let game_duration_sec = val_u32(json, "gameDuration");
        let game_mode = val_str(json, "gameMode");

        let Some(raw_parts) = json.get("participants").and_then(|p| p.as_array()) else {
            continue;
        };
        let mut participants = Vec::with_capacity(raw_parts.len());
        for p in raw_parts {
            let puuid = val_str(p, "puuid");
            let mut game_name = val_str(p, "riotIdGameName");
            if game_name.is_empty() {
                game_name = val_str(p, "summonerName");
            }
            if game_name.is_empty() {
                game_name = "未知玩家".to_string();
            }
            let tag_line = val_str(p, "riotIdTagline");
            let items = [
                val_u32(p, "item0"),
                val_u32(p, "item1"),
                val_u32(p, "item2"),
                val_u32(p, "item3"),
                val_u32(p, "item4"),
                val_u32(p, "item5"),
                val_u32(p, "item6"),
            ];
            let mut augments = Vec::new();
            for aug_key in [
                "playerAugment1",
                "playerAugment2",
                "playerAugment3",
                "playerAugment4",
                "playerAugment5",
                "playerAugment6",
            ] {
                let id = val_u32(p, aug_key);
                if id > 0 {
                    augments.push(id);
                }
            }
            let immob = p
                .get("challenges")
                .and_then(|c| val_opt_f64(c, "enemyChampionImmobilizations"));
            let heals_ally = val_opt_f64(p, "totalHealsOnTeammates");
            let shield_ally = val_opt_f64(p, "totalDamageShieldedOnTeammates");

            participants.push(NormalizedParticipant {
                puuid,
                game_name,
                tag_line,
                champion_id: val_i64(p, "championId"),
                team_id: val_u32(p, "teamId"),
                win: p.get("win").and_then(|b| b.as_bool()).unwrap_or(false),
                kills: val_u32(p, "kills"),
                deaths: val_u32(p, "deaths"),
                assists: val_u32(p, "assists"),
                champ_level: val_u32(p, "champLevel"),
                damage_to_champions: val_f64(p, "totalDamageDealtToChampions"),
                damage_taken: val_f64(p, "totalDamageTaken"),
                damage_self_mitigated: val_f64(p, "damageSelfMitigated"),
                damage_to_turrets: val_f64(p, "damageDealtToTurrets"),
                time_ccing_others: val_f64(p, "timeCCingOthers"),
                enemy_champion_immobilizations: immob,
                heals_on_teammates: heals_ally,
                shielded_on_teammates: shield_ally,
                gold_earned: val_f64(p, "goldEarned"),
                gold_spent: val_f64(p, "goldSpent"),
                total_time_spent_dead_sec: val_f64(p, "totalTimeSpentDead"),
                spell1_id: val_u32(p, "spell1Id").max(val_u32(p, "summoner1Id")),
                spell2_id: val_u32(p, "spell2Id").max(val_u32(p, "summoner2Id")),
                items,
                augments,
                cs: val_u32(p, "totalMinionsKilled") + val_u32(p, "neutralMinionsKilled"),
                vision_score: val_f64(p, "visionScore"),
                damage_to_objectives: val_f64(p, "damageDealtToObjectives"),
                team_position: val_str(p, "teamPosition"),
                penta_kills: val_u32(p, "pentaKills"),
                quadra_kills: val_u32(p, "quadraKills"),
                first_blood_kill: p
                    .get("firstBloodKill")
                    .and_then(|b| b.as_bool())
                    .unwrap_or(false),
                double_kills: val_u32(p, "doubleKills"),
                triple_kills: val_u32(p, "tripleKills"),
                total_heal: val_f64(p, "totalHeal"),
                magic_damage_to_champions: val_f64(p, "magicDamageDealtToChampions"),
                physical_damage_to_champions: val_f64(p, "physicalDamageDealtToChampions"),
                true_damage_to_champions: val_f64(p, "trueDamageDealtToChampions"),
                solo_kills: p.get("challenges").map(|c| val_u32(c, "soloKills")).unwrap_or(0),
                knock_enemy_into_team_and_kill: p
                    .get("challenges")
                    .map(|c| val_u32(c, "knockEnemyIntoTeamAndKill"))
                    .unwrap_or(0),
                kills_near_enemy_turret: p
                    .get("challenges")
                    .map(|c| val_u32(c, "killsNearEnemyTurret"))
                    .unwrap_or(0),
                kills_under_own_turret: p
                    .get("challenges")
                    .map(|c| val_u32(c, "killsUnderOwnTurret"))
                    .unwrap_or(0),
            });
        }

        if !participants.is_empty() {
            out.push(NormalizedMatch {
                game_id,
                platform_match_id,
                queue_id,
                game_creation_ms,
                game_duration_sec,
                game_mode,
                data_source: DataSourceKind::SgpFull,
                participants,
            });
        }
    }
    out
}

/// Parse LCU /lol-match-history/v1/games/{gameId} detail payload.
/// Strictly uses each participant's stats.win (never teams[].win, which has a dual-true bug in ARAM/KIWI).
pub fn parse_lcu_game_detail(root: &Value) -> Option<NormalizedMatch> {
    let game_id = val_i64(root, "gameId");
    if game_id <= 0 {
        return None;
    }
    let queue_id = val_i64(root, "queueId");
    let game_creation_ms = val_i64(root, "gameCreation");
    let game_duration_sec = val_u32(root, "gameDuration");
    let game_mode = val_str(root, "gameMode");

    let mut id_map: HashMap<i64, (String, String, String)> = HashMap::new();
    if let Some(identities) = root.get("participantIdentities").and_then(|v| v.as_array()) {
        for item in identities {
            let pid = val_i64(item, "participantId");
            if let Some(player) = item.get("player") {
                let puuid = val_str(player, "puuid");
                let mut gname = val_str(player, "gameName");
                if gname.is_empty() {
                    gname = val_str(player, "summonerName");
                }
                if gname.is_empty() {
                    gname = "未知玩家".to_string();
                }
                let tag = val_str(player, "tagLine");
                id_map.insert(pid, (puuid, gname, tag));
            }
        }
    }

    let raw_parts = root.get("participants").and_then(|p| p.as_array())?;
    let mut participants = Vec::with_capacity(raw_parts.len());
    for p in raw_parts {
        let pid = val_i64(p, "participantId");
        let (puuid, game_name, tag_line) = id_map
            .get(&pid)
            .cloned()
            .unwrap_or_else(|| (String::new(), "未知玩家".to_string(), String::new()));
        let stats = p.get("stats").unwrap_or(&Value::Null);

        let items = [
            val_u32(stats, "item0"),
            val_u32(stats, "item1"),
            val_u32(stats, "item2"),
            val_u32(stats, "item3"),
            val_u32(stats, "item4"),
            val_u32(stats, "item5"),
            val_u32(stats, "item6"),
        ];
        let mut augments = Vec::new();
        for aug_key in [
            "playerAugment1",
            "playerAugment2",
            "playerAugment3",
            "playerAugment4",
            "playerAugment5",
            "playerAugment6",
        ] {
            let id = val_u32(stats, aug_key);
            if id > 0 {
                augments.push(id);
            }
        }

        participants.push(NormalizedParticipant {
            puuid,
            game_name,
            tag_line,
            champion_id: val_i64(p, "championId"),
            team_id: val_u32(p, "teamId"),
            // Always derive win from participant stats.win, never teams[].win
            win: stats.get("win").and_then(|b| b.as_bool()).unwrap_or(false),
            kills: val_u32(stats, "kills"),
            deaths: val_u32(stats, "deaths"),
            assists: val_u32(stats, "assists"),
            champ_level: val_u32(stats, "champLevel"),
            damage_to_champions: val_f64(stats, "totalDamageDealtToChampions"),
            damage_taken: val_f64(stats, "totalDamageTaken"),
            damage_self_mitigated: val_f64(stats, "damageSelfMitigated"),
            damage_to_turrets: val_f64(stats, "damageDealtToTurrets"),
            time_ccing_others: val_f64(stats, "timeCCingOthers"),
            // LCU lacks teammate heal/shield & immobilizations -> None triggers masked renormalization
            enemy_champion_immobilizations: None,
            heals_on_teammates: None,
            shielded_on_teammates: None,
            gold_earned: val_f64(stats, "goldEarned"),
            gold_spent: val_f64(stats, "goldSpent"),
            total_time_spent_dead_sec: val_f64(stats, "totalTimeSpentDead"),
            spell1_id: val_u32(p, "spell1Id"),
            spell2_id: val_u32(p, "spell2Id"),
            items,
            augments,
            cs: val_u32(stats, "totalMinionsKilled") + val_u32(stats, "neutralMinionsKilled"),
            vision_score: val_f64(stats, "visionScore"),
            damage_to_objectives: val_f64(stats, "damageDealtToObjectives"),
            team_position: p
                .get("timeline")
                .and_then(|t| t.get("lane").and_then(|l| l.as_str()))
                .unwrap_or("")
                .to_string(),
            penta_kills: val_u32(stats, "pentaKills"),
            quadra_kills: val_u32(stats, "quadraKills"),
            first_blood_kill: stats
                .get("firstBloodKill")
                .and_then(|b| b.as_bool())
                .unwrap_or(false),
            double_kills: val_u32(stats, "doubleKills"),
            triple_kills: val_u32(stats, "tripleKills"),
            total_heal: val_f64(stats, "totalHeal"),
            magic_damage_to_champions: val_f64(stats, "magicDamageDealtToChampions"),
            physical_damage_to_champions: val_f64(stats, "physicalDamageDealtToChampions"),
            true_damage_to_champions: val_f64(stats, "trueDamageDealtToChampions"),
            solo_kills: 0,
            knock_enemy_into_team_and_kill: 0,
            kills_near_enemy_turret: 0,
            kills_under_own_turret: 0,
        });
    }

    if participants.is_empty() {
        return None;
    }

    Some(NormalizedMatch {
        game_id,
        platform_match_id: String::new(),
        queue_id,
        game_creation_ms,
        game_duration_sec,
        game_mode,
        data_source: DataSourceKind::LcuDetailFallback,
        participants,
    })
}

struct SgpFetchOptions {
    start_index: usize,
    max_pages: usize,
    stop_on_known_page: bool,
}

async fn fetch_via_sgp(
    sgp_host: &str,
    bearer_token: &str,
    storage: &MatchStorage,
    puuid: &str,
    queue_filter: &str,
    opts: SgpFetchOptions,
) -> Result<(Vec<NormalizedMatch>, bool), String> {
    let SgpFetchOptions { start_index, max_pages, stop_on_known_page } = opts;
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .no_proxy()
        .build()
        .map_err(|e| e.to_string())?;

    let mut collected = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut hit_full_page = false;

    const SGP_PAGE_SIZE: usize = 40;
    for (qid_opt, tag) in sgp_tags_for_filter(queue_filter) {
        // For multi-tag queues (e.g. kiwi = q_2400 + q_3270), compute exact per-queue offset when continuing
        let tag_base_offset = if start_index > 0 {
            match qid_opt {
                Some(qid) => storage.count_player_matches(puuid, &[qid]),
                None => start_index,
            }
        } else {
            0
        };
        for page in 0..max_pages.max(1) {
            let offset = tag_base_offset + page * SGP_PAGE_SIZE;
            let mut url = format!(
                "{sgp_host}/match-history-query/v1/products/lol/player/{puuid}/SUMMARY?startIndex={offset}&count={SGP_PAGE_SIZE}"
            );
            if let Some(t) = tag {
                url.push_str("&tag=");
                url.push_str(t);
            }

            let resp = client
                .get(&url)
                .header("Authorization", format!("Bearer {bearer_token}"))
                .send()
                .await
                .map_err(|e| format!("SGP request error: {e}"))?;

            if !resp.status().is_success() {
                if !collected.is_empty() {
                    break;
                }
                return Err(format!("SGP HTTP {}", resp.status()));
            }

            let val: Value = resp
                .json()
                .await
                .map_err(|e| format!("SGP JSON parse error: {e}"))?;
            let page_games = parse_sgp_match_history(&val);
            let page_len = page_games.len();
            if page_len >= SGP_PAGE_SIZE {
                hit_full_page = true;
            }

            let mut all_known_sgp = page_len > 0;
            for m in page_games {
                if storage.existing_source(m.game_id) != Some(DataSourceKind::SgpFull) {
                    all_known_sgp = false;
                }
                if seen_ids.insert(m.game_id) {
                    collected.push(m);
                }
            }

            if page_len < SGP_PAGE_SIZE || (stop_on_known_page && all_known_sgp && page > 0) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
    }

    Ok((collected, hit_full_page))
}

async fn fetch_via_lcu_fallback(
    lcu_http: &Client,
    creds: &LcuCredentials,
    storage: &MatchStorage,
    puuid: &str,
) -> Result<Vec<NormalizedMatch>, String> {
    let base = format!("https://127.0.0.1:{}", creds.port);
    let auth = auth_header(&creds.token);

    let list_url = format!(
        "{base}/lol-match-history/v1/products/lol/{puuid}/matches?begIndex=0&endIndex=19"
    );
    let resp = lcu_http
        .get(&list_url)
        .header("Authorization", &auth)
        .send()
        .await
        .map_err(|e| format!("LCU match list error: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("LCU match list HTTP {}", resp.status()));
    }
    let root: Value = resp
        .json()
        .await
        .map_err(|e| format!("LCU match list JSON error: {e}"))?;

    let game_ids: Vec<i64> = root
        .get("games")
        .and_then(|g| g.get("games"))
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .map(|item| val_i64(item, "gameId"))
                .filter(|&id| id > 0 && storage.existing_source(id).is_none())
                .collect()
        })
        .unwrap_or_default();

    // Fetch missing game details in bounded batches of 3 to avoid LCU 429 rate-limiting
    let mut fetched = Vec::new();
    for chunk in game_ids.chunks(3) {
        let mut futs = Vec::with_capacity(chunk.len());
        for &gid in chunk {
            let url = format!("{base}/lol-match-history/v1/games/{gid}");
            let auth_c = auth.clone();
            futs.push(async move {
                let r = lcu_http
                    .get(&url)
                    .header("Authorization", &auth_c)
                    .send()
                    .await
                    .ok()?;
                if !r.status().is_success() {
                    return None;
                }
                let val: Value = r.json().await.ok()?;
                parse_lcu_game_detail(&val)
            });
        }
        let batch = futures_util::future::join_all(futs).await;
        for m in batch.into_iter().flatten() {
            fetched.push(m);
        }
    }

    Ok(fetched)
}

fn score_match(
    m: &NormalizedMatch,
    target_puuid: &str,
    catalog: &DDragonCatalog,
) -> Option<ScoredMatchItem> {
    let stats_list: Vec<ParticipantMatchStats> = m
        .participants
        .iter()
        .map(|p| ParticipantMatchStats {
            puuid: p.puuid.clone(),
            team_id: p.team_id,
            win: p.win,
            game_duration_sec: m.game_duration_sec,
            kills: p.kills,
            deaths: p.deaths,
            assists: p.assists,
            damage_to_champions: p.damage_to_champions,
            damage_taken: p.damage_taken,
            damage_self_mitigated: p.damage_self_mitigated,
            damage_to_turrets: p.damage_to_turrets,
            time_ccing_others: p.time_ccing_others,
            enemy_champion_immobilizations: p.enemy_champion_immobilizations,
            heals_on_teammates: p.heals_on_teammates,
            shielded_on_teammates: p.shielded_on_teammates,
            gold_earned: p.gold_earned,
            gold_spent: p.gold_spent,
            total_time_spent_dead_sec: p.total_time_spent_dead_sec,
            spell1_id: p.spell1_id,
            spell2_id: p.spell2_id,
            role_blend: catalog.infer_role_blend(p.champion_id, &p.items),
            data_source: m.data_source,
            cs: p.cs,
            vision_score: p.vision_score,
            damage_to_objectives: p.damage_to_objectives,
            team_position: p.team_position.clone(),
        })
        .collect();

    let mut scored_participants = Vec::with_capacity(m.participants.len());
    let mut me: Option<ScoredParticipant> = None;

    for (p, st) in m.participants.iter().zip(stats_list.iter()) {
        let sc = score_match_for_queue(m.queue_id, st, &stats_list);
        let sp = ScoredParticipant {
            participant: p.clone(),
            score: sc,
        };
        if p.puuid == target_puuid {
            me = Some(sp.clone());
        }
        scored_participants.push(sp);
    }

    let me = me?;
    Some(ScoredMatchItem {
        game_id: m.game_id,
        platform_match_id: m.platform_match_id.clone(),
        queue_id: m.queue_id,
        game_creation_ms: m.game_creation_ms,
        game_duration_sec: m.game_duration_sec,
        game_mode: m.game_mode.clone(),
        is_remake: m.game_duration_sec < 300,
        data_source: m.data_source,
        me,
        participants: scored_participants,
    })
}

pub fn ranked_tier_to_numeric(tier: &str, division: &str, lp: i32) -> Option<f64> {
    let base: f64 = match tier.to_ascii_uppercase().as_str() {
        "IRON" => 400.0,
        "BRONZE" => 800.0,
        "SILVER" => 1200.0,
        "GOLD" => 1600.0,
        "PLATINUM" => 2000.0,
        "EMERALD" => 2400.0,
        "DIAMOND" => 2800.0,
        "MASTER" => return Some(3200.0 + (lp.clamp(0, 600) as f64) * 0.5),
        "GRANDMASTER" => return Some(3450.0 + (lp.clamp(0, 800) as f64) * 0.4),
        "CHALLENGER" => return Some(3700.0 + (lp.clamp(0, 1200) as f64) * 0.35),
        _ => return None,
    };
    let div_offset: f64 = match division.to_ascii_uppercase().as_str() {
        "IV" => 0.0,
        "III" => 100.0,
        "II" => 200.0,
        "I" => 300.0,
        _ => 150.0,
    };
    Some(base + div_offset + (lp.clamp(0, 100) as f64))
}

pub fn numeric_to_tier_label(score: f64) -> String {
    if score >= 3650.0 {
        return "最强王者".to_string();
    }
    if score >= 3400.0 {
        return "傲世宗师".to_string();
    }
    if score >= 3200.0 {
        return "超凡大师".to_string();
    }
    let tiers = [
        (2800.0, "璀璨钻石"),
        (2400.0, "流光翡翠"),
        (2000.0, "华贵铂金"),
        (1600.0, "荣耀黄金"),
        (1200.0, "不屈白银"),
        (800.0, "英勇黄铜"),
        (400.0, "坚韧黑铁"),
    ];
    for (floor, name) in tiers {
        if score >= floor {
            let offset = score - floor;
            let div = if offset >= 300.0 {
                "I"
            } else if offset >= 200.0 {
                "II"
            } else if offset >= 100.0 {
                "III"
            } else {
                "IV"
            };
            return format!("{name} {div}");
        }
    }
    "坚韧黑铁 IV".to_string()
}

async fn fetch_friend_puuids(lcu_http: &Client, creds: &LcuCredentials) -> HashSet<String> {
    let url = format!("https://127.0.0.1:{}/lol-chat/v1/friends", creds.port);
    let auth = auth_header(&creds.token);
    let Ok(resp) = lcu_http.get(&url).header("Authorization", &auth).send().await else {
        return HashSet::new();
    };
    if !resp.status().is_success() {
        return HashSet::new();
    }
    let Ok(val) = resp.json::<Value>().await else {
        return HashSet::new();
    };
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|f| f.get("puuid").and_then(|p| p.as_str()).map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

fn tier_to_zh(tier: &str) -> String {
    match tier.to_ascii_uppercase().as_str() {
        "CHALLENGER" => "最强王者",
        "GRANDMASTER" => "傲世宗师",
        "MASTER" => "超凡大师",
        "DIAMOND" => "璀璨钻石",
        "EMERALD" => "流光翡翠",
        "PLATINUM" => "华贵铂金",
        "GOLD" => "荣耀黄金",
        "SILVER" => "不屈白银",
        "BRONZE" => "英勇黄铜",
        "IRON" => "坚韧黑铁",
        _ => "未定级",
    }
    .to_string()
}

async fn fetch_player_ranked_summary(
    lcu_http: &Client,
    creds: &LcuCredentials,
    puuid: &str,
) -> Option<PlayerRankedSummary> {
    let url = format!(
        "https://127.0.0.1:{}/lol-ranked/v1/ranked-stats/{puuid}",
        creds.port
    );
    let auth = auth_header(&creds.token);
    let resp = lcu_http
        .get(&url)
        .header("Authorization", &auth)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let root: Value = resp.json().await.ok()?;
    let queues = root.get("queues").and_then(|q| q.as_array())?;
    let mut summary = PlayerRankedSummary::default();
    for q in queues {
        let qtype = val_str(q, "queueType");
        let tier = val_str(q, "tier");
        if tier.is_empty() || tier.eq_ignore_ascii_case("NONE") || tier.eq_ignore_ascii_case("UNRANKED") {
            continue;
        }
        let division = val_str(q, "division");
        let lp = val_i64(q, "leaguePoints") as i32;
        let wins = val_u32(q, "wins");
        let losses = val_u32(q, "losses");
        let div_clean = if matches!(tier.to_ascii_uppercase().as_str(), "MASTER" | "GRANDMASTER" | "CHALLENGER") {
            String::new()
        } else {
            division
        };
        let brief = QueueRankBrief {
            tier_zh: tier_to_zh(&tier),
            tier,
            division: div_clean,
            lp,
            wins,
            losses,
        };
        if qtype == "RANKED_SOLO_5x5" {
            summary.solo = Some(brief);
        } else if qtype == "RANKED_FLEX_SR" {
            summary.flex = Some(brief);
        }
    }
    Some(summary)
}

async fn fetch_and_cache_ranked_tier(
    lcu_http: &Client,
    creds: &LcuCredentials,
    storage: &MatchStorage,
    puuid: &str,
) -> Option<RankedCacheEntry> {
    let now = now_ms() as i64;
    let url = format!(
        "https://127.0.0.1:{}/lol-ranked/v1/ranked-stats/{puuid}",
        creds.port
    );
    let auth = auth_header(&creds.token);
    let resp = lcu_http
        .get(&url)
        .header("Authorization", &auth)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let root: Value = resp.json().await.ok()?;
    let queues = root.get("queues").and_then(|q| q.as_array())?;

    let mut solo: Option<(String, String, i32, f64)> = None;
    let mut flex: Option<(String, String, i32, f64)> = None;

    for q in queues {
        let qtype = val_str(q, "queueType");
        let tier = val_str(q, "tier");
        let division = val_str(q, "division");
        let lp = val_i64(q, "leaguePoints") as i32;
        if let Some(num) = ranked_tier_to_numeric(&tier, &division, lp) {
            if qtype == "RANKED_SOLO_5x5" {
                solo = Some((tier, division, lp, num));
            } else if qtype == "RANKED_FLEX_SR" {
                flex = Some((tier, division, lp, num));
            }
        }
    }

    let entry = if let Some((tier, division, lp, num)) = solo {
        RankedCacheEntry {
            puuid: puuid.to_string(),
            tier,
            division,
            lp,
            numeric_score: Some(num),
            fetched_at_ms: now,
        }
    } else if let Some((tier, division, lp, num)) = flex {
        RankedCacheEntry {
            puuid: puuid.to_string(),
            tier,
            division,
            lp,
            numeric_score: Some(num * 0.96),
            fetched_at_ms: now,
        }
    } else {
        RankedCacheEntry {
            puuid: puuid.to_string(),
            tier: "UNRANKED".to_string(),
            division: String::new(),
            lp: 0,
            numeric_score: None,
            fetched_at_ms: now,
        }
    };

    let _ = storage.upsert_ranked_cache(&entry);
    Some(entry)
}

async fn estimate_haidou_mmr(
    lcu_http: &Client,
    creds: Option<&LcuCredentials>,
    storage: &MatchStorage,
    target_puuid: &str,
    kiwi_matches: &[NormalizedMatch],
) -> HaidouMmrEstimate {
    let valid_games: Vec<&NormalizedMatch> = kiwi_matches
        .iter()
        .filter(|m| m.game_duration_sec >= 300)
        .take(10)
        .collect();

    if valid_games.len() < 5 {
        return HaidouMmrEstimate {
            available: false,
            estimated_score: None,
            confidence_half_width: None,
            tier_label: None,
            valid_kiwi_games: valid_games.len(),
            total_coplayers: 0,
            ranked_anchors: 0,
            coverage_pct: 0.0,
            pending_lookups: 0,
            reason: format!(
                "有效海斗样本 {}/5 场，不足 5 场不反推隐藏分",
                valid_games.len()
            ),
        };
    }

    let friends = if let Some(c) = creds {
        fetch_friend_puuids(lcu_http, c).await
    } else {
        HashSet::new()
    };

    let mut coplayers: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for m in &valid_games {
        for p in &m.participants {
            if p.puuid.is_empty() || p.puuid == target_puuid || friends.contains(&p.puuid) {
                continue;
            }
            if seen.insert(p.puuid.clone()) {
                coplayers.push(p.puuid.clone());
            }
        }
    }

    let min_ts = (now_ms() as i64) - RANKED_CACHE_TTL_MS;
    let mut anchor_scores: Vec<f64> = Vec::new();
    let mut uncached: Vec<String> = Vec::new();

    for cp in &coplayers {
        if let Some(cached) = storage.get_ranked_cache(cp, min_ts) {
            if let Some(sc) = cached.numeric_score {
                anchor_scores.push(sc);
            }
        } else {
            uncached.push(cp.clone());
        }
    }

    let mut fetched_now = 0usize;
    if let Some(c) = creds {
        for cp in uncached.iter().take(MAX_UNCACHED_RANKED_LOOKUPS_PER_SYNC) {
            if fetched_now > 0 {
                // Strictly throttle to 4 req/s (250ms spacing)
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            fetched_now += 1;
            if let Some(entry) = fetch_and_cache_ranked_tier(lcu_http, c, storage, cp).await {
                if let Some(sc) = entry.numeric_score {
                    anchor_scores.push(sc);
                }
            }
        }
    }

    let pending_lookups = uncached.len().saturating_sub(fetched_now);
    let total_coplayers = coplayers.len();
    let ranked_anchors = anchor_scores.len();
    let coverage_pct = if total_coplayers > 0 {
        ((ranked_anchors as f64) / (total_coplayers as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };

    if ranked_anchors < 6 {
        return HaidouMmrEstimate {
            available: false,
            estimated_score: None,
            confidence_half_width: None,
            tier_label: None,
            valid_kiwi_games: valid_games.len(),
            total_coplayers,
            ranked_anchors,
            coverage_pct,
            pending_lookups,
            reason: if pending_lookups > 0 {
                format!(
                    "已采 {ranked_anchors} 个排位锚点（剩余 {pending_lookups} 人限流队列待补采，再次刷新继续）"
                )
            } else {
                format!("同局非好友排位锚点仅 {ranked_anchors} 个（需 ≥6 个），保持空态")
            },
        };
    }

    anchor_scores.sort_by(|a, b| a.total_cmp(b));
    let trim = (anchor_scores.len() / 10).min(anchor_scores.len() / 4);
    let core = &anchor_scores[trim..anchor_scores.len() - trim];
    let mean = core.iter().sum::<f64>() / (core.len() as f64);
    let variance = core.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (core.len() as f64);
    let std_err = (variance.sqrt()) / (core.len() as f64).sqrt();
    let ci90 = (1.645 * std_err).round().max(35.0) as i32;

    HaidouMmrEstimate {
        available: true,
        estimated_score: Some(mean.round() as i32),
        confidence_half_width: Some(ci90),
        tier_label: Some(numeric_to_tier_label(mean)),
        valid_kiwi_games: valid_games.len(),
        total_coplayers,
        ranked_anchors,
        coverage_pct,
        pending_lookups,
        reason: if pending_lookups > 0 {
            format!("基于 {ranked_anchors} 个同局非好友排位锚点（另有 {pending_lookups} 人可继续补采）")
        } else {
            format!("基于 {ranked_anchors}/{total_coplayers} 名同局非好友排位锚点去极值反推")
        },
    }
}

fn compute_recent_profile_stats(
    queue_filter: &str,
    scored_matches: &[ScoredMatchItem],
    target_puuid: &str,
    catalog: &DDragonCatalog,
    hex_data: &HexDataSnapshot,
) -> RecentProfileStats {
    let valid: Vec<&ScoredMatchItem> = scored_matches
        .iter()
        .filter(|m| !m.is_remake)
        .take(20)
        .collect();

    let n = valid.len();
    if n == 0 {
        return RecentProfileStats::default();
    }

    let mut wins = 0usize;
    let mut losses = 0usize;
    let mut blue_wins = 0usize;
    let mut blue_losses = 0usize;
    let mut red_wins = 0usize;
    let mut red_losses = 0usize;

    let mut kills_sum = 0.0;
    let mut deaths_sum = 0.0;
    let mut assists_sum = 0.0;
    let mut kp_sum = 0.0;
    let mut dmg_share_sum = 0.0;
    let mut tank_share_sum = 0.0;
    let mut gold_share_sum = 0.0;
    let mut cs_per_min_sum = 0.0;
    let mut vis_per_min_sum = 0.0;

    #[derive(Default)]
    struct ChampAcc {
        games: usize,
        wins: usize,
        kills: f64,
        deaths: f64,
        assists: f64,
        score_sum: f64,
        score_cnt: usize,
    }
    let mut champ_acc: HashMap<i64, ChampAcc> = HashMap::new();
    // teammate puuid -> (game_name, tag_line, games, wins)
    let mut mate_acc: HashMap<String, (String, String, usize, usize)> = HashMap::new();

    for m in &valid {
        let me = &m.me.participant;
        if me.win {
            wins += 1;
            if me.team_id == 100 {
                blue_wins += 1;
            } else {
                red_wins += 1;
            }
        } else {
            losses += 1;
            if me.team_id == 100 {
                blue_losses += 1;
            } else {
                red_losses += 1;
            }
        }

        kills_sum += me.kills as f64;
        deaths_sum += me.deaths as f64;
        assists_sum += me.assists as f64;

        let mins = (m.game_duration_sec as f64 / 60.0).max(1.0);
        cs_per_min_sum += (me.cs as f64) / mins;
        vis_per_min_sum += me.vision_score.max(0.0) / mins;

        let teammates: Vec<&NormalizedParticipant> = m
            .participants
            .iter()
            .map(|sp| &sp.participant)
            .filter(|p| p.team_id == me.team_id)
            .collect();

        let team_dmg: f64 = teammates.iter().map(|p| p.damage_to_champions.max(0.0)).sum::<f64>().max(1.0);
        let team_tank: f64 = teammates
            .iter()
            .map(|p| (p.damage_taken + p.damage_self_mitigated).max(0.0))
            .sum::<f64>()
            .max(1.0);
        let team_gold: f64 = teammates.iter().map(|p| p.gold_earned.max(0.0)).sum::<f64>().max(1.0);
        let team_kills: f64 = teammates.iter().map(|p| p.kills as f64).sum::<f64>().max(1.0);

        let kp = ((me.kills + me.assists) as f64 / team_kills).clamp(0.0, 1.0);
        kp_sum += kp;
        dmg_share_sum += (me.damage_to_champions.max(0.0) / team_dmg).clamp(0.0, 1.0);
        tank_share_sum += ((me.damage_taken + me.damage_self_mitigated).max(0.0) / team_tank).clamp(0.0, 1.0);
        gold_share_sum += (me.gold_earned.max(0.0) / team_gold).clamp(0.0, 1.0);

        let ce = champ_acc.entry(me.champion_id).or_default();
        ce.games += 1;
        if me.win {
            ce.wins += 1;
        }
        ce.kills += me.kills as f64;
        ce.deaths += me.deaths as f64;
        ce.assists += me.assists as f64;
        if let Some(ref sc) = m.me.score {
            ce.score_sum += sc.final_score;
            ce.score_cnt += 1;
        }
    }

    // Scan up to 60 stored matches for recent recurring teammates (same team, co-played >= 2)
    for m in scored_matches.iter().filter(|m| !m.is_remake).take(60) {
        let my_team = m.me.participant.team_id;
        let my_win = m.me.participant.win;
        for sp in &m.participants {
            let p = &sp.participant;
            if p.team_id != my_team || p.puuid.is_empty() || p.puuid == target_puuid {
                continue;
            }
            let entry = mate_acc
                .entry(p.puuid.clone())
                .or_insert_with(|| (p.game_name.clone(), p.tag_line.clone(), 0, 0));
            if entry.0.is_empty() && !p.game_name.is_empty() {
                entry.0 = p.game_name.clone();
            }
            if entry.1.is_empty() && !p.tag_line.is_empty() {
                entry.1 = p.tag_line.clone();
            }
            entry.2 += 1;
            if my_win {
                entry.3 += 1;
            }
        }
    }

    let mut top_champions: Vec<ChampionUsageStat> = champ_acc
        .into_iter()
        .map(|(cid, c)| ChampionUsageStat {
            champion_id: cid,
            games: c.games,
            wins: c.wins,
            losses: c.games - c.wins,
            avg_kills: (c.kills / c.games as f64 * 10.0).round() / 10.0,
            avg_deaths: (c.deaths / c.games as f64 * 10.0).round() / 10.0,
            avg_assists: (c.assists / c.games as f64 * 10.0).round() / 10.0,
            avg_score: if c.score_cnt > 0 {
                Some(((c.score_sum / c.score_cnt as f64) * 10.0).round() / 10.0)
            } else {
                None
            },
        })
        .collect();
    top_champions.sort_by(|a, b| b.games.cmp(&a.games).then_with(|| b.wins.cmp(&a.wins)));
    top_champions.truncate(5);

    let mut recent_teammates: Vec<RecentTeammateStat> = mate_acc
        .into_iter()
        .filter(|(_, (_, _, g, _))| *g >= 2)
        .map(|(puuid, (gname, tag, g, w))| RecentTeammateStat {
            puuid,
            game_name: gname,
            tag_line: tag,
            games: g,
            wins: w,
            losses: g - w,
        })
        .collect();
    recent_teammates.sort_by(|a, b| b.games.cmp(&a.games).then_with(|| b.wins.cmp(&a.wins)));
    recent_teammates.truncate(8);

    let nf = n as f64;
    let kda_ratio = ((kills_sum + assists_sum) / deaths_sum.max(1.0) * 100.0).round() / 100.0;

    RecentProfileStats {
        sample_games: n,
        wins,
        losses,
        avg_kills: (kills_sum / nf * 10.0).round() / 10.0,
        avg_deaths: (deaths_sum / nf * 10.0).round() / 10.0,
        avg_assists: (assists_sum / nf * 10.0).round() / 10.0,
        kda_ratio,
        avg_kp_pct: (kp_sum / nf * 1000.0).round() / 10.0,
        avg_dmg_share_pct: (dmg_share_sum / nf * 1000.0).round() / 10.0,
        avg_tank_share_pct: (tank_share_sum / nf * 1000.0).round() / 10.0,
        avg_gold_share_pct: (gold_share_sum / nf * 1000.0).round() / 10.0,
        avg_cs_per_min: (cs_per_min_sum / nf * 10.0).round() / 10.0,
        avg_vision_per_min: (vis_per_min_sum / nf * 10.0).round() / 10.0,
        blue_wins,
        blue_losses,
        red_wins,
        red_losses,
        fun_tags: compute_player_fun_tags(
            queue_filter,
            scored_matches,
            &recent_teammates,
            catalog,
            hex_data,
        ),
        top_champions,
        recent_teammates,
    }
}

/// Synchronize matches for puuid using SGP Primary (multi-page up to 60+ games) + LCU Automatic Fallback,
/// persist incrementally in SQLite, score with queue-specific Scoring Engine v2, and compute 20-game stats & Haidou MMR.
#[allow(clippy::too_many_arguments)]
pub async fn sync_and_score_player(
    lcu_http: &Client,
    creds: Option<&LcuCredentials>,
    storage: &MatchStorage,
    catalog: &DDragonCatalog,
    hex_data: &HexDataSnapshot,
    puuid: &str,
    queue_filter: &str,
    force_refresh: bool,
    start_index: usize,
    pages: usize,
    display_limit: usize,
) -> Result<PlayerMatchOverview, String> {
    let mut channel_used = "sqlite-cache".to_string();
    let mut channel_notice: Option<String> = None;
    let mut synced_new_matches = 0usize;
    let mut can_load_more = false;

    let queue_ids = queue_ids_for_filter(queue_filter);
    let existing_count = storage.count_player_matches(puuid, &queue_ids);
    let want_pages = pages.clamp(1, 20);
    let want_limit = display_limit.clamp(20, 1000);

    if let Some(c) = creds {
        if force_refresh || start_index > 0 || existing_count < 40 {
            let mut sgp_ok = false;
            if let Some((sgp_host, sgp_token, _platform_id)) = fetch_sgp_context(lcu_http, c).await {
                match fetch_via_sgp(
                    sgp_host,
                    &sgp_token,
                    storage,
                    puuid,
                    queue_filter,
                    SgpFetchOptions {
                        start_index,
                        max_pages: want_pages,
                        stop_on_known_page: start_index == 0 && !force_refresh,
                    },
                )
                .await
                {
                    Ok((games, hit_full_page)) => {
                        let ts = now_ms() as i64;
                        for g in &games {
                            if storage.existing_source(g.game_id) != Some(DataSourceKind::SgpFull) {
                                synced_new_matches += 1;
                            }
                            let _ = storage.upsert_match(g, ts);
                        }
                        channel_used = "sgp".to_string();
                        can_load_more = hit_full_page;
                        sgp_ok = true;
                    }
                    Err(e) => {
                        tracing::debug!("SGP unavailable, falling back to LCU: {e}");
                        channel_notice = Some(format!("SGP 暂不可用，已平滑降级 LCU（{e}）"));
                    }
                }
            }

            if !sgp_ok && start_index == 0 {
                match fetch_via_lcu_fallback(lcu_http, c, storage, puuid).await {
                    Ok(games) => {
                        let ts = now_ms() as i64;
                        for g in &games {
                            if storage.existing_source(g.game_id).is_none() {
                                synced_new_matches += 1;
                            }
                            let _ = storage.upsert_match(g, ts);
                        }
                        channel_used = "lcu-fallback".to_string();
                        if channel_notice.is_none() {
                            channel_notice = Some(
                                "当前使用 LCU 降级口径（约 21 场历史上限，软辅缺队友治盾已自动重归一化）"
                                    .to_string(),
                            );
                        }
                    }
                    Err(e) => {
                        channel_notice = Some(format!("实时拉取失败，展示本地 SQLite 缓存（{e}）"));
                    }
                }
            }
        } else {
            // Cached locally while connected -> allow user to pull deeper pages on demand
            can_load_more = true;
        }
    } else {
        channel_notice = Some("客户端未连接，仅展示本地 SQLite 已缓存战绩".to_string());
    }

    let raw_matches = storage.list_player_matches(puuid, &queue_ids, want_limit)?;
    let total_stored_in_queue = storage.count_player_matches(puuid, &queue_ids);

    let scored_matches: Vec<ScoredMatchItem> = raw_matches
        .iter()
        .filter_map(|m| score_match(m, puuid, catalog))
        .collect();

    let mut recent_scores = Vec::new();
    let mut flash_spells = Vec::new();
    let mut recent_wins = 0usize;
    let mut recent_losses = 0usize;

    for m in &scored_matches {
        if m.is_remake {
            continue;
        }
        flash_spells.push((m.me.participant.spell1_id, m.me.participant.spell2_id));
        if recent_scores.len() < 20 {
            if let Some(ref sc) = m.me.score {
                recent_scores.push(sc.clone());
                if m.me.participant.win {
                    recent_wins += 1;
                } else {
                    recent_losses += 1;
                }
            }
        }
    }

    let evaluation = aggregate_player_score(&recent_scores, &flash_spells);
    let profile_stats = compute_recent_profile_stats(queue_filter, &scored_matches, puuid, catalog, hex_data);

    let ranked_summary = match creds {
        Some(c) => fetch_player_ranked_summary(lcu_http, c, puuid).await,
        None => None,
    };

    let kiwi_raw = if queue_filter == "kiwi" {
        raw_matches.clone()
    } else {
        storage
            .list_player_matches(puuid, &[2400, 3270], 40)
            .unwrap_or_default()
    };
    let haidou_mmr = if !kiwi_raw.is_empty() {
        Some(estimate_haidou_mmr(lcu_http, creds, storage, puuid, &kiwi_raw).await)
    } else {
        None
    };

    let player_note = storage.get_player_note(puuid);

    Ok(PlayerMatchOverview {
        puuid: puuid.to_string(),
        queue_filter: queue_filter.to_string(),
        channel_used,
        channel_notice,
        synced_new_matches,
        total_stored_in_queue,
        can_load_more,
        recent_wins,
        recent_losses,
        profile_stats,
        evaluation,
        ranked_summary,
        haidou_mmr,
        player_note,
        matches: scored_matches,
    })
}

/// Look up any summoner by gameName#tagLine or PUUID via local LCU.
/// Note: /lol-summoner/v1/alias/lookup only returns { puuid }, so we follow up with
/// /lol-summoner/v2/summoners/puuid/{puuid} to hydrate full gameName, tagLine, level, and profileIconId.
pub async fn lookup_summoner_by_query(
    lcu_http: &Client,
    creds: &LcuCredentials,
    query: &str,
) -> Result<SummonerBrief, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("请输入召唤师名称#编号（例如 Faker#86543）".to_string());
    }
    let base = format!("https://127.0.0.1:{}", creds.port);
    let auth = auth_header(&creds.token);

    let (fallback_name, fallback_tag, url, needs_hydrate) =
        if let Some((name, tag)) = q.split_once('#') {
            let n = name.trim().to_string();
            let t = tag.trim().to_string();
            let u = format!(
                "{base}/lol-summoner/v1/alias/lookup?gameName={}&tagLine={}",
                percent_encode(&n),
                percent_encode(&t)
            );
            (n, t, u, true)
        } else if q.len() >= 32 && q.contains('-') {
            (
                String::new(),
                String::new(),
                format!("{base}/lol-summoner/v2/summoners/puuid/{q}"),
                false,
            )
        } else {
            (
                q.to_string(),
                String::new(),
                format!("{base}/lol-summoner/v1/summoners?name={}", percent_encode(q)),
                false,
            )
        };

    let resp = lcu_http
        .get(&url)
        .header("Authorization", &auth)
        .send()
        .await
        .map_err(|e| format!("查询召唤师失败：{e}"))?;
    if !resp.status().is_success() {
        return Err(format!("未找到该召唤师（HTTP {}）", resp.status()));
    }
    let mut val: Value = resp.json().await.map_err(|e| e.to_string())?;
    let puuid = val_str(&val, "puuid");
    if puuid.is_empty() {
        return Err("返回数据缺少 puuid".to_string());
    }

    if needs_hydrate || val_str(&val, "gameName").is_empty() {
        if let Ok(r2) = lcu_http
            .get(format!("{base}/lol-summoner/v2/summoners/puuid/{puuid}"))
            .header("Authorization", &auth)
            .send()
            .await
        {
            if r2.status().is_success() {
                if let Ok(hydrated) = r2.json::<Value>().await {
                    val = hydrated;
                }
            }
        }
    }

    let mut game_name = val_str(&val, "gameName");
    if game_name.is_empty() {
        game_name = val_str(&val, "displayName");
    }
    if game_name.is_empty() {
        game_name = fallback_name;
    }
    if game_name.is_empty() {
        game_name = "未知召唤师".to_string();
    }

    let mut tag_line = val_str(&val, "tagLine");
    if tag_line.is_empty() {
        tag_line = fallback_tag;
    }

    Ok(SummonerBrief {
        puuid,
        game_name,
        tag_line,
        summoner_level: val_u32(&val, "summonerLevel"),
        profile_icon_id: val_u32(&val, "profileIconId"),
    })
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_tencent_and_global_sgp_hosts() {
        assert_eq!(
            resolve_sgp_match_history_host("TENCENT", Some("HN1")),
            Some("https://hn1-k8s-sgp.lol.qq.com:21019")
        );
        assert_eq!(
            resolve_sgp_match_history_host("TENCENT", Some("HN10")),
            Some("https://hn10-k8s-sgp.lol.qq.com:21019")
        );
        assert_eq!(
            resolve_sgp_match_history_host("TW2", None),
            Some("https://apse1-red.pp.sgp.pvp.net")
        );
        assert_eq!(resolve_sgp_match_history_host("UNKNOWN", None), None);
    }

    #[test]
    fn parses_sgp_q2400_summary_with_augments_and_teammate_hs() {
        let sample: Value = serde_json::json!({
            "games": [{
                "json": {
                    "gameId": 8786879262i64,
                    "queueId": 2400,
                    "gameCreation": 1778860291493i64,
                    "gameDuration": 1394,
                    "gameMode": "KIWI",
                    "participants": [{
                        "puuid": "p-abc",
                        "riotIdGameName": "Faker",
                        "riotIdTagline": "86543",
                        "championId": 25,
                        "teamId": 100,
                        "win": true,
                        "kills": 7,
                        "deaths": 10,
                        "assists": 58,
                        "champLevel": 18,
                        "totalDamageDealtToChampions": 22000,
                        "totalDamageTaken": 45000,
                        "damageSelfMitigated": 28000,
                        "damageDealtToTurrets": 1200,
                        "timeCCingOthers": 58,
                        "totalHealsOnTeammates": 1200,
                        "totalDamageShieldedOnTeammates": 14000,
                        "goldEarned": 22431,
                        "goldSpent": 22900,
                        "totalTimeSpentDead": 180,
                        "summoner1Id": 32,
                        "summoner2Id": 4,
                        "item0": 3504,
                        "playerAugment1": 401,
                        "playerAugment2": 0,
                        "challenges": { "enemyChampionImmobilizations": 33 }
                    }]
                }
            }]
        });

        let parsed = parse_sgp_match_history(&sample);
        assert_eq!(parsed.len(), 1);
        let p = &parsed[0].participants[0];
        assert_eq!(parsed[0].data_source, DataSourceKind::SgpFull);
        assert_eq!(p.heals_on_teammates, Some(1200.0));
        assert_eq!(p.shielded_on_teammates, Some(14000.0));
        assert_eq!(p.enemy_champion_immobilizations, Some(33.0));
        assert_eq!(p.augments, vec![401]);
    }

    #[test]
    fn parses_lcu_game_detail_using_participant_stats_win_not_teams() {
        let sample: Value = serde_json::json!({
            "gameId": 99999,
            "queueId": 450,
            "gameCreation": 1778860000000i64,
            "gameDuration": 900,
            "gameMode": "ARAM",
            "teams": [
                { "teamId": 100, "win": "Win" },
                { "teamId": 200, "win": "Win" }
            ],
            "participantIdentities": [
                { "participantId": 1, "player": { "puuid": "p-loss", "gameName": "Alice", "tagLine": "111" } }
            ],
            "participants": [{
                "participantId": 1,
                "teamId": 200,
                "championId": 81,
                "spell1Id": 4,
                "spell2Id": 32,
                "stats": {
                    "win": false,
                    "kills": 5,
                    "deaths": 8,
                    "assists": 12,
                    "champLevel": 15,
                    "totalDamageDealtToChampions": 31000,
                    "totalDamageTaken": 22000,
                    "damageSelfMitigated": 9000,
                    "damageDealtToTurrets": 800,
                    "timeCCingOthers": 10,
                    "goldEarned": 14000,
                    "goldSpent": 13200,
                    "totalTimeSpentDead": 150
                }
            }]
        });

        let parsed = parse_lcu_game_detail(&sample).unwrap();
        assert_eq!(parsed.data_source, DataSourceKind::LcuDetailFallback);
        assert!(!parsed.participants[0].win, "must use stats.win=false even if teams[] says Win");
        assert!(parsed.participants[0].heals_on_teammates.is_none());
    }

    #[test]
    fn tier_numeric_and_label_roundtrip() {
        assert_eq!(ranked_tier_to_numeric("EMERALD", "II", 50), Some(2650.0));
        assert_eq!(numeric_to_tier_label(2650.0), "流光翡翠 II");
        assert_eq!(ranked_tier_to_numeric("NONE", "", 0), None);
    }
}
