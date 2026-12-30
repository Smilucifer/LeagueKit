//! Trickle rank requests across matches without holding up a history or report response.
use super::super::{
    fetch_and_cache_ranked_tier, LcuCredentials, PlayerRankedSummary,
    MAX_UNCACHED_RANKED_LOOKUPS_PER_SYNC,
};
use super::{
    fresh_ranks, load_games, now_ms, window, MatchStorage, NormalizedMatch, RankedCacheEntry,
    MIN_GAMES, RANKED_CACHE_TTL_MS,
};
use reqwest::Client;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

const BACKOFF: Duration = Duration::from_secs(300);
const SUMMARY_TTL: Duration = Duration::from_secs(600);
const REQUEST_GAP: Duration = Duration::from_millis(140);

#[derive(Default)]
struct Throttle {
    last: Option<Instant>,
    failures: HashMap<String, Instant>,
    summary_failures: HashMap<String, Instant>,
}
impl Throttle {
    async fn pace(&mut self) {
        if let Some(last) = self.last {
            tokio::time::sleep(REQUEST_GAP.saturating_sub(last.elapsed())).await;
        }
        self.last = Some(Instant::now());
    }
}

#[derive(Default)]
pub struct RankHydrator {
    throttle: Mutex<Throttle>,
    running: Mutex<HashSet<(String, Vec<String>)>>,
    summaries: Mutex<HashMap<String, (Instant, PlayerRankedSummary)>>,
}

fn candidates(
    games: &[NormalizedMatch],
    puuid: &str,
    ranks: &HashMap<String, RankedCacheEntry>,
    failures: &HashMap<String, Instant>,
    now: i64,
) -> Vec<String> {
    let current = |id: &str| {
        ranks.get(id).filter(|r| {
            (now - RANKED_CACHE_TTL_MS..=now).contains(&r.fetched_at_ms) && !r.needs_refresh()
        })
    };
    let window = window(games, puuid);
    if window.opponents.len() < MIN_GAMES {
        return vec![];
    }
    let mut todo = Vec::new();
    for (index, opponents) in window.opponents.into_iter().enumerate() {
        let covered = opponents
            .iter()
            .filter(|id| current(id).is_some_and(|r| r.numeric_score.is_some()))
            .count();
        let mut missing: Vec<_> = opponents
            .into_iter()
            .filter(|id| {
                current(id).is_none() && failures.get(*id).is_none_or(|t| t.elapsed() >= BACKOFF)
            })
            .collect();
        missing.sort_by_key(|id| failures.get(*id));
        for (round, id) in missing.into_iter().enumerate() {
            todo.push((failures.get(id), covered + round, index, id));
        }
    }
    // Untested players first, then uncovered matches before taking a second sample.
    todo.sort_unstable();
    todo.into_iter()
        .map(|(_, _, _, id)| id.to_owned())
        .collect()
}

impl RankHydrator {
    pub async fn summary(&self, puuid: &str) -> Option<PlayerRankedSummary> {
        let cache = self.summaries.lock().await;
        let (fetched, summary) = cache.get(puuid)?;
        let remaining = SUMMARY_TTL.checked_sub(fetched.elapsed())?;
        if remaining.is_zero() {
            return None;
        }
        let mut result = summary.clone();
        result.expires_at_ms = now_ms().saturating_add(remaining.as_millis() as u64);
        Some(result)
    }

    // Personal rank has a different lifetime from the shared opponent cache.
    // Always handle it before deduplicating an in-flight opponent window.
    pub(crate) async fn refresh_summary(
        &self,
        puuid: &str,
        force: bool,
        fetch: impl std::future::Future<Output = Option<PlayerRankedSummary>>,
    ) -> bool {
        let mut gate = self.throttle.lock().await;
        gate.summary_failures.retain(|_, t| t.elapsed() < BACKOFF);
        if !force
            && (gate.summary_failures.contains_key(puuid) || self.summary(puuid).await.is_some())
        {
            return false;
        }
        gate.pace().await;
        let updated = fetch.await;
        let mut cache = self.summaries.lock().await;
        cache.retain(|_, (t, _)| t.elapsed() < SUMMARY_TTL);
        if let Some(rank) = updated {
            cache.insert(puuid.to_owned(), (Instant::now(), rank));
            gate.summary_failures.remove(puuid);
            true
        } else {
            gate.summary_failures
                .insert(puuid.to_owned(), Instant::now());
            // Other open queues can still display the expired entry after eviction.
            let removed = cache.remove(puuid).is_some();
            force || removed
        }
    }

    pub async fn refresh(
        &self,
        client: &Client,
        creds: &LcuCredentials,
        storage: &Arc<MatchStorage>,
        puuid: &str,
        range: (i64, i64),
        notify: impl Fn(),
    ) {
        let st = Arc::clone(storage);
        let owner = puuid.to_owned();
        let Ok(Ok((games, ranks))) = tokio::task::spawn_blocking(move || -> Result<_, String> {
            let games = load_games(&st, &owner, range)?;
            let ranks = fresh_ranks(&st, now_ms() as i64);
            Ok((games, ranks))
        })
        .await
        else {
            return;
        };
        let key = (
            puuid.to_owned(),
            games
                .iter()
                .rev()
                .take(super::WINDOW)
                .map(NormalizedMatch::match_key)
                .collect(),
        );
        if !self.running.lock().await.insert(key.clone()) {
            return;
        }

        let todo = {
            let mut gate = self.throttle.lock().await;
            gate.failures
                .retain(|_, t| t.elapsed() < Duration::from_secs(3600));
            candidates(&games, puuid, &ranks, &gate.failures, now_ms() as i64)
        };

        let (mut ranked, mut unranked, mut failed, mut skipped) = (0, 0, 0, 0);
        let total = todo.len();
        for id in todo {
            if ranked + unranked + failed >= MAX_UNCACHED_RANKED_LOOKUPS_PER_SYNC {
                break;
            }
            // Serialize one lookup at a time across all tabs. Recheck after waiting:
            // a different player's background job may have fetched the same opponent.
            let mut gate = self.throttle.lock().await;
            let now = now_ms() as i64;
            if gate
                .failures
                .get(&id)
                .is_some_and(|t| t.elapsed() < BACKOFF)
                || storage
                    .get_ranked_cache(&id, now - RANKED_CACHE_TTL_MS, now)
                    .is_some_and(|r| !r.needs_refresh())
            {
                skipped += 1;
                continue;
            }
            gate.pace().await;
            if let Some(rank) = fetch_and_cache_ranked_tier(client, creds, storage, &id).await {
                gate.failures.remove(&id);
                if rank.numeric_score.is_some() {
                    ranked += 1;
                } else {
                    unranked += 1;
                }
            } else {
                gate.failures.insert(id, Instant::now());
                failed += 1;
            }
        }
        let pending = total - ranked - unranked - failed - skipped;
        tracing::debug!(
            ranked,
            unranked,
            failed,
            skipped,
            pending,
            "KIWI opponent rank refresh"
        );
        self.running.lock().await.remove(&key);
        if ranked + unranked > 0 {
            notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_rank_responses_do_not_evict_provisional_records() {
        use super::super::super::{cache_ranked_response, parse_ranked_stats_to_cache};
        use serde_json::json;

        let storage = MatchStorage::open_in_memory().unwrap();
        let mut old = parse_ranked_stats_to_cache("A", &json!({
            "queues": [], "highestPreviousSeasonEndTier": "GOLD",
            "highestPreviousSeasonEndDivision": "II"
        }), 100);
        old.source_kind = "solo_prev".into();
        old.parser_version = 0;
        storage.upsert_ranked_cache(&old).unwrap();
        for bad in [
            json!({"queues":[null]}),
            json!({"queues":[{}]}),
            json!({"queues":[{"queueType":"RANKED_SOLO_5x5"}]}),
            json!({"queues":[{"queueType":"RANKED_SOLO_5x5", "tier":"INVALID"}]}),
            json!({"queues":[{"queueType":"RANKED_FLEX_SR", "tier":"GOLD", "division":"I", "leaguePoints":"bad"}]}),
            json!({"queues":[{"queueType":"RANKED_SOLO_5x5", "tier":"NONE", "previousSeasonEndTier":{}}]}),
            json!({"queues":[], "highestPreviousSeasonEndTier":false}),
        ] {
            assert!(cache_ranked_response(&storage, "A", &bad, 200).is_none());
            let kept = storage.get_ranked_cache("A", 0, 200).unwrap();
            assert!(kept.needs_refresh());
            assert_eq!(kept.fetched_at_ms, 100);
            assert_eq!(kept.numeric_score, old.numeric_score);
        }
        for valid in [
            json!({"queues":[]}),
            json!({"queues":[{"queueType":"RANKED_SOLO_5x5","tier":"NONE"}]}),
            json!({"queues":[{"queueType":"RANKED_SOLO_5x5","tier":"MASTER","leaguePoints":124}]}),
            json!({"queues":[{"queueType":"RANKED_FLEX_SR","tier":"GOLD","division":"II","leaguePoints":5}]}),
        ] {
            assert!(!cache_ranked_response(&storage, "A", &valid, 300).unwrap().needs_refresh());
        }
    }

    #[test]
    fn visits_all_games_before_second_opponent_and_rotates_failures() {
        let games = super::super::super::regression::synthetic(20);
        let mut failed = HashMap::new();
        let first = candidates(&games, "target", &HashMap::new(), &failed, now_ms() as i64);
        for (i, id) in first.iter().take(28).enumerate() {
            assert_eq!(id, &format!("p{}-{}", i % 20, 5 + i / 20));
            failed.insert(id.clone(), Instant::now());
        }
        let next = candidates(&games, "target", &HashMap::new(), &failed, now_ms() as i64);
        assert_eq!(next.len(), 72);
        for t in failed.values_mut() {
            *t -= BACKOFF;
        }
        let retry = candidates(&games, "target", &HashMap::new(), &failed, now_ms() as i64);
        assert_eq!(&retry[..72], &next);
        assert_eq!(retry.len(), 100);
    }

    #[test]
    fn future_and_ambiguous_ranks_are_not_cache_hits() {
        let games = super::super::super::regression::synthetic(5);
        let now = now_ms() as i64;
        let failures = HashMap::new();
        let mut ranks = HashMap::new();
        for id in candidates(&games, "target", &ranks, &failures, now) {
            let entry = super::super::super::parse_ranked_stats_to_cache(
                &id,
                &serde_json::json!({"queues":[]}),
                now + 3_600_000,
            );
            ranks.insert(id, entry);
        }
        assert_eq!(ranks.len(), 25);
        assert_eq!(
            candidates(&games, "target", &ranks, &failures, now).len(),
            25
        );
        for entry in ranks.values_mut() {
            entry.fetched_at_ms = now - RANKED_CACHE_TTL_MS;
        }
        assert!(candidates(&games, "target", &ranks, &failures, now).is_empty());
        let entry = ranks.get_mut("p0-5").unwrap();
        entry.parser_version = 0;
        entry.source_kind = "highest_prev".into();
        assert_eq!(
            candidates(&games, "target", &ranks, &failures, now),
            ["p0-5"]
        );
    }

    #[tokio::test]
    async fn forced_failure_invalidates_even_an_expired_or_already_evicted_summary() {
        let hydrator = RankHydrator::default();
        hydrator.summaries.lock().await.insert(
            "me".into(),
            (
                Instant::now() - SUMMARY_TTL - Duration::from_secs(1),
                PlayerRankedSummary::default(),
            ),
        );
        assert!(hydrator.summary("me").await.is_none());
        assert!(hydrator.refresh_summary("me", true, async { None }).await);
        assert!(hydrator.refresh_summary("me", true, async { None }).await);
        assert!(!hydrator.refresh_summary("me", false, async { None }).await);
    }

    #[tokio::test]
    async fn personal_summary_reports_remaining_lifetime_instead_of_resetting_it() {
        let hydrator = RankHydrator::default();
        hydrator.summaries.lock().await.insert(
            "me".into(),
            (Instant::now() - Duration::from_secs(580), PlayerRankedSummary::default()),
        );
        let start = now_ms();
        let summary = hydrator.summary("me").await.unwrap();
        assert!((start + 19_000..=now_ms() + 20_000).contains(&summary.expires_at_ms));
    }

    #[tokio::test]
    async fn forced_personal_rank_bypasses_ttl_and_backoff_only_for_owner() {
        let hydrator = RankHydrator::default();
        let rank = |lp| async move {
            Some(PlayerRankedSummary {
                expires_at_ms: 0,
                solo: Some(super::super::super::QueueRankBrief {
                    tier: "GOLD".into(),
                    tier_zh: String::new(),
                    division: "II".into(),
                    lp,
                    wins: 10,
                    losses: 6,
                }),
                flex: None,
            })
        };
        assert!(hydrator.refresh_summary("me", false, rank(40)).await);
        assert!(!hydrator.refresh_summary("me", false, rank(50)).await);
        assert_eq!(hydrator.summary("me").await.unwrap().solo.unwrap().lp, 40);
        hydrator
            .throttle
            .lock()
            .await
            .failures
            .insert("opponent".into(), Instant::now());
        hydrator.running.lock().await.insert(("me".into(), vec![]));
        assert!(hydrator.refresh_summary("me", true, rank(65)).await);
        assert_eq!(hydrator.summary("me").await.unwrap().solo.unwrap().lp, 65);
        assert!(hydrator.refresh_summary("me", true, async { None }).await);
        assert!(!hydrator.refresh_summary("me", false, rank(75)).await);
        assert!(hydrator.refresh_summary("me", true, rank(80)).await);
        assert_eq!(hydrator.summary("me").await.unwrap().solo.unwrap().lp, 80);
        assert!(hydrator
            .throttle
            .lock()
            .await
            .failures
            .contains_key("opponent"));
    }
}
