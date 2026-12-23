use crate::commands::ManagedState;
use crate::lcu;
use crate::lcu::matches::PlayerMatchOverview;
use crate::lcu::SummonerBrief;
use crate::sources;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn sync_player_matches(
    state: State<'_, ManagedState>,
    puuid: String,
    queue_filter: String,
    force_refresh: Option<bool>,
    cache_only: Option<bool>,
    channel_hint: Option<String>,
    start_index: Option<usize>,
    pages: Option<usize>,
    display_limit: Option<usize>,
) -> Result<PlayerMatchOverview, String> {
    let creds = state.0.resolve_lcu_creds().await;
    let is_self = state
        .0
        .connection
        .read()
        .await
        .summoner
        .as_ref()
        .map(|s| s.puuid == puuid)
        .unwrap_or(false);
    let catalog = {
        let cur = Arc::clone(&*state.0.ddragon.read().await);
        if cur.champions.is_empty() {
            let loaded = sources::ddragon::load_or_fetch_catalog(&state.0.hex_http).await;
            if !loaded.champions.is_empty() {
                let arc = Arc::new(loaded);
                let mut guard = state.0.ddragon.write().await;
                *guard = Arc::clone(&arc);
                drop(guard);
                state.0.bump_catalog_version();
                arc
            } else {
                cur
            }
        } else {
            cur
        }
    };
    let hex_data = Arc::clone(&*state.0.hex_data.read().await);
    let res = lcu::matches::sync_and_score_player(
        &state.0.lcu_http,
        &state.0.sgp_http,
        &state.0.sgp_cursors,
        creds.as_ref(),
        &state.0.storage,
        &catalog,
        &hex_data,
        &puuid,
        is_self,
        &queue_filter,
        force_refresh.unwrap_or(false),
        cache_only.unwrap_or(false),
        channel_hint.as_deref(),
        start_index.unwrap_or(0),
        pages.unwrap_or(3),
        display_limit.unwrap_or(60),
    )
    .await;
    if res.is_ok() && is_self && !cache_only.unwrap_or(false) {
        state.0.bump_match_db_write_gen();
    }
    res
}

#[tauri::command]
pub async fn lookup_summoner(
    state: State<'_, ManagedState>,
    query: String,
) -> Result<SummonerBrief, String> {
    let creds = state
        .0
        .resolve_lcu_creds()
        .await
        .ok_or_else(|| "尚未连接到英雄联盟客户端，无法搜索召唤师".to_string())?;
    lcu::matches::lookup_summoner_by_query(&state.0.lcu_http, &creds, &query).await
}

#[tauri::command]
pub async fn get_match_timeline(
    state: State<'_, ManagedState>,
    game_id: i64,
    platform_match_id: Option<String>,
) -> Result<lcu::timeline::MatchTimelinePayload, String> {
    let creds = state
        .0
        .resolve_lcu_creds()
        .await
        .ok_or_else(|| "尚未连接到英雄联盟客户端，无法拉取时间线".to_string())?;
    lcu::timeline::fetch_match_timeline(
        &state.0.lcu_http,
        &state.0.sgp_http,
        &creds,
        game_id,
        platform_match_id.as_deref(),
    )
    .await
}

#[tauri::command]
pub async fn save_player_note(
    state: State<'_, ManagedState>,
    puuid: String,
    note: String,
) -> Result<(), String> {
    state
        .0
        .storage
        .set_player_note(&puuid, &note, lcu::now_ms() as i64)
}
