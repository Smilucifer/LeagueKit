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
pub async fn get_ocr_engine_status() -> Result<ocr::paddle::OcrEngineStatus, String> {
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
        // Emit explicit error directly without starting a 650ms self-erasing watcher
        let ctx = state.0.capture_ocr_context(&app).await;
        let ev = ocr::run_native_augment_ocr(
            None,
            &ctx.hex_data,
            ctx.hero_id,
            ctx.hero_build.as_deref(),
            &ctx.owned_items,
            ctx.tactics.as_ref(),
            &ctx.special_rules,
            ctx.current_round,
            &ctx.big_data,
            &ctx.ddragon,
        );
        let _ = app.emit("ocr:augment-result", &ev);
        return Ok(());
    }
    fsm::spawn_augment_ocr_watcher(app, Arc::clone(&state.0), game_rect, None);
    Ok(())
}

#[tauri::command]
pub async fn toggle_picked_augment(
    app: AppHandle,
    state: State<'_, ManagedState>,
    augment_id: u32,
) -> Result<Vec<u32>, String> {
    let updated = {
        let mut picked = state.0.picked_augments.write().await;
        if let Some(pos) = picked.iter().position(|&id| id == augment_id) {
            picked.remove(pos);
        } else {
            picked.push(augment_id);
        }
        picked.clone()
    };
    state.0.refresh_live_client_advisories(&app).await;
    Ok(updated)
}

#[tauri::command]
pub async fn set_augment_round(
    app: AppHandle,
    state: State<'_, ManagedState>,
    round: Option<u8>,
) -> Result<u8, String> {
    {
        let mut guard = state.0.manual_round.write().await;
        *guard = round.map(|r| r.clamp(1, 6));
    }
    let eff = state.0.current_augment_round().await;
    state.0.refresh_live_client_advisories(&app).await;
    Ok(eff)
}
