use super::{AppRuntimeState, MatchesAutoSyncedEvent};
use crate::lcu::{self, GameflowPhase};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

pub(super) const POST_GAME_CONTEXT_MAX_AGE_MS: u64 = 3 * 60 * 60 * 1000;
const POST_GAME_SYNC_DELAYS_SECS: [u64; 4] = [4, 6, 10, 15];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ActiveMatchContext {
    pub(super) puuid: Option<String>,
    pub(super) queue_id: Option<i64>,
    pub(super) game_id: Option<i64>,
    pub(super) first_seen_in_progress_ms: u64,
    pub(super) last_seen_in_progress_ms: u64,
}

impl ActiveMatchContext {
    fn stored_queue(
        &self,
        storage: &crate::storage::MatchStorage,
        puuid: &str,
        platform: Option<&str>,
    ) -> Result<Option<i64>, String> {
        let queue = self.queue_id.filter(|q| *q > 0);
        let recent = storage.list_player_matches(puuid, &[], 8)?;
        let mut candidates = recent.iter().filter(|m| {
            if !m.participants.iter().any(|p| p.puuid == puuid) {
                return false;
            }
            if let Some(expected) = platform {
                let key = m.match_key();
                if !key.split_once('_').is_some_and(|(region, _)| region.eq_ignore_ascii_case(expected)) {
                    return false;
                }
            }
            // Queue IDs are hints when the game ID is known. Keep the time
            // check even for exact IDs, which may recur on a different shard.
            if self.game_id.is_some_and(|id| m.game_id != id)
                || (self.game_id.is_none() && queue != Some(m.queue_id))
            {
                return false;
            }
            let grace = if self.game_id.is_some() { 120_000 } else { 0 };
            let start = m.game_creation_ms.max(0) as u64;
            let end = start.saturating_add(u64::from(m.game_duration_sec) * 1000);
            start > 0
                && start <= self.first_seen_in_progress_ms.saturating_add(30_000)
                && end.saturating_add(grace) >= self.last_seen_in_progress_ms
        });
        let target = candidates.next();
        Ok(target.filter(|_| candidates.next().is_none()).map(|m| m.queue_id))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PostGameSyncAction {
    None,
    CancelPending,
    TriggerSync(ActiveMatchContext),
}

/// Pure phase tracker ensuring each completed `InProgress` match triggers at most one
/// post-game match-history sync even across `WaitingForStats -> EndOfGame -> Lobby` cascades.
#[derive(Debug, Default)]
pub(super) struct PostGameSyncTracker {
    active_match: Option<ActiveMatchContext>,
}

impl PostGameSyncTracker {
    pub(super) fn observe(
        &mut self,
        phase: &GameflowPhase,
        puuid: Option<&str>,
        queue_id: Option<i64>,
        game_id: Option<i64>,
        now_ms: u64,
    ) -> PostGameSyncAction {
        let clean_puuid = puuid.map(str::trim).filter(|s| !s.is_empty());
        let queue_id = queue_id.filter(|id| *id > 0);
        let game_id = game_id.filter(|id| *id > 0);
        if let Some(active) = &self.active_match {
            let account_changed = matches!((active.puuid.as_deref(), clean_puuid),
                (Some(old), Some(new)) if old != new);
            let new_game = *phase == GameflowPhase::InProgress
                && matches!((active.game_id, game_id), (Some(old), Some(new)) if old != new);
            if account_changed || new_game {
                self.active_match = None;
            }
        }

        match phase {
            GameflowPhase::InProgress => {
                let was_active = self.active_match.is_some();
                match self.active_match.as_mut() {
                    Some(ctx) => {
                        if let Some(p) = clean_puuid {
                            if ctx.puuid.as_deref() != Some(p) {
                                ctx.puuid = Some(p.to_owned());
                            }
                        }
                        if queue_id.is_some() {
                            ctx.queue_id = queue_id;
                        }
                        ctx.game_id = game_id.or(ctx.game_id);
                        ctx.last_seen_in_progress_ms = now_ms;
                    }
                    None => {
                        self.active_match = Some(ActiveMatchContext {
                            puuid: clean_puuid.map(ToOwned::to_owned),
                            queue_id,
                            game_id,
                            first_seen_in_progress_ms: now_ms,
                            last_seen_in_progress_ms: now_ms,
                        });
                    }
                }
                if was_active {
                    PostGameSyncAction::None
                } else {
                    PostGameSyncAction::CancelPending
                }
            }
            GameflowPhase::WaitingForStats
            | GameflowPhase::EndOfGame
            | GameflowPhase::Lobby
            | GameflowPhase::None
            | GameflowPhase::Matchmaking
            | GameflowPhase::ReadyCheck => {
                let Some(mut ctx) = self.active_match.take() else {
                    return PostGameSyncAction::None;
                };
                if now_ms.saturating_sub(ctx.last_seen_in_progress_ms)
                    > POST_GAME_CONTEXT_MAX_AGE_MS
                {
                    return PostGameSyncAction::None;
                }
                if ctx.puuid.is_none() {
                    if let Some(p) = clean_puuid {
                        ctx.puuid = Some(p.to_owned());
                    }
                }
                if ctx.queue_id.is_none() && queue_id.is_some() {
                    ctx.queue_id = queue_id;
                }
                PostGameSyncAction::TriggerSync(ctx)
            }
            GameflowPhase::ChampSelect => {
                // Entering a brand-new champ select clears any stale unconsumed match context
                // without aborting an already-running background post-game sync from the prior game.
                self.active_match = None;
                PostGameSyncAction::None
            }
            GameflowPhase::Disconnected | GameflowPhase::Unknown => {
                // Preserve context across brief client hiccups / reconnects.
                PostGameSyncAction::None
            }
        }
    }
}

pub(super) fn spawn_post_game_match_sync(
    app: AppHandle,
    state: Arc<AppRuntimeState>,
    ctx: ActiveMatchContext,
) {
    let my_gen = state
        .post_game_sync_gen
        .fetch_add(1, Ordering::SeqCst)
        .wrapping_add(1);
    let primary_filter = lcu::matches::queue_filter_for_queue_id(ctx.queue_id);

    tauri::async_runtime::spawn(async move {
        let mut target_puuid = ctx.puuid.clone();
        let total_attempts = POST_GAME_SYNC_DELAYS_SECS.len();

        for (idx, delay_secs) in POST_GAME_SYNC_DELAYS_SECS.iter().enumerate() {
            tokio::time::sleep(Duration::from_secs(*delay_secs)).await;
            if state.post_game_sync_gen.load(Ordering::SeqCst) != my_gen {
                return;
            }

            {
                let conn = state.connection.read().await;
                let Some(current) = conn
                    .summoner
                    .as_ref()
                    .filter(|s| !s.puuid.trim().is_empty())
                else {
                    continue;
                };
                if target_puuid.as_ref().is_some_and(|p| *p != current.puuid) {
                    return;
                }
                target_puuid.get_or_insert_with(|| current.puuid.clone());
            }
            let Some(ref puuid) = target_puuid else {
                continue;
            };
            let Some(creds) = state.resolve_lcu_creds().await else {
                continue;
            };

            // On the final fallback attempt, broaden to "all" if the primary queue tag found nothing
            // so newly introduced or misreported queue IDs are still captured.
            let attempt_filter = if idx + 1 == total_attempts && primary_filter != "all" {
                "all"
            } else {
                primary_filter
            };

            match lcu::matches::sync_latest_matches_to_storage(
                &state.lcu_http,
                &state.sgp_http,
                &state.sgp_cursors,
                &creds,
                &state.storage,
                puuid,
                attempt_filter,
            )
            .await
            {
                Ok(lcu::matches::LatestMatchesSync {
                    synced_new_matches, channel_used, platform_id,
                }) => {
                    let target = ctx.clone();
                    let player = puuid.clone();
                    let storage = Arc::clone(&state.storage);
                    let stored_queue = match tokio::task::spawn_blocking(move || {
                        target.stored_queue(&storage, &player, platform_id.as_deref())
                    })
                    .await
                    {
                        Ok(Ok(queue)) => queue,
                        _ => None,
                    };
                    let completed = stored_queue.is_some();
                    if state.post_game_sync_gen.load(Ordering::SeqCst) != my_gen {
                        return;
                    }
                    // Another writer may have saved the target while this request was
                    // running. Notify readers even when this batch changed zero rows.
                    if synced_new_matches > 0 || completed {
                        // Invalidate and quietly re-warm personal augment RAM cache in lobby/post-game
                        state.match_db_write_gen.fetch_add(1, Ordering::SeqCst);
                        {
                            let st_warm = Arc::clone(&state);
                            let p_warm = puuid.clone();
                            tauri::async_runtime::spawn(async move {
                                let _ = st_warm.get_personal_augment_map_cached(&p_warm).await;
                            });
                        }
                        tracing::info!(
                            "Post-game auto-sync stored {} new match(es) for {} (filter={}, channel={}, attempt={}/{})",
                            synced_new_matches,
                            puuid,
                            attempt_filter,
                            channel_used,
                            idx + 1,
                            total_attempts
                        );
                        let stored_filter = lcu::matches::queue_filter_for_queue_id(stored_queue);
                        let notify_filter = if completed && stored_filter != attempt_filter {
                            "all"
                        } else {
                            attempt_filter
                        };
                        let _ = app.emit(
                            "matches:auto-synced",
                            MatchesAutoSyncedEvent {
                                puuid: puuid.clone(),
                                queue_filter: notify_filter.to_string(),
                                synced_new_matches,
                                channel_used,
                                timestamp_ms: lcu::now_ms(),
                            },
                        );
                        crate::commands::matches::schedule_rank_refresh(
                            app.clone(),
                            Arc::clone(&state),
                            puuid.clone(),
                            stored_filter == "ranked",
                        );
                    }
                    if completed {
                        return;
                    }
                    tracing::debug!(
                        "Post-game auto-sync attempt {}/{} still missing the completed game (filter={})",
                        idx + 1,
                        total_attempts,
                        attempt_filter
                    );
                }
                Err(e) => {
                    tracing::debug!(
                        "Post-game auto-sync attempt {}/{} failed (filter={}): {}",
                        idx + 1,
                        total_attempts,
                        attempt_filter,
                        e
                    );
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::MatchStorage;

    #[test]
    fn stored_ranked_queue_can_correct_session_metadata_but_not_cross_shards() {
        let db = MatchStorage::open_in_memory().unwrap();
        let mut ctx = ActiveMatchContext {
            puuid: Some("me".into()),
            queue_id: Some(450),
            game_id: Some(42),
            first_seen_in_progress_ms: 1_780_000_000_000,
            last_seen_in_progress_ms: 1_780_000_600_000,
        };
        let insert = |platform: &str, when: i64, queue: i64| {
            let games = serde_json::json!({"games": [{"json": {
                "gameId": 42, "queueId": queue, "platformId": platform,
                "gameCreation": when, "gameDuration": 700,
                "participants": [{"puuid": "me", "championId": 1, "teamId": 100,
                    "win": true, "kills": 1, "deaths": 0, "assists": 2}]
            }}]});
            let game = &lcu::matches::parse_sgp_match_history(&games)[0];
            db.upsert_match(game, 1_780_000_800_000).unwrap();
        };
        insert("HN10", 1_780_000_000_000, 450);
        insert("HN1", 1_700_000_000_000, 420);
        assert_eq!(ctx.stored_queue(&db, "me", Some("HN1")).unwrap(), None);
        insert("HN1", 1_780_000_000_000, 420);
        for hint in [Some(450), Some(0), None] {
            ctx.queue_id = hint;
            assert_eq!(ctx.stored_queue(&db, "me", Some("hn1")).unwrap(), Some(420));
            assert_eq!(ctx.stored_queue(&db, "me", None).unwrap(), None);
        }
        ctx.game_id = None;
        ctx.queue_id = Some(450);
        assert_eq!(ctx.stored_queue(&db, "me", Some("HN1")).unwrap(), None);
    }

    #[test]
    fn older_backfill_does_not_complete_post_game_sync() {
        let db = MatchStorage::open_in_memory().unwrap();
        const BASE: i64 = 1_780_000_000_000;
        let mut context = ActiveMatchContext {
            puuid: Some("me".into()),
            queue_id: Some(2400),
            game_id: Some(123),
            first_seen_in_progress_ms: BASE as u64 + 2_000_000,
            last_seen_in_progress_ms: BASE as u64 + 2_600_000,
        };
        let insert = |id, player: &str, queue, creation: i64| {
            let games = serde_json::json!({"games": [{"json": {
                "gameId": id, "queueId": queue, "platformId": "HN1",
                "gameCreation": BASE + creation, "gameDuration": 700,
                "participants": [{"puuid": player, "championId": 1, "teamId": 100,
                    "win": true, "kills": 1, "deaths": 0, "assists": 2}]
            }}]});
            let parsed = lcu::matches::parse_sgp_match_history(&games);
            assert_eq!(
                db.upsert_match(&parsed[0], 3_000_000).unwrap(),
                crate::storage::UpsertOutcome::Inserted
            );
        };
        insert(120, "me", 2400, 1_000_000);
        insert(121, "me", 3270, 2_000_000);
        insert(122, "other", 2400, 2_000_000);
        assert_eq!(context.stored_queue(&db, "me", None).unwrap(), None);
        context.game_id = None;
        assert_eq!(context.stored_queue(&db, "me", None).unwrap(), None);
        insert(123, "me", 2400, 1_950_000);
        assert_eq!(context.stored_queue(&db, "me", None).unwrap(), Some(2400));
        context.game_id = Some(124);
        assert_eq!(context.stored_queue(&db, "me", None).unwrap(), None);
        context.game_id = Some(123);
        assert_eq!(context.stored_queue(&db, "me", None).unwrap(), Some(2400));

        // LCU may only provide the game ID while in progress.
        context.queue_id = None;
        for (id, queue) in [(124, 420), (125, 440)] {
            context.game_id = Some(id);
            insert(id, "me", queue, 2_000_000);
            let stored = context.stored_queue(&db, "me", None).unwrap();
            assert_eq!(stored, Some(queue));
            assert_eq!(lcu::matches::queue_filter_for_queue_id(stored), "ranked");
        }
    }
}
