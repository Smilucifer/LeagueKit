use crate::commands::ManagedState;
use crate::lcu;
use crate::sources;
use crate::sources::ddragon::FrontendDDragonCatalog;
use crate::sources::hex101::HexDataSnapshot;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn get_ddragon_meta(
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
        drop(guard);
        state.0.bump_catalog_version();
        Ok(dto)
    } else {
        Ok(state.0.ddragon.read().await.to_frontend_dto())
    }
}

pub fn merge_hex_snapshot(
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
pub async fn get_hex_data(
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
        drop(guard);
        state.0.bump_catalog_version();
    }
    Ok(merged)
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalAugmentStatRow {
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
pub struct PersonalAugmentAudit {
    puuid: String,
    scanned_games: usize,
    min_games: usize,
    qualified_count: usize,
    top_best: Vec<PersonalAugmentStatRow>,
    top_traps: Vec<PersonalAugmentStatRow>,
    all_qualified: Vec<PersonalAugmentStatRow>,
}

#[tauri::command]
pub async fn get_personal_augment_audit(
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
pub async fn get_duo_chemistry_report(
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
pub async fn get_patch_notes(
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
