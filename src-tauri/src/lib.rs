pub mod fsm;
pub mod lcu;
pub mod ocr;
pub mod overlay;
pub mod scoring;
pub mod single_instance;
pub mod sources;
pub mod storage;
pub mod tactics;
pub mod updater;

use fsm::AppRuntimeState;
use lcu::live::{LiveClientSnapshot, LiveGameSnapshot};
use lcu::matches::PlayerMatchOverview;
use lcu::{ConnectionSnapshot, GameflowPhase, SummonerBrief};
use ocr::OcrAugmentResultEvent;
use sources::ddragon::FrontendDDragonCatalog;
use sources::hex101::{HexDataSnapshot, HexHeroBuildDetail};
use overlay::hotkeys::HotkeyBindStatus;
use overlay::{HotkeyProbeItem, OverlayLayoutConfig, WindowModeCheck};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tokio::sync::mpsc;

struct ManagedState(Arc<AppRuntimeState>);

#[tauri::command]
async fn get_connection_snapshot(
    state: State<'_, ManagedState>,
) -> Result<ConnectionSnapshot, String> {
    Ok(state.0.connection.read().await.clone())
}

#[tauri::command]
async fn probe_hotkey_conflicts(
    state: State<'_, ManagedState>,
) -> Result<Vec<HotkeyProbeItem>, String> {
    let hk = Arc::clone(&state.0.hotkeys);
    tokio::task::spawn_blocking(move || hk.probe_conflicts())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_hotkey_status(state: State<'_, ManagedState>) -> Result<HotkeyBindStatus, String> {
    let hk = Arc::clone(&state.0.hotkeys);
    tokio::task::spawn_blocking(move || hk.status())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn relaunch_as_admin(
    app: AppHandle,
    state: State<'_, ManagedState>,
) -> Result<(), String> {
    overlay::hotkeys::relaunch_as_admin()?;
    state.0.hotkeys.shutdown();
    overlay::hide_all_overlays(&app);
    app.exit(0);
    Ok(())
}

#[tauri::command]
async fn check_game_window_mode() -> Result<WindowModeCheck, String> {
    tokio::task::spawn_blocking(overlay::check_game_window_mode)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_overlay_layout(
    state: State<'_, ManagedState>,
) -> Result<OverlayLayoutConfig, String> {
    Ok(state.0.layout.read().await.clone())
}

#[tauri::command]
fn get_tactical_rule_catalog() -> Vec<ocr::tactics::TacticalRuleGroupMeta> {
    ocr::tactics::builtin_tactical_rule_catalog()
}

#[tauri::command]
async fn save_overlay_layout(
    app: AppHandle,
    state: State<'_, ManagedState>,
    mut config: OverlayLayoutConfig,
) -> Result<OverlayLayoutConfig, String> {
    overlay::sanitize_layout_config(&mut config);
    overlay::save_layout_config(&config)?;
    {
        let mut guard = state.0.layout.write().await;
        *guard = config.clone();
    }
    state.0.bump_layout_version();
    let bind_status = state
        .0
        .hotkeys
        .rebind(&config.ocr_hotkey, &config.toggle_side_hotkey);
    let _ = app.emit("overlay:layout", &config);
    let _ = app.emit_to("main", "hotkeys:status", &bind_status);
    state.0.refresh_live_client_advisories(&app).await;
    Ok(config)
}

#[tauri::command]
async fn preview_overlays(
    app: AppHandle,
    state: State<'_, ManagedState>,
    seconds: Option<u64>,
    config: Option<OverlayLayoutConfig>,
) -> Result<(), String> {
    state.0.dismiss_augments_watch();
    let secs = seconds.unwrap_or(8).clamp(2, 30);
    let anchor = overlay::find_riot_game_client_rect()
        .unwrap_or_else(|| overlay::primary_monitor_rect(&app));
    let cfg = match config {
        Some(mut live_cfg) => {
            overlay::sanitize_layout_config(&mut live_cfg);
            let _ = app.emit("overlay:layout", &live_cfg);
            live_cfg
        }
        None => state.0.layout.read().await.clone(),
    };

    overlay::hide_overlay(&app, "overlay-draft");
    let mut visible_surfaces = Vec::new();
    if overlay::position_and_show_overlay(&app, "overlay-augments", anchor, &cfg.augments) {
        visible_surfaces.push("overlay-augments".to_string());
    }
    if overlay::position_and_show_overlay(&app, "overlay-death", anchor, &cfg.death) {
        visible_surfaces.push("overlay-death".to_string());
    }
    if overlay::position_and_show_overlay(&app, "overlay-build", anchor, &cfg.build) {
        visible_surfaces.push("overlay-build".to_string());
    }
    if overlay::position_and_show_overlay(&app, "overlay-players", anchor, &cfg.players) {
        visible_surfaces.push("overlay-players".to_string());
    }

    {
        let mut guard = state.0.preview_until.write().await;
        *guard = Some(Instant::now() + Duration::from_secs(secs));
    }
    let phase = state.0.connection.read().await.phase.clone();
    let _ = app.emit_to(
        "main",
        "overlay:state",
        fsm::OverlayStateEvent {
            preview_active: true,
            preview_remaining_sec: secs,
            visible_surfaces,
            phase,
            game_window_found: overlay::find_riot_game_client_rect().is_some(),
            side_overlays_visible: state.0.side_overlays_visible.load(Ordering::Relaxed),
            augments_active: false,
        },
    );
    Ok(())
}

#[tauri::command]
async fn hide_all_overlays(app: AppHandle, state: State<'_, ManagedState>) -> Result<(), String> {
    fsm::cancel_preview_and_hide_all(&app, &state.0).await;
    Ok(())
}

#[tauri::command]
async fn get_ddragon_meta(
    state: State<'_, ManagedState>,
) -> Result<FrontendDDragonCatalog, String> {
    {
        let current = Arc::clone(&*state.0.ddragon.read().await);
        if !current.champions.is_empty() {
            return Ok(current.to_frontend_dto());
        }
    }
    let loaded = sources::ddragon::load_or_fetch_catalog(&state.0.hex_http).await;
    if !loaded.champions.is_empty() {
        let dto = loaded.to_frontend_dto();
        let mut guard = state.0.ddragon.write().await;
        *guard = Arc::new(loaded);
        Ok(dto)
    } else {
        Ok(state.0.ddragon.read().await.to_frontend_dto())
    }
}

fn merge_hex_snapshot(
    existing: &HexDataSnapshot,
    mut loaded: HexDataSnapshot,
    he_ranks: sources::aramkit::HighEloChampionRankings,
) -> HexDataSnapshot {
    // Preserve valid 101 side when only 101 failed transiently
    if loaded.catalog.is_empty() && loaded.augments.is_empty() && !existing.catalog.is_empty() {
        let notice = loaded.notice.clone();
        loaded = existing.clone();
        loaded.notice = notice;
    }
    // Preserve valid high-Elo champion rankings when only aramkit failed transiently
    if !he_ranks.heroes.is_empty() {
        loaded.high_elo_heroes = he_ranks.heroes;
        if !he_ranks.version.is_empty() {
            loaded.high_elo_version = Some(he_ranks.version);
        }
    } else if !existing.high_elo_heroes.is_empty() {
        loaded.high_elo_heroes = existing.high_elo_heroes.clone();
        loaded.high_elo_version = existing.high_elo_version.clone();
    }
    loaded
}

#[tauri::command]
async fn get_hex_data(
    state: State<'_, ManagedState>,
    force_refresh: Option<bool>,
) -> Result<HexDataSnapshot, String> {
    let force = force_refresh.unwrap_or(false);
    if !force {
        let current = Arc::clone(&*state.0.hex_data.read().await);
        if !current.augments.is_empty() && !current.high_elo_heroes.is_empty() {
            return Ok((*current).clone());
        }
    }
    let (loaded, he_ranks) = tokio::join!(
        sources::hex101::load_or_fetch_hex_data(&state.0.hex_http, force),
        sources::aramkit::load_or_fetch_high_elo_champion_rankings(&state.0.hex_http, force)
    );
    if force || state.0.big_data_stages.read().await.by_augment.is_empty() {
        let st = Arc::clone(&state.0);
        tauri::async_runtime::spawn(async move {
            let bd = sources::aramkit::load_or_fetch_bigdata_stages(&st.hex_http, force).await;
            if !bd.by_augment.is_empty() {
                let mut guard = st.big_data_stages.write().await;
                *guard = Arc::new(bd);
            }
        });
    }
    let existing = Arc::clone(&*state.0.hex_data.read().await);
    let merged = merge_hex_snapshot(&existing, loaded, he_ranks);
    if !merged.catalog.is_empty()
        || !merged.augments.is_empty()
        || !merged.high_elo_heroes.is_empty()
    {
        let mut guard = state.0.hex_data.write().await;
        *guard = Arc::new(merged.clone());
    }
    Ok(merged)
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct PersonalAugmentStatRow {
    augment_id: u32,
    name: String,
    level: String,
    level_zh: String,
    icon_url: String,
    games: usize,
    wins: usize,
    losses: usize,
    win_rate: f64,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct PersonalAugmentAudit {
    puuid: String,
    scanned_games: usize,
    min_games: usize,
    qualified_count: usize,
    top_best: Vec<PersonalAugmentStatRow>,
    top_traps: Vec<PersonalAugmentStatRow>,
    all_qualified: Vec<PersonalAugmentStatRow>,
}

#[tauri::command]
async fn get_personal_augment_audit(
    state: State<'_, ManagedState>,
    puuid: Option<String>,
    min_games: Option<usize>,
) -> Result<PersonalAugmentAudit, String> {
    let min_g = min_games.unwrap_or(5).max(1);
    let target_puuid = match puuid
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        Some(p) => p,
        None => state
            .0
            .connection
            .read()
            .await
            .summoner
            .as_ref()
            .map(|s| s.puuid.trim().to_string())
            .unwrap_or_default(),
    };
    if target_puuid.is_empty() {
        return Ok(PersonalAugmentAudit {
            puuid: String::new(),
            scanned_games: 0,
            min_games: min_g,
            qualified_count: 0,
            top_best: Vec::new(),
            top_traps: Vec::new(),
            all_qualified: Vec::new(),
        });
    }

    let storage = Arc::clone(&state.0.storage);
    let hex_data = Arc::clone(&*state.0.hex_data.read().await);
    let puuid_for_task = target_puuid.clone();

    tokio::task::spawn_blocking(move || {
        let matches = storage.list_player_matches(&puuid_for_task, &[2400, 3270], 600)?;

        let mut scanned_games = 0usize;
        let mut agg: std::collections::HashMap<u32, (usize, usize)> = std::collections::HashMap::new();
        for m in &matches {
            // Align with project-wide remake cutoff (< 300s)
            if m.game_duration_sec < 300 {
                continue;
            }
            let Some(me) = m.participants.iter().find(|p| p.puuid == puuid_for_task) else {
                continue;
            };
            let mut seen = std::collections::HashSet::new();
            let mut has_any = false;
            for &aid in &me.augments {
                if aid == 0 || !seen.insert(aid) {
                    continue;
                }
                has_any = true;
                let entry = agg.entry(aid).or_insert((0, 0));
                entry.0 += 1;
                if me.win {
                    entry.1 += 1;
                }
            }
            if has_any {
                scanned_games += 1;
            }
        }

        let mut rows: Vec<PersonalAugmentStatRow> = agg
            .into_iter()
            .filter(|(_, (games, _))| *games >= min_g)
            .map(|(aid, (games, wins))| {
                let meta = hex_data.catalog.get(&aid);
                PersonalAugmentStatRow {
                    augment_id: aid,
                    name: meta
                        .map(|m| m.name.clone())
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| format!("强化 #{aid}")),
                    level: meta.map(|m| m.level.clone()).unwrap_or_default(),
                    level_zh: meta
                        .map(|m| m.level_zh.clone())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "强化".to_string()),
                    icon_url: meta.map(|m| m.icon_url.clone()).unwrap_or_default(),
                    games,
                    wins,
                    losses: games.saturating_sub(wins),
                    win_rate: (wins as f64) / (games as f64),
                }
            })
            .collect();

        rows.sort_by(|a, b| {
            b.win_rate
                .total_cmp(&a.win_rate)
                .then_with(|| b.games.cmp(&a.games))
                .then_with(|| a.augment_id.cmp(&b.augment_id))
        });
        let qualified_count = rows.len();
        let top_best: Vec<PersonalAugmentStatRow> = rows
            .iter()
            .filter(|r| r.win_rate >= 0.50)
            .take(5)
            .cloned()
            .collect();
        let best_ids: std::collections::HashSet<u32> =
            top_best.iter().map(|r| r.augment_id).collect();
        let mut trap_candidates: Vec<PersonalAugmentStatRow> = rows
            .iter()
            .filter(|r| !best_ids.contains(&r.augment_id) && r.win_rate < 0.50)
            .cloned()
            .collect();
        trap_candidates.sort_by(|a, b| {
            a.win_rate
                .total_cmp(&b.win_rate)
                .then_with(|| b.games.cmp(&a.games))
                .then_with(|| a.augment_id.cmp(&b.augment_id))
        });
        let top_traps: Vec<PersonalAugmentStatRow> = trap_candidates.into_iter().take(5).collect();

        Ok::<PersonalAugmentAudit, String>(PersonalAugmentAudit {
            puuid: puuid_for_task,
            scanned_games,
            min_games: min_g,
            qualified_count,
            top_best,
            top_traps,
            all_qualified: rows,
        })
    })
    .await
    .map_err(|e| format!("个人符文审计任务异常: {e}"))?
}

#[tauri::command]
async fn get_duo_chemistry_report(
    state: State<'_, ManagedState>,
    puuid: Option<String>,
    queue_filter: Option<String>,
) -> Result<lcu::analytics::DuoChemistryReport, String> {
    let target_puuid = match puuid.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        Some(p) => p,
        None => state
            .0
            .connection
            .read()
            .await
            .summoner
            .as_ref()
            .map(|s| s.puuid.clone())
            .unwrap_or_default(),
    };
    let qf = queue_filter
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "kiwi".to_string());
    if target_puuid.is_empty() {
        return Ok(lcu::analytics::DuoChemistryReport {
            puuid: String::new(),
            queue_filter: qf,
            ..Default::default()
        });
    }
    let storage = Arc::clone(&state.0.storage);
    let catalog = Arc::clone(&*state.0.ddragon.read().await);
    tokio::task::spawn_blocking(move || {
        lcu::analytics::build_duo_chemistry_report(&storage, &catalog, &target_puuid, &qf)
    })
    .await
    .map_err(|e| format!("车队化学反应计算任务异常: {e}"))
}

#[tauri::command]
async fn get_patch_notes(
    state: State<'_, ManagedState>,
    force_refresh: Option<bool>,
) -> Result<sources::patch_notes::PatchNotesSnapshot, String> {
    let force = force_refresh.unwrap_or(false);
    if !force {
        let cur = Arc::clone(&*state.0.patch_notes.read().await);
        if !cur.patch_version.is_empty() && (!cur.champions.is_empty() || !cur.augments.is_empty()) {
            return Ok((*cur).clone());
        }
    }
    let dd = Arc::clone(&*state.0.ddragon.read().await);
    let hex = Arc::clone(&*state.0.hex_data.read().await);
    let snap = sources::patch_notes::load_or_fetch_patch_notes(
        &state.0.sgp_http,
        &dd,
        &hex.catalog,
        force,
    )
    .await;
    if !snap.champions.is_empty() || !snap.augments.is_empty() {
        let mut guard = state.0.patch_notes.write().await;
        *guard = Arc::new(snap.clone());
    }
    Ok(snap)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn sync_player_matches(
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
                arc
            } else {
                cur
            }
        } else {
            cur
        }
    };
    let hex_data = Arc::clone(&*state.0.hex_data.read().await);
    lcu::matches::sync_and_score_player(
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
    .await
}

#[tauri::command]
async fn lookup_summoner(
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
async fn get_match_timeline(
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
async fn save_player_note(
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
async fn get_live_game_snapshot(
    state: State<'_, ManagedState>,
) -> Result<LiveGameSnapshot, String> {
    Ok(state.0.live_game.read().await.clone())
}

#[tauri::command]
async fn get_live_client_snapshot(
    state: State<'_, ManagedState>,
) -> Result<LiveClientSnapshot, String> {
    Ok(state.0.live_client.read().await.clone())
}

#[tauri::command]
async fn get_hero_build_detail(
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
async fn refresh_live_game(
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
async fn get_last_ocr_result(
    state: State<'_, ManagedState>,
) -> Result<Option<OcrAugmentResultEvent>, String> {
    Ok(state.0.last_ocr_result.read().await.clone())
}

#[tauri::command]
async fn get_ocr_engine_status() -> Result<ocr::paddle::OcrEngineStatus, String> {
    Ok(ocr::paddle::status_snapshot(
        ocr::icon_match::loaded_template_count(),
    ))
}

#[tauri::command]
async fn check_app_update(
    state: State<'_, ManagedState>,
) -> Result<updater::UpdateCheckResult, String> {
    Ok(updater::check_for_updates(&state.0.hex_http).await)
}

#[tauri::command]
async fn get_remote_changelog(
    state: State<'_, ManagedState>,
) -> Result<Option<Vec<updater::ChangelogEntry>>, String> {
    Ok(updater::fetch_remote_changelog(&state.0.hex_http).await)
}

#[tauri::command]
async fn install_app_update(
    app: AppHandle,
    state: State<'_, ManagedState>,
    info: Option<updater::UpdateCheckResult>,
) -> Result<(), String> {
    let target = match info {
        Some(i) if i.update_available && i.expected_sha256.is_some() => i,
        _ => updater::check_for_updates(&state.0.hex_http).await,
    };
    updater::download_and_prepare_update(&app, &state.0.hex_http, &target).await?;
    // Gracefully release global hotkeys and overlays so the silent NSIS handoff script can overwrite & relaunch
    state.0.hotkeys.shutdown();
    overlay::hide_all_overlays(&app);
    tokio::time::sleep(Duration::from_millis(200)).await;
    app.exit(0);
    Ok(())
}

#[tauri::command]
async fn trigger_augment_ocr(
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
async fn toggle_picked_augment(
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
async fn set_augment_round(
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

/// Hidden-until-ready reveal: main window starts invisible and only shows once Vue finishes mounting.
#[tauri::command]
fn frontend_ready(app: AppHandle, state: State<'_, ManagedState>) {
    state.0.frontend_booted.store(true, Ordering::Release);
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.set_focus();
    }
}

fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, "show", "打开 LeagueKit 主窗口", true, None::<&str>)?;
    let hide_ov = MenuItem::with_id(app, "hide-overlays", "立即隐藏全部悬浮窗", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "彻底退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &hide_ov, &quit_item])?;

    let mut builder = TrayIconBuilder::with_id("leaguekit-tray")
        .menu(&menu)
        .tooltip(concat!("LeagueKit v", env!("CARGO_PKG_VERSION")))
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.unminimize();
                    let _ = win.set_focus();
                }
            }
            "hide-overlays" => {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(managed) = handle.try_state::<ManagedState>() {
                        fsm::cancel_preview_and_hide_all(&handle, &managed.0).await;
                    } else {
                        overlay::hide_all_overlays(&handle);
                    }
                });
            }
            "quit" => {
                if let Some(managed) = app.try_state::<ManagedState>() {
                    managed.0.hotkeys.shutdown();
                }
                overlay::hide_all_overlays(app);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.unminimize();
                    let _ = win.set_focus();
                }
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .try_init();

    let (hotkey_tx, hotkey_rx) = mpsc::unbounded_channel();
    let runtime = Arc::new(AppRuntimeState::new(hotkey_tx));
    let runtime_for_setup = Arc::clone(&runtime);
    let mut hotkey_rx_opt = Some(hotkey_rx);

    tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol("lkicon", |_ctx, req, responder| {
            let uri = req.uri().to_string();
            tauri::async_runtime::spawn(async move {
                let resp = match sources::icon_cache::extract_target_url(&uri) {
                    Some(target) => match sources::icon_cache::load_or_fetch_icon(&target).await {
                        Ok((bytes, mime)) => tauri::http::Response::builder()
                            .status(200)
                            .header("Content-Type", mime)
                            .header("Cache-Control", "public, max-age=604800, immutable")
                            .header("Access-Control-Allow-Origin", "*")
                            .body(bytes)
                            .unwrap_or_default(),
                        Err((status, msg)) => tauri::http::Response::builder()
                            .status(status)
                            .header("Access-Control-Allow-Origin", "*")
                            .body(msg.into_bytes())
                            .unwrap_or_default(),
                    },
                    None => tauri::http::Response::builder()
                        .status(400)
                        .header("Access-Control-Allow-Origin", "*")
                        .body(b"missing u query param".to_vec())
                        .unwrap_or_default(),
                };
                responder.respond(resp);
            });
        })
        .manage(ManagedState(runtime))
        .setup(move |app| {
            overlay::configure_all_overlays(app.handle());
            if let Err(e) = setup_tray(app) {
                tracing::error!("Failed to initialize system tray: {e}");
            }
            if let Some(rx) = hotkey_rx_opt.take() {
                fsm::spawn_fsm_loop(app.handle().clone(), Arc::clone(&runtime_for_setup), rx);
            }

            // Preload Data Dragon, 101/gtimg KIWI, and High-Elo per-stage big-data independently
            // so a slow CDN never blocks already-cached local catalogs, and empty failures never overwrite valid cache.
            {
                let st = Arc::clone(&runtime_for_setup);
                let ah = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let dd_cat = sources::ddragon::load_or_fetch_catalog(&st.hex_http).await;
                    if !dd_cat.champions.is_empty() {
                        let ver = dd_cat.version.clone();
                        let mut guard = st.ddragon.write().await;
                        *guard = Arc::new(dd_cat);
                        drop(guard);
                        let _ = ah.emit("ddragon:ready", &ver);
                    }
                });
            }
            {
                let st = Arc::clone(&runtime_for_setup);
                let ah = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let (loaded_hex, he_ranks) = tokio::join!(
                        sources::hex101::load_or_fetch_hex_data(&st.hex_http, false),
                        sources::aramkit::load_or_fetch_high_elo_champion_rankings(&st.hex_http, false)
                    );
                    let existing = Arc::clone(&*st.hex_data.read().await);
                    let hex_snap = merge_hex_snapshot(&existing, loaded_hex, he_ranks);
                    if !hex_snap.catalog.is_empty()
                        || !hex_snap.augments.is_empty()
                        || !hex_snap.high_elo_heroes.is_empty()
                    {
                        let catalog_for_icons = hex_snap.catalog.clone();
                        let mut guard = st.hex_data.write().await;
                        *guard = Arc::new(hex_snap);
                        drop(guard);
                        let _ = ah.emit("hexdata:ready", true);

                        if !catalog_for_icons.is_empty() {
                            // Build or load official large_Icon 32x32 template cache for Channel 2 OCR recovery
                            let http_icons = st.hex_http.clone();
                            let ah_icons = ah.clone();
                            tauri::async_runtime::spawn(async move {
                                ocr::icon_match::ensure_templates_ready(http_icons, catalog_for_icons).await;
                                let _ = ah_icons.emit(
                                    "ocr:engine-status",
                                    ocr::paddle::status_snapshot(ocr::icon_match::loaded_template_count()),
                                );
                            });
                        }
                    }
                });
            }
            // Non-blocking startup initialization for pure-Rust PaddleOCR v4 ONNX engine
            // (downloads official Apache-2.0 model on first launch; seamlessly uses WinRT fallback until ready)
            {
                let st = Arc::clone(&runtime_for_setup);
                let ah = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    ocr::paddle::ensure_initialized(st.hex_http.clone()).await;
                    let _ = ah.emit(
                        "ocr:engine-status",
                        ocr::paddle::status_snapshot(ocr::icon_match::loaded_template_count()),
                    );
                });
            }
            // One-shot silent startup update check (5s delayed; never auto-installs without user click)
            {
                let st = Arc::clone(&runtime_for_setup);
                let ah = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    let info = updater::check_for_updates(&st.hex_http).await;
                    if info.update_available {
                        let _ = ah.emit("updater:available", &info);
                    }
                });
            }
            {
                let st = Arc::clone(&runtime_for_setup);
                let ah = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    // Wait up to 8s for DDragon + 101 catalog to be populated so Chinese names map cleanly to IDs
                    for _ in 0..32 {
                        let dd_ready = !st.ddragon.read().await.champions.is_empty();
                        let hex_ready = !st.hex_data.read().await.catalog.is_empty();
                        if dd_ready && hex_ready {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(250)).await;
                    }
                    let dd = Arc::clone(&*st.ddragon.read().await);
                    let hex = Arc::clone(&*st.hex_data.read().await);
                    let snap = sources::patch_notes::load_or_fetch_patch_notes(
                        &st.sgp_http,
                        &dd,
                        &hex.catalog,
                        false,
                    )
                    .await;
                    if !snap.champions.is_empty() || !snap.augments.is_empty() {
                        let mut guard = st.patch_notes.write().await;
                        *guard = Arc::new(snap.clone());
                        drop(guard);
                        let _ = ah.emit("patchnotes:ready", &snap);
                    }
                });
            }
            {
                let st = Arc::clone(&runtime_for_setup);
                tauri::async_runtime::spawn(async move {
                    let bd_stages =
                        sources::aramkit::load_or_fetch_bigdata_stages(&st.hex_http, false).await;
                    if !bd_stages.by_augment.is_empty() {
                        let mut guard = st.big_data_stages.write().await;
                        *guard = Arc::new(bd_stages);
                    }
                });
            }
            // Non-blocking initial Game.cfg window mode advisory for tray tooltip
            {
                let ah = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Ok(check) = tokio::task::spawn_blocking(overlay::check_game_window_mode).await {
                        if check.found && !check.overlay_compatible {
                            if let Some(tray) = ah.tray_by_id("leaguekit-tray") {
                                let _ = tray.set_tooltip(Some(concat!(
                                    "LeagueKit v",
                                    env!("CARGO_PKG_VERSION"),
                                    " · 警告：游戏为全屏独占，请切无边框以显示悬浮窗"
                                )));
                            }
                        }
                    }
                });
            }

            // Fallback reveal in case frontend_ready IPC is delayed
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(1800)).await;
                if let Some(win) = handle.get_webview_window("main") {
                    if !win.is_visible().unwrap_or(true) {
                        let _ = win.show();
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    // Close button on main window retreats to system tray instead of exiting
                    api.prevent_close();
                    let _ = window.hide();
                } else if overlay::OVERLAY_LABELS.contains(&window.label()) {
                    // Never destroy overlay HWNDs; move off-screen to (-32000, -32000) and hide
                    api.prevent_close();
                    overlay::hide_overlay(window.app_handle(), window.label());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_connection_snapshot,
            probe_hotkey_conflicts,
            get_hotkey_status,
            relaunch_as_admin,
            check_game_window_mode,
            get_overlay_layout,
            get_tactical_rule_catalog,
            save_overlay_layout,
            preview_overlays,
            hide_all_overlays,
            get_ddragon_meta,
            get_hex_data,
            get_personal_augment_audit,
            get_duo_chemistry_report,
            get_patch_notes,
            sync_player_matches,
            get_match_timeline,
            lookup_summoner,
            save_player_note,
            get_live_game_snapshot,
            get_live_client_snapshot,
            get_hero_build_detail,
            refresh_live_game,
            get_last_ocr_result,
            get_ocr_engine_status,
            check_app_update,
            get_remote_changelog,
            install_app_update,
            trigger_augment_ocr,
            toggle_picked_augment,
            set_augment_round,
            frontend_ready,
        ])
        .run(tauri::generate_context!())
        .expect("error while running LeagueKit tauri application");
}
