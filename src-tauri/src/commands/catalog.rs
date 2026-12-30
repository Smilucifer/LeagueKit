use crate::commands::ManagedState;
use crate::lcu;
use crate::sources;
use crate::sources::ddragon::FrontendDDragonCatalog;
use crate::sources::hex101::HexDataSnapshot;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn get_ddragon_meta(
    app: AppHandle,
    state: State<'_, ManagedState>,
) -> Result<FrontendDDragonCatalog, String> {
    let (cat, _) = state.0.ensure_ddragon_loaded(Some(&app)).await;
    Ok(cat.to_frontend_dto())
}

pub fn merge_hex_snapshot(
    existing: &HexDataSnapshot,
    mut loaded: HexDataSnapshot,
    he_ranks: sources::aramkit::HighEloChampionRankings,
) -> HexDataSnapshot {
    // The three 101 requests can fail independently.
    if loaded.catalog.is_empty() && loaded.augments.is_empty() && loaded.heroes.is_empty() {
        loaded.fetched_at_ms = existing.fetched_at_ms;
    }
    if loaded.catalog.is_empty() {
        loaded.catalog.clone_from(&existing.catalog);
    }
    if loaded.augments.is_empty() {
        loaded.augments.clone_from(&existing.augments);
        loaded.dtstatdate.clone_from(&existing.dtstatdate);
    }
    if loaded.heroes.is_empty() {
        loaded.heroes.clone_from(&existing.heroes);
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
pub async fn read_hex_data_snapshot(
    state: State<'_, ManagedState>,
) -> Result<HexDataSnapshot, String> {
    let snapshot = Arc::clone(&*state.0.hex_data.read().await);
    Ok((*snapshot).clone())
}

#[tauri::command]
pub async fn get_hex_data(
    app: AppHandle,
    state: State<'_, ManagedState>,
    force_refresh: Option<bool>,
) -> Result<HexDataSnapshot, String> {
    let force = force_refresh.unwrap_or(false);
    let (snap, _) = state.0.ensure_hex_data_loaded(force, Some(&app)).await;
    if force || state.0.big_data_stages.read().await.by_augment.is_empty() {
        state.0.spawn_big_data_stages_refresh(force);
    }
    Ok((*snap).clone())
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
        let _prio = crate::ocr::BgThreadPriorityGuard::enter();
        lcu::analytics::build_duo_chemistry_report(&storage, &catalog, &target_puuid, &qf)
    })
    .await
    .map_err(|e| format!("车队化学反应计算任务异常: {e}"))
}

#[tauri::command]
pub async fn get_patch_notes(
    app: AppHandle,
    state: State<'_, ManagedState>,
    force_refresh: Option<bool>,
) -> Result<sources::patch_notes::PatchNotesSnapshot, String> {
    let force = force_refresh.unwrap_or(false);
    let snap = state.0.ensure_patch_notes_loaded(force, Some(&app)).await;
    Ok((*snap).clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::hex101::HexHeroRankRow;

    #[test]
    fn partial_hex_refresh_keeps_the_other_rankings() {
        let hero = HexHeroRankRow {
            champion_id: 1,
            rank: 1,
            rank_change: String::new(),
            tier_label: String::new(),
            grade: String::new(),
            win_rate: 0.5,
            pick_rate: 0.1,
            partners: Vec::new(),
        };
        let existing = HexDataSnapshot {
            heroes: vec![hero.clone()],
            ..Default::default()
        };
        let merged = merge_hex_snapshot(
            &existing,
            HexDataSnapshot::default(),
            sources::aramkit::HighEloChampionRankings {
                heroes: vec![hero],
                ..Default::default()
            },
        );
        assert_eq!(merged.high_elo_heroes.len(), 1);
        assert_eq!(merged.heroes.len(), 1);
    }
}
