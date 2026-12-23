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
    pub(super) last_seen_in_progress_ms: u64,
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
        now_ms: u64,
    ) -> PostGameSyncAction {
        let clean_puuid = puuid.map(str::trim).filter(|s| !s.is_empty());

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
                        ctx.last_seen_in_progress_ms = now_ms;
                    }
                    None => {
                        self.active_match = Some(ActiveMatchContext {
                            puuid: clean_puuid.map(ToOwned::to_owned),
                            queue_id,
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
                if now_ms.saturating_sub(ctx.last_seen_in_progress_ms) > POST_GAME_CONTEXT_MAX_AGE_MS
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
        let mut target_puuid = ctx.puuid;
        let total_attempts = POST_GAME_SYNC_DELAYS_SECS.len();

        for (idx, delay_secs) in POST_GAME_SYNC_DELAYS_SECS.iter().enumerate() {
            tokio::time::sleep(Duration::from_secs(*delay_secs)).await;
            if state.post_game_sync_gen.load(Ordering::SeqCst) != my_gen {
                return;
            }

            if target_puuid.is_none() {
                let conn = state.connection.read().await;
                if let Some(ref s) = conn.summoner {
                    if !s.puuid.trim().is_empty() {
                        target_puuid = Some(s.puuid.clone());
                    }
                }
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
                Ok((synced_new_matches, channel_used)) => {
                    if state.post_game_sync_gen.load(Ordering::SeqCst) != my_gen {
                        return;
                    }
                    if synced_new_matches > 0 {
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
                        let _ = app.emit(
                            "matches:auto-synced",
                            MatchesAutoSyncedEvent {
                                puuid: puuid.clone(),
                                queue_filter: attempt_filter.to_string(),
                                synced_new_matches,
                                channel_used,
                                timestamp_ms: lcu::now_ms(),
                            },
                        );
                        return;
                    }
                    tracing::debug!(
                        "Post-game auto-sync attempt {}/{} found 0 new matches (filter={}), will retry if remaining",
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
