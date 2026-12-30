use crate::commands::ManagedState;
use crate::lcu;
use crate::lcu::annual_report::{AnnualReportPayload, AnnualReportStatus, AnnualSyncMeta};
use crate::lcu::matches::PlayerMatchOverview;
use crate::lcu::SummonerBrief;
use crate::sources;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

pub(crate) fn schedule_rank_refresh(
    app: AppHandle,
    state: Arc<crate::fsm::AppRuntimeState>,
    puuid: String,
    force_summary: bool,
) {
    refresh_range(app, state, puuid, (0, i64::MAX), force_summary);
}

fn refresh_range(
    app: AppHandle,
    state: Arc<crate::fsm::AppRuntimeState>,
    puuid: String,
    range: (i64, i64),
    force_summary: bool,
) {
    tauri::async_runtime::spawn(async move {
        let creds = state.resolve_lcu_creds().await;
        if creds.is_none() && !force_summary {
            return;
        }
        let notify = |shared: bool| {
            let _ = app.emit_to(
                "main",
                "matches:ranks-ready",
                serde_json::json!({ "puuid": puuid, "shared": shared }),
            );
        };
        // Disconnecting between scheduling and running a forced request is
        // also a miss. Invalidate the personal cache without querying opponents.
        let fetch = async {
            lcu::matches::fetch_player_ranked_summary(&state.lcu_http, creds.as_ref()?, &puuid).await
        };
        if state
            .rank_hydrator
            .refresh_summary(&puuid, force_summary, fetch)
            .await
        {
            notify(false);
        }
        let Some(creds) = creds else { return };
        state
            .rank_hydrator
            .refresh(
                &state.lcu_http,
                &creds,
                &state.storage,
                &puuid,
                range,
                || notify(true),
            )
            .await;
    });
}

#[tauri::command]
pub async fn read_player_lobby(
    state: State<'_, ManagedState>,
    puuid: String,
) -> Result<Option<lcu::matches::HaidouMmrEstimate>, String> {
    read_lobby(state, puuid, (0, i64::MAX)).await
}

#[tauri::command]
pub async fn read_annual_lobby(
    state: State<'_, ManagedState>,
    puuid: String,
    year: i32,
) -> Result<lcu::matches::HaidouMmrEstimate, String> {
    // A corrected roster may remove the last match. Match the empty report
    // payload so consumers can clear every estimate field while retaining form.
    read_lobby(state, puuid, lcu::annual_report::year_range_cst_ms(year))
        .await
        .map(Option::unwrap_or_default)
}

async fn read_lobby(
    state: State<'_, ManagedState>,
    puuid: String,
    range: (i64, i64),
) -> Result<Option<lcu::matches::HaidouMmrEstimate>, String> {
    let storage = Arc::clone(&state.0.storage);
    tokio::task::spawn_blocking(move || {
        lcu::matches::lobby::from_storage(&storage, &puuid, range)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn sync_player_matches(
    app: AppHandle,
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
    let local_only = cache_only.unwrap_or(false);
    let creds = if local_only {
        state.0.lcu_creds.read().await.clone()
    } else {
        state.0.resolve_lcu_creds().await
    };
    let is_self = state
        .0
        .connection
        .read()
        .await
        .summoner
        .as_ref()
        .map(|s| s.puuid == puuid)
        .unwrap_or(false);
    let catalog = if local_only {
        Arc::clone(&*state.0.ddragon.read().await)
    } else {
        state.0.ensure_ddragon_loaded(Some(&app)).await.0
    };
    let hex_data = Arc::clone(&*state.0.hex_data.read().await);
    let mut overview = lcu::matches::sync_and_score_player(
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
    .await?;
    overview.ranked_summary = state.0.rank_hydrator.summary(&puuid).await;
    if !local_only && creds.is_some() {
        if is_self {
            state.0.bump_match_db_write_gen();
        }
        if start_index.unwrap_or(0) == 0 {
            schedule_rank_refresh(app, Arc::clone(&state.0), puuid, force_refresh.unwrap_or(false));
        }
    }
    Ok(overview)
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
    game_creation_ms: Option<i64>,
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
        game_creation_ms,
    )
    .await
}

#[tauri::command]
pub async fn save_player_note(
    state: State<'_, ManagedState>,
    puuid: String,
    note: String,
) -> Result<(), String> {
    static NOTES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let storage = Arc::clone(&state.0.storage);
    super::system::ordered_write(&NOTES, move || {
        storage.set_player_note(&puuid, &note, lcu::now_ms() as i64)
    })
    .await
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
    snapshot_meta: Option<AnnualSyncMeta>,
) -> Result<AnnualReportPayload, String> {
    let target_year =
        year.unwrap_or_else(|| lcu::annual_report::current_year_cst(lcu::now_ms() as i64));
    let local_only = cache_only.unwrap_or(false);
    // Reading a local snapshot must never cancel, queue behind or announce the
    // completion of a network sync running in a different report.
    let _sync_guard = if local_only {
        None
    } else {
        let my_epoch = state.0.annual_report_epoch.fetch_add(1, Ordering::AcqRel) + 1;
        state.0.annual_report_cancel.store(true, Ordering::Release);
        let guard = state.0.annual_report_sync_lock.lock().await;
        if state.0.annual_report_epoch.load(Ordering::Acquire) != my_epoch {
            return Err("年度报告请求已被新的查询替代".to_string());
        }
        state.0.annual_report_cancel.store(false, Ordering::Release);
        Some(guard)
    };
    let creds = if local_only { None } else { state.0.resolve_lcu_creds().await };
    let is_self = state
        .0
        .connection
        .read()
        .await
        .summoner
        .as_ref()
        .map(|s| s.puuid == puuid)
        .unwrap_or(false);

    let sync_meta = if let Some(meta) = snapshot_meta.filter(|_| local_only) {
        // Preserve the original sync notice and quota for display only.
        meta
    } else {
        lcu::annual_report::sync_annual_kiwi_matches(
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
            local_only,
        )
        .await
    };

    if !local_only && sync_meta.synced_count > 0 {
        if is_self {
            state.0.bump_match_db_write_gen();
        }
        // A report can backfill the shared KIWI window even with a warm rank cache.
        let _ = app.emit_to(
            "main",
            "matches:auto-synced",
            crate::fsm::MatchesAutoSyncedEvent {
                puuid: puuid.clone(),
                queue_filter: "kiwi".into(),
                synced_new_matches: sync_meta.synced_count,
                channel_used: "sgp".into(),
                timestamp_ms: lcu::now_ms(),
            },
        );
    }

    let (catalog, hex_data) = if local_only {
        (
            Arc::clone(&*state.0.ddragon.read().await),
            Arc::clone(&*state.0.hex_data.read().await),
        )
    } else {
        let (catalog, _) = state.0.ensure_ddragon_loaded(Some(&app)).await;
        let (hex_data, _) = state.0.ensure_hex_data_loaded(false, Some(&app)).await;
        (catalog, hex_data)
    };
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

    if !local_only && creds.is_some() && !report.sync_meta.cancelled && report.overview.games > 0 {
        refresh_range(
            app,
            Arc::clone(&state.0),
            puuid,
            lcu::annual_report::year_range_cst_ms(target_year),
            false,
        );
    }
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
