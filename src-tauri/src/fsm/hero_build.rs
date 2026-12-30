use super::{emit_hero_build_targeted, hex101, AppHandle, AppRuntimeState, HexHeroBuildDetail};
use std::collections::HashMap;
use std::sync::{atomic::Ordering, Arc, Mutex};
use std::time::Duration;
use tokio::sync::watch;

type Detail = Arc<HexHeroBuildDetail>;

#[derive(Default)]
struct BuildState {
    cached: HashMap<i64, Detail>,
    inflight: HashMap<i64, watch::Sender<Option<Detail>>>,
}

/// All lookups, reservations and completions share one short, synchronous critical
/// section. No network operation or IPC emission runs while this mutex is held.
#[derive(Default)]
pub(super) struct HeroBuildCache(Mutex<BuildState>);

enum BuildRequest {
    Cached(Detail),
    Waiting(watch::Receiver<Option<Detail>>),
    Fetch(BuildFetch),
}

struct BuildFetch {
    cache: Arc<HeroBuildCache>,
    champion_id: i64,
    tx: watch::Sender<Option<Detail>>,
}

impl HeroBuildCache {
    pub(super) fn get(&self, id: i64) -> Option<Detail> {
        self.0.lock().unwrap().cached.get(&id).cloned()
    }

    fn request(self: &Arc<Self>, id: i64, force: bool) -> BuildRequest {
        let mut state = self.0.lock().unwrap();
        if !force {
            if let Some(cached) = state.cached.get(&id) {
                return BuildRequest::Cached(Arc::clone(cached));
            }
            if let Some(tx) = state.inflight.get(&id) {
                return BuildRequest::Waiting(tx.subscribe());
            }
        }
        let (tx, _) = watch::channel(None);
        state.inflight.insert(id, tx.clone());
        BuildRequest::Fetch(BuildFetch {
            cache: Arc::clone(self),
            champion_id: id,
            tx,
        })
    }

    fn cached_or_prefetch(
        self: &Arc<Self>,
        id: i64,
        start: impl FnOnce(BuildFetch),
    ) -> Option<Detail> {
        match self.request(id, false) {
            BuildRequest::Cached(b) => return Some(b),
            BuildRequest::Fetch(fetch) => start(fetch),
            BuildRequest::Waiting(_) => {}
        }
        None
    }

    fn is_current(&self, detail: &Detail, active_id: i64, requested: u64, session: u64) -> bool {
        requested == session
            && detail.champion_id == active_id
            && self.get(active_id).is_some_and(|b| Arc::ptr_eq(detail, &b))
    }
}

impl BuildFetch {
    fn owns_flight(&self, state: &BuildState) -> bool {
        state
            .inflight
            .get(&self.champion_id)
            .is_some_and(|tx| tx.same_channel(&self.tx))
    }

    fn finish(self, fetched: HexHeroBuildDetail) -> (Detail, bool) {
        let mut state = self.cache.0.lock().unwrap();
        let current = self.owns_flight(&state);
        let valid = fetched.champion_id == self.champion_id
            && (!fetched.augments.is_empty()
                || !fetched.core.is_empty()
                || !fetched.starter.is_empty()
                || !fetched.boots.is_empty()
                || !fetched.situational.is_empty()
                || (!fetched.skills.is_empty() && fetched.notice.is_none()));
        let result = if !current {
            state
                .cached
                .get(&self.champion_id)
                .cloned()
                .unwrap_or_default()
        } else {
            let detail = Arc::new(fetched);
            if valid {
                state.cached.insert(self.champion_id, Arc::clone(&detail));
            }
            state.inflight.remove(&self.champion_id);
            detail
        };
        let _ = self.tx.send(Some(Arc::clone(&result)));
        (result, current && valid)
    }
}

impl Drop for BuildFetch {
    fn drop(&mut self) {
        // A cancelled task should wake its waiters, never evict a newer forced refresh.
        let mut state = self.cache.0.lock().unwrap();
        if self.owns_flight(&state) {
            state.inflight.remove(&self.champion_id);
        }
    }
}

impl AppRuntimeState {
    async fn emit_current_build(&self, app: &AppHandle, detail: &Detail, session: u64) {
        let client = self.live_client.read().await;
        let game = self.live_game.read().await;
        let id = if client.active_champion_id > 0 {
            client.active_champion_id
        } else {
            game.local_champion_id
        };
        if self
            .hero_builds
            .is_current(detail, id, session, self.session_gen.load(Ordering::SeqCst))
        {
            emit_hero_build_targeted(app, &**detail);
        }
    }

    async fn fetch_hero_build(
        &self,
        app: &AppHandle,
        fetch: BuildFetch,
        force: bool,
        session: u64,
    ) -> Detail {
        let id = fetch.champion_id;
        let (mut fetched, high_elo) = tokio::join!(
            hex101::load_or_fetch_hero_build(&self.hex_http, id, force),
            crate::sources::aramkit::load_or_fetch_hero_high_elo(&self.hex_http, id, force)
        );
        crate::sources::kiwi_guides::enrich_hero_build(&mut fetched, high_elo.as_ref());
        let (result, published) = fetch.finish(fetched);
        if published {
            self.bump_hero_build_version();
            self.emit_current_build(app, &result, session).await;
        }
        result
    }

    /// The 1-second live poll never waits on a remote guide or an in-flight request.
    pub(super) fn live_build(
        self: &Arc<Self>,
        app: &AppHandle,
        id: i64,
        session: u64,
    ) -> Option<Detail> {
        if id <= 0 {
            return None;
        }
        self.hero_builds.cached_or_prefetch(id, |fetch| {
            let state = Arc::clone(self);
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                state.fetch_hero_build(&handle, fetch, false, session).await;
            });
        })
    }

    pub async fn ensure_hero_build(
        &self,
        app: &AppHandle,
        champion_id: i64,
        force: bool,
    ) -> Detail {
        if champion_id <= 0 {
            return Detail::default();
        }
        let session = self.session_gen.load(Ordering::SeqCst);
        match self.hero_builds.request(champion_id, force) {
            BuildRequest::Fetch(fetch) => self.fetch_hero_build(app, fetch, force, session).await,
            BuildRequest::Cached(detail) => {
                self.emit_current_build(app, &detail, session).await;
                detail
            }
            BuildRequest::Waiting(mut rx) => {
                let _ = tokio::time::timeout(Duration::from_secs(12), rx.changed()).await;
                let result = rx.borrow().clone();
                result
                    .or_else(|| self.hero_builds.get(champion_id))
                    .unwrap_or_default()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::hex101::HexBuildItemRow;

    fn detail(id: i64, timestamp: u64) -> HexHeroBuildDetail {
        HexHeroBuildDetail {
            champion_id: id,
            fetched_at_ms: timestamp,
            core: vec![HexBuildItemRow {
                item_ids: vec![1001],
                pick_rate: None,
                win_rate: None,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn live_ticks_dont_wait_for_or_duplicate_an_unfinished_build() {
        let cache = Arc::new(HeroBuildCache::default());
        let mut pending = None;
        for _ in 0..10 {
            let current = cache.cached_or_prefetch(1, |fetch| {
                assert!(pending.replace(fetch).is_none());
            });
            assert!(current.is_none());
        }
        pending.unwrap().finish(detail(1, 1));
        let cached = cache.cached_or_prefetch(1, |_| panic!("already fetched"));
        assert_eq!(cached.unwrap().champion_id, 1);
    }

    #[test]
    fn stale_build_cannot_overwrite_a_refresh_or_remove_a_newer_flight() {
        let cache = Arc::new(HeroBuildCache::default());
        let BuildRequest::Fetch(first) = cache.request(1, false) else {
            panic!()
        };
        let BuildRequest::Fetch(second) = cache.request(1, true) else {
            panic!()
        };
        let BuildRequest::Fetch(latest) = cache.request(1, true) else {
            panic!()
        };
        assert!(!first.finish(detail(1, 1)).1);
        assert!(matches!(cache.request(1, false), BuildRequest::Waiting(_)));
        assert!(latest.finish(detail(1, 3)).1);
        assert!(!second.finish(detail(1, 2)).1);
        assert_eq!(cache.get(1).unwrap().fetched_at_ms, 3);
    }

    #[test]
    fn cancelled_fetch_wakes_waiters_and_releases_its_reservation() {
        let cache = Arc::new(HeroBuildCache::default());
        let BuildRequest::Fetch(first) = cache.request(1, false) else {
            panic!()
        };
        let BuildRequest::Waiting(waiter) = cache.request(1, false) else {
            panic!()
        };
        drop(first);
        assert!(waiter.has_changed().is_err());
        assert!(matches!(cache.request(1, false), BuildRequest::Fetch(_)));
    }

    #[test]
    fn late_build_is_hidden_after_champion_or_session_change() {
        let cache = Arc::new(HeroBuildCache::default());
        let BuildRequest::Fetch(first) = cache.request(1, false) else {
            panic!()
        };
        let (detail, _) = first.finish(detail(1, 1));
        assert!(cache.is_current(&detail, 1, 7, 7));
        assert!(!cache.is_current(&detail, 2, 7, 7));
        assert!(!cache.is_current(&detail, 1, 7, 8));
        let BuildRequest::Fetch(newer) = cache.request(1, true) else {
            panic!()
        };
        newer.finish((*detail).clone());
        assert!(!cache.is_current(&detail, 1, 7, 7));
    }
}
