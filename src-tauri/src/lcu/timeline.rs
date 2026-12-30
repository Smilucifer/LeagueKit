//! On-demand Match Timeline / Events / Builds fetcher (SGP DETAILS primary + LCU timeline fallback).

use crate::lcu::matches::{fetch_sgp_context, resolve_sgp_host_from_match_key};
use crate::lcu::{auth_header, LcuCredentials};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineFrameSummary {
    pub timestamp_ms: i64,
    pub blue_gold: i64,
    pub red_gold: i64,
    pub gold_diff: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineEventItem {
    pub timestamp_ms: i64,
    pub event_type: String,
    pub killer_id: u32,
    pub victim_id: u32,
    pub assisting_ids: Vec<u32>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillLevelEvent {
    pub skill_slot: u32,
    pub level_up_type: String,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemBuyGroup {
    pub timestamp_ms: i64,
    pub item_ids: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParticipantBuildTimeline {
    pub participant_id: u32,
    pub skill_order: Vec<SkillLevelEvent>,
    pub item_groups: Vec<ItemBuyGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchTimelinePayload {
    pub game_id: i64,
    pub source: String,
    pub frames: Vec<TimelineFrameSummary>,
    pub events: Vec<TimelineEventItem>,
    pub builds: Vec<ParticipantBuildTimeline>,
}

fn val_i64(v: &Value, key: &str) -> i64 {
    v.get(key).and_then(|x| x.as_i64()).unwrap_or(0)
}

fn val_u32(v: &Value, key: &str) -> u32 {
    v.get(key).and_then(|x| x.as_u64()).unwrap_or(0) as u32
}

fn val_str(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

pub fn parse_timeline_json(
    game_id: i64,
    source: &str,
    root: &Value,
) -> Option<MatchTimelinePayload> {
    // SGP DETAILS wraps frames under json.frames; LCU timeline has frames at top level
    let frames_arr = root
        .get("json")
        .and_then(|j| j.get("frames"))
        .and_then(|f| f.as_array())
        .or_else(|| root.get("frames").and_then(|f| f.as_array()))?;

    let mut frames = Vec::with_capacity(frames_arr.len());
    let mut events = Vec::new();
    let mut skill_map: HashMap<u32, Vec<SkillLevelEvent>> = HashMap::new();
    let mut item_raw_map: HashMap<u32, Vec<(i64, u32)>> = HashMap::new();

    for frame in frames_arr {
        let ts = val_i64(frame, "timestamp");
        let mut blue_gold = 0i64;
        let mut red_gold = 0i64;

        if let Some(pf_obj) = frame.get("participantFrames").and_then(|p| p.as_object()) {
            for (k, pf) in pf_obj {
                let raw_pid = val_u32(pf, "participantId");
                let pid = if raw_pid > 0 {
                    raw_pid
                } else {
                    k.parse::<u32>().unwrap_or(0)
                };
                let gold = val_i64(pf, "totalGold");
                if (1..=5).contains(&pid) {
                    blue_gold += gold;
                } else if (6..=10).contains(&pid) {
                    red_gold += gold;
                }
            }
        }

        frames.push(TimelineFrameSummary {
            timestamp_ms: ts,
            blue_gold,
            red_gold,
            gold_diff: blue_gold - red_gold,
        });

        if let Some(ev_arr) = frame.get("events").and_then(|e| e.as_array()) {
            for ev in ev_arr {
                let etype = val_str(ev, "type");
                let ets = val_i64(ev, "timestamp");
                match etype.as_str() {
                    "CHAMPION_KILL" => {
                        let assists = ev
                            .get("assistingParticipantIds")
                            .and_then(|a| a.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|x| x.as_u64().map(|n| n as u32))
                                    .collect()
                            })
                            .unwrap_or_default();
                        events.push(TimelineEventItem {
                            timestamp_ms: ets,
                            event_type: etype,
                            killer_id: val_u32(ev, "killerId"),
                            victim_id: val_u32(ev, "victimId"),
                            assisting_ids: assists,
                            detail: String::new(),
                        });
                    }
                    "CHAMPION_SPECIAL_KILL" => {
                        let ktype = val_str(ev, "killType");
                        let mlen = val_u32(ev, "multiKillLength");
                        let detail = match ktype.as_str() {
                            "KILL_FIRST_BLOOD" => "第一滴血".to_string(),
                            "KILL_ACE" => "团灭".to_string(),
                            "KILL_MULTI" => match mlen {
                                2 => "双杀".to_string(),
                                3 => "三杀".to_string(),
                                4 => "四杀".to_string(),
                                5 => "五杀".to_string(),
                                _ => format!("{mlen}连杀"),
                            },
                            _ => ktype,
                        };
                        events.push(TimelineEventItem {
                            timestamp_ms: ets,
                            event_type: etype,
                            killer_id: val_u32(ev, "killerId"),
                            victim_id: 0,
                            assisting_ids: Vec::new(),
                            detail,
                        });
                    }
                    "BUILDING_KILL" => {
                        let btype = val_str(ev, "buildingType");
                        let lane = val_str(ev, "laneType");
                        let detail = if btype == "INHIBITOR_BUILDING" {
                            format!("摧毁水晶 ({lane})")
                        } else {
                            format!("摧毁防御塔 ({lane})")
                        };
                        events.push(TimelineEventItem {
                            timestamp_ms: ets,
                            event_type: etype,
                            killer_id: val_u32(ev, "killerId"),
                            victim_id: val_u32(ev, "teamId"),
                            assisting_ids: Vec::new(),
                            detail,
                        });
                    }
                    "ELITE_MONSTER_KILL" => {
                        let mtype = val_str(ev, "monsterType");
                        let sub = val_str(ev, "monsterSubType");
                        let detail = if sub.is_empty() {
                            mtype
                        } else {
                            format!("{mtype} · {sub}")
                        };
                        events.push(TimelineEventItem {
                            timestamp_ms: ets,
                            event_type: etype,
                            killer_id: val_u32(ev, "killerId"),
                            victim_id: 0,
                            assisting_ids: Vec::new(),
                            detail,
                        });
                    }
                    "SKILL_LEVEL_UP" => {
                        let pid = val_u32(ev, "participantId");
                        let slot = val_u32(ev, "skillSlot");
                        if pid > 0 && (1..=4).contains(&slot) {
                            skill_map.entry(pid).or_default().push(SkillLevelEvent {
                                skill_slot: slot,
                                level_up_type: val_str(ev, "levelUpType"),
                                timestamp_ms: ets,
                            });
                        }
                    }
                    "ITEM_PURCHASED" => {
                        let pid = val_u32(ev, "participantId");
                        let item_id = val_u32(ev, "itemId");
                        if pid > 0 && item_id > 0 {
                            item_raw_map.entry(pid).or_default().push((ets, item_id));
                        }
                    }
                    "ITEM_UNDO" => {
                        let pid = val_u32(ev, "participantId");
                        let before_id = val_u32(ev, "beforeId");
                        if pid > 0 && before_id > 0 {
                            if let Some(list) = item_raw_map.get_mut(&pid) {
                                if let Some(pos) = list.iter().rposition(|(_, id)| *id == before_id)
                                {
                                    list.remove(pos);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    let mut builds = Vec::new();
    for pid in 1..=10u32 {
        let skills = skill_map.remove(&pid).unwrap_or_default();
        let raw_items = item_raw_map.remove(&pid).unwrap_or_default();
        let mut groups: Vec<ItemBuyGroup> = Vec::new();
        for (ts, item_id) in raw_items {
            if let Some(last) = groups.last_mut() {
                if (ts - last.timestamp_ms).abs() <= 20_000 {
                    last.item_ids.push(item_id);
                    continue;
                }
            }
            groups.push(ItemBuyGroup {
                timestamp_ms: ts,
                item_ids: vec![item_id],
            });
        }
        if !skills.is_empty() || !groups.is_empty() {
            builds.push(ParticipantBuildTimeline {
                participant_id: pid,
                skill_order: skills,
                item_groups: groups,
            });
        }
    }

    Some(MatchTimelinePayload {
        game_id,
        source: source.to_string(),
        frames,
        events,
        builds,
    })
}

fn same_platform(key: &str, platform: &str) -> bool {
    fn canonical(s: &str) -> String {
        match s.trim().to_ascii_uppercase().as_str() {
            "EUW" => "EUW1".into(),
            "JP" => "JP1".into(),
            "PBE" => "PBE1".into(),
            other => other.into(),
        }
    }
    key.split_once('_')
        .is_some_and(|(prefix, _)| canonical(prefix) == canonical(platform))
}

fn identity_agrees(game: &Value, id: i64, key: Option<&str>, creation: Option<i64>) -> bool {
    if game.get("gameId").and_then(Value::as_i64) != Some(id) {
        return false;
    }
    if let Some(ts) = creation {
        if game.get("gameCreation").and_then(Value::as_i64) != Some(ts) {
            return false;
        }
    }
    match key {
        Some(key) => game
            .get("platformId")
            .and_then(Value::as_str)
            .is_some_and(|platform| same_platform(key, platform)),
        None => creation.is_some(),
    }
}

async fn verify_local_game(
    client: &Client,
    creds: &LcuCredentials,
    id: i64,
    key: Option<&str>,
    creation: Option<i64>,
) -> Result<(), String> {
    let url = format!(
        "https://127.0.0.1:{}/lol-match-history/v1/games/{id}",
        creds.port
    );
    let game = client
        .get(url)
        .header("Authorization", auth_header(&creds.token))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|_| "无法核实本区对局")?
        .json::<Value>()
        .await
        .map_err(|_| "无法解析本区对局")?;
    if identity_agrees(&game, id, key, creation) {
        Ok(())
    } else {
        Err("无法确认同号对局的大区或开局时间，暂不显示时间线".into())
    }
}

/// Fetch match timeline on demand: SGP DETAILS primary, LCU timeline fallback.
pub async fn fetch_match_timeline(
    lcu_http: &Client,
    sgp_http: &Client,
    creds: &LcuCredentials,
    game_id: i64,
    platform_match_id: Option<&str>,
    game_creation_ms: Option<i64>,
) -> Result<MatchTimelinePayload, String> {
    let platform_match_id = platform_match_id
        .map(str::trim)
        .filter(|key| !key.is_empty());
    let creation = game_creation_ms.filter(|ts| *ts > 0);
    if platform_match_id.is_none() && creation.is_some() {
        verify_local_game(lcu_http, creds, game_id, None, creation).await?;
    }
    let mut allow_local = platform_match_id.is_none();
    if let Some((sgp_host, sgp_token, platform_id)) = fetch_sgp_context(lcu_http, creds).await {
        allow_local = platform_match_id.is_none_or(|key| same_platform(key, &platform_id));
        let match_key = platform_match_id
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("{platform_id}_{game_id}"));
        let effective_host = resolve_sgp_host_from_match_key(&match_key, sgp_host);
        let url =
            format!("{effective_host}/match-history-query/v1/products/lol/{match_key}/DETAILS");
        if let Ok(resp) = sgp_http
            .get(&url)
            .header("Authorization", format!("Bearer {sgp_token}"))
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(val) = resp.json::<Value>().await {
                    if let Some(parsed) = parse_timeline_json(game_id, "sgp", &val) {
                        return Ok(parsed);
                    }
                }
            }
        }
    }

    // The local timeline endpoint accepts only a numeric game id.
    if !allow_local {
        verify_local_game(lcu_http, creds, game_id, platform_match_id, creation).await?;
    }

    // LCU timeline fallback
    let base = format!("https://127.0.0.1:{}", creds.port);
    let auth = auth_header(&creds.token);
    let url = format!("{base}/lol-match-history/v1/games/{game_id}/timeline");
    let resp = lcu_http
        .get(&url)
        .header("Authorization", &auth)
        .send()
        .await
        .map_err(|e| format!("时间线请求失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("时间线接口返回 HTTP {}", resp.status()));
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("时间线解析失败: {e}"))?;
    parse_timeline_json(game_id, "lcu", &val).ok_or_else(|| "时间线数据为空".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn timeline_fallback_requires_the_same_platform() {
        assert!(!same_platform("HN10_123", "HN1"));
        assert!(same_platform("hn10_123", "HN10"));
        assert!(same_platform("EUW1_456", "EUW"));
        assert!(!same_platform("EUW1_456", "EUN1"));
        let game = json!({"gameId": 123, "platformId": "HN1", "gameCreation": 70000});
        assert!(identity_agrees(&game, 123, None, Some(70000)));
        assert!(!identity_agrees(&game, 123, None, Some(70001)));
        assert!(!identity_agrees(&game, 123, Some("HN10_123"), Some(70000)));
    }

    #[test]
    fn parses_sgp_details_frames_events_and_builds() {
        let payload = json!({
            "json": {
                "frames": [
                    {
                        "timestamp": 60000,
                        "participantFrames": {
                            "1": { "participantId": 1, "totalGold": 1500 },
                            "6": { "participantId": 6, "totalGold": 1200 }
                        },
                        "events": [
                            { "type": "SKILL_LEVEL_UP", "timestamp": 5000, "participantId": 1, "skillSlot": 1, "levelUpType": "NORMAL" },
                            { "type": "ITEM_PURCHASED", "timestamp": 6000, "participantId": 1, "itemId": 6676 },
                            { "type": "CHAMPION_KILL", "timestamp": 55000, "killerId": 1, "victimId": 6, "assistingParticipantIds": [2] }
                        ]
                    }
                ]
            }
        });
        let parsed = parse_timeline_json(999, "sgp", &payload).expect("parsed");
        assert_eq!(parsed.frames.len(), 1);
        assert_eq!(parsed.frames[0].gold_diff, 300);
        assert_eq!(parsed.events.len(), 1);
        assert_eq!(parsed.builds.len(), 1);
        assert_eq!(parsed.builds[0].skill_order[0].skill_slot, 1);
        assert_eq!(parsed.builds[0].item_groups[0].item_ids, vec![6676]);
    }
}
