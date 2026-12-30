use crate::commands::ManagedState;
use crate::fsm;
use crate::lcu::live::{LiveClientSnapshot, LiveGameSnapshot};
use crate::lcu::GameflowPhase;
use crate::ocr::{self, OcrAugmentResultEvent};
use crate::overlay;
use crate::sources::hex101::HexHeroBuildDetail;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub async fn get_live_game_snapshot(
    state: State<'_, ManagedState>,
) -> Result<LiveGameSnapshot, String> {
    Ok(state.0.live_game.read().await.clone())
}

#[tauri::command]
pub async fn get_live_client_snapshot(
    state: State<'_, ManagedState>,
) -> Result<LiveClientSnapshot, String> {
    Ok(state.0.live_client.read().await.clone())
}

#[tauri::command]
pub async fn get_live_augment_status(
    state: State<'_, ManagedState>,
) -> Result<crate::lcu::live::LiveAugmentStatus, String> {
    Ok(state.0.live_client.read().await.augment_status())
}

#[tauri::command]
pub async fn correct_live_augments(
    app: AppHandle,
    state: State<'_, ManagedState>,
    revision: u64,
    ids: Vec<u32>,
    grants: Vec<fsm::ManualGrant>,
    ignored_sources: Vec<u32>,
) -> Result<(), String> {
    state.0.correct_live_augments(&app, revision, ids, grants, ignored_sources).await
}

#[tauri::command]
pub async fn get_hero_build_detail(
    app: AppHandle,
    state: State<'_, ManagedState>,
    champion_id: i64,
    force_refresh: Option<bool>,
) -> Result<HexHeroBuildDetail, String> {
    let force = force_refresh.unwrap_or(false);
    let detail = state
        .0
        .ensure_hero_build(&app, champion_id, force)
        .await;
    if force && champion_id > 0 {
        state.0.refresh_live_client_advisories(&app).await;
    }
    Ok((*detail).clone())
}

#[tauri::command]
pub async fn refresh_live_game(
    app: AppHandle,
    state: State<'_, ManagedState>,
    force_network: Option<bool>,
) -> Result<(), String> {
    let conn = state.0.connection.read().await.clone();
    if matches!(
        conn.phase,
        GameflowPhase::ChampSelect | GameflowPhase::InProgress
    ) {
        fsm::spawn_live_roster_refresh(
            app,
            Arc::clone(&state.0),
            conn.phase,
            conn.queue_id,
            force_network.unwrap_or(true),
        );
    }
    Ok(())
}

#[tauri::command]
pub async fn get_last_ocr_result(
    state: State<'_, ManagedState>,
) -> Result<Option<OcrAugmentResultEvent>, String> {
    Ok(state.0.last_ocr_result.read().await.clone())
}

#[tauri::command]
pub async fn get_ocr_engine_status(
    app: AppHandle,
    state: State<'_, ManagedState>,
    retry_missing: Option<bool>,
) -> Result<ocr::paddle::OcrEngineStatus, String> {
    // Automatic status polls only trigger init when NO engine is usable (`!is_ready()`), avoiding
    // repeated retries on every Settings tab open when v5 is already live. Explicit user health checks
    // pass `retry_missing = Some(true)` to repair a degraded single-engine state back to v5+v4.
    let needs_init = if retry_missing.unwrap_or(false) {
        !ocr::paddle::is_fully_ready()
    } else {
        !ocr::paddle::is_ready()
    };
    if needs_init {
        if let Some(permit) = ocr::paddle::try_begin_init() {
            let client = state.0.hex_http.clone();
            let ah = app.clone();
            tauri::async_runtime::spawn(async move {
                ocr::paddle::run_init_with_permit(permit, client, move || {
                    let _ = ah.emit(
                        "ocr:engine-status",
                        ocr::paddle::status_snapshot(ocr::icon_match::loaded_template_count()),
                    );
                })
                .await;
            });
        }
    }
    Ok(ocr::paddle::status_snapshot(
        ocr::icon_match::loaded_template_count(),
    ))
}

#[tauri::command]
pub async fn trigger_augment_ocr(
    app: AppHandle,
    state: State<'_, ManagedState>,
) -> Result<(), String> {
    let game_rect = overlay::find_riot_game_client_rect();
    if game_rect.is_none() {
        // Emit explicit error directly without capturing full OCR context or starting a watcher
        let ev = OcrAugmentResultEvent {
            timestamp_ms: crate::lcu::now_ms(),
            elapsed_ms: 0,
            source: "paddle-onnx".to_string(),
            window_found: false,
            hero_champion_id: 0,
            card_count: 3,
            slots: Vec::new(),
            current_round: state.0.current_augment_round().await,
            big_data_matches: 0,
            enemy_summary: None,
            self_archetype_label: None,
            error: Some("未检测到正在运行的英雄联盟对局窗口 (RiotWindowClass)".to_string()),
        };
        let _ = app.emit_to("overlay-augments", "ocr:augment-result", &ev);
        return Ok(());
    }
    fsm::spawn_augment_ocr_watcher(app, Arc::clone(&state.0), game_rect, None);
    Ok(())
}
