use crate::commands::ManagedState;
use crate::lcu;
use crate::lcu::annual_report::{AnnualReportPayload, AnnualReportStatus};
use crate::lcu::matches::PlayerMatchOverview;
use crate::lcu::SummonerBrief;
use crate::sources;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{AppHandle, State};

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

#[tauri::command]
pub async fn get_annual_report_status(
    state: State<'_, ManagedState>,
    puuid: String,
    year: Option<i32>,
) -> Result<AnnualReportStatus, String> {
    let target_year =
        year.unwrap_or_else(|| lcu::annual_report::current_year_cst(lcu::now_ms() as i64));
    let storage = Arc::clone(&state.0.storage);
    tokio::task::spawn_blocking(move || {
        lcu::annual_report::inspect_annual_status(&storage, &puuid, target_year)
    })
    .await
    .map_err(|e| format!("检查年度报告状态失败: {e}"))
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn sync_and_build_annual_report(
    app: AppHandle,
    state: State<'_, ManagedState>,
    puuid: String,
    game_name: Option<String>,
    tag_line: Option<String>,
    year: Option<i32>,
    force_deep_rescan: Option<bool>,
    cache_only: Option<bool>,
) -> Result<AnnualReportPayload, String> {
    let target_year =
        year.unwrap_or_else(|| lcu::annual_report::current_year_cst(lcu::now_ms() as i64));
    // Monotonic epoch preempts any in-flight sync cleanly without concurrent cancel/reset races
    let my_epoch = state.0.annual_report_epoch.fetch_add(1, Ordering::AcqRel) + 1;
    state.0.annual_report_cancel.store(true, Ordering::Release);
    let _sync_guard = state.0.annual_report_sync_lock.lock().await;
    if state.0.annual_report_epoch.load(Ordering::Acquire) != my_epoch {
        return Err("年度报告请求已被新的查询替代".to_string());
    }
    state.0.annual_report_cancel.store(false, Ordering::Release);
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

    let sync_meta = lcu::annual_report::sync_annual_kiwi_matches(
        &app,
        &state.0.lcu_http,
        &state.0.sgp_http,
        creds.as_ref(),
        Arc::clone(&state.0.storage),
        &state.0.annual_report_cancel,
        &puuid,
        is_self,
        target_year,
        force_deep_rescan.unwrap_or(false),
        cache_only.unwrap_or(false),
    )
    .await;

    if is_self && sync_meta.synced_count > 0 {
        state.0.bump_match_db_write_gen();
    }

    let (catalog, _) = state.0.ensure_ddragon_loaded(Some(&app)).await;
    let (hex_data, _) = state.0.ensure_hex_data_loaded(false, Some(&app)).await;
    let storage = Arc::clone(&state.0.storage);
    let fallback_name = game_name.unwrap_or_default();
    let fallback_tag = tag_line.unwrap_or_default();
    let puuid_clone = puuid.clone();

    let report = tokio::task::spawn_blocking(move || {
        lcu::annual_report::build_annual_report(
            &storage,
            &catalog,
            &hex_data,
            &puuid_clone,
            target_year,
            &fallback_name,
            &fallback_tag,
            sync_meta,
        )
    })
    .await
    .map_err(|e| format!("聚合年度报告失败: {e}"))??;

    Ok(report)
}

#[tauri::command]
pub async fn cancel_annual_report_sync(state: State<'_, ManagedState>) -> Result<(), String> {
    state.0.annual_report_epoch.fetch_add(1, Ordering::AcqRel);
    state.0.annual_report_cancel.store(true, Ordering::Release);
    Ok(())
}

#[tauri::command]
pub async fn resolve_report_images_data_uri(
    urls: Vec<String>,
) -> Result<HashMap<String, String>, String> {
    let mut unique: Vec<String> = Vec::new();
    for u in urls {
        if !u.is_empty() && !unique.contains(&u) {
            unique.push(u);
        }
    }
    let sem = Arc::new(tokio::sync::Semaphore::new(6));
    let mut join_set = tokio::task::JoinSet::new();
    for url in unique.into_iter().take(128) {
        let permit_sem = Arc::clone(&sem);
        join_set.spawn(async move {
            let _permit = permit_sem.acquire_owned().await.ok();
            let res = sources::icon_cache::fetch_image_as_data_uri(&url).await;
            (url, res)
        });
    }
    let mut out = HashMap::new();
    while let Some(joined) = join_set.join_next().await {
        if let Ok((url, Ok(data_uri))) = joined {
            out.insert(url, data_uri);
        }
    }
    Ok(out)
}

#[tauri::command]
pub async fn export_annual_report_png(
    slices_base64: Vec<String>,
    filename: String,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        lcu::annual_report::save_stitched_report_png(&slices_base64, &filename)
    })
    .await
    .map_err(|e| format!("拼接保存 PNG 失败: {e}"))?
}
