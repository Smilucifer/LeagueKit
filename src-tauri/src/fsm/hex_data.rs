use super::{
    hex101, AppHandle, AppRuntimeState, Arc, AsyncMutex, Duration, Emitter, HexDataSnapshot,
    Instant, Ordering,
};
use crate::sources::aramkit;

#[derive(Default)]
pub(super) enum SourceRetry {
    #[default]
    Cold,
    Ready,
    Failed {
        retry_at: Instant,
        delay_secs: u64,
    },
}

impl SourceRetry {
    pub(super) fn due(&self, force: bool, now: Instant) -> bool {
        force
            || matches!(self, Self::Cold)
            || matches!(self, Self::Failed { retry_at, .. } if now >= *retry_at)
    }

    pub(super) fn record(&mut self, success: bool, now: Instant) {
        let delay_secs = match self {
            Self::Failed { delay_secs, .. } => (*delay_secs * 2).min(600),
            _ => 30,
        };
        *self = if success {
            Self::Ready
        } else {
            Self::Failed {
                retry_at: now + Duration::from_secs(delay_secs),
                delay_secs,
            }
        };
    }
}

fn data_changed(before: &HexDataSnapshot, after: &HexDataSnapshot) -> bool {
    before.catalog != after.catalog
        || before.augments != after.augments
        || before.heroes != after.heroes
        || before.high_elo_heroes != after.high_elo_heroes
        || before.dtstatdate != after.dtstatdate
        || before.high_elo_version != after.high_elo_version
}

#[derive(Default)]
pub(super) struct HexLoads {
    global: AsyncMutex<SourceRetry>,
    high_elo: AsyncMutex<SourceRetry>,
}

impl HexLoads {
    pub(super) fn retry_due(&self, now: Instant) -> bool {
        [&self.global, &self.high_elo].iter().any(|source| {
            source
                .try_lock()
                .is_ok_and(|s| matches!(*s, SourceRetry::Failed { .. }) && s.due(false, now))
        })
    }
}

impl AppRuntimeState {
    /// Each source publishes independently so a slow or unavailable feed can't hold up
    /// readers of the other one. Ready listeners only read the in-memory snapshot.
    pub async fn ensure_hex_data_loaded(
        &self,
        force: bool,
        app: Option<&AppHandle>,
    ) -> (Arc<HexDataSnapshot>, bool) {
        let (global, high_elo) = tokio::join!(
            async {
                let mut retry = self.hex_loads.global.lock().await;
                if !retry.due(force, Instant::now()) {
                    return false;
                }
                let loaded = hex101::load_or_fetch_hex_data(&self.hex_http, force).await;
                let success = !loaded.catalog.is_empty()
                    && !loaded.augments.is_empty()
                    && !loaded.heroes.is_empty();
                let changed = self
                    .publish_hex(app, Some(loaded), Default::default())
                    .await;
                retry.record(success, Instant::now());
                changed
            },
            async {
                let mut retry = self.hex_loads.high_elo.lock().await;
                if !retry.due(force, Instant::now()) {
                    return false;
                }
                let ranks =
                    aramkit::load_or_fetch_high_elo_champion_rankings(&self.hex_http, force).await;
                let success = !ranks.heroes.is_empty();
                let changed = success && self.publish_hex(app, None, ranks).await;
                retry.record(success, Instant::now());
                changed
            }
        );
        (Arc::clone(&*self.hex_data.read().await), global || high_elo)
    }

    async fn publish_hex(
        &self,
        app: Option<&AppHandle>,
        global: Option<HexDataSnapshot>,
        high_elo: aramkit::HighEloChampionRankings,
    ) -> bool {
        let mut snapshot = self.hex_data.write().await;
        let loaded = global.unwrap_or_else(|| (**snapshot).clone());
        let merged = crate::commands::catalog::merge_hex_snapshot(&snapshot, loaded, high_elo);
        let changed = data_changed(&snapshot, &merged);
        *snapshot = Arc::new(merged);
        if changed {
            let generation = self.catalog_version.fetch_add(1, Ordering::SeqCst) + 1;
            if let Some(app) = app {
                let _ = app.emit("hexdata:ready", generation);
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::hex101::HexHeroRankRow;

    #[test]
    fn missing_sources_back_off_independently_and_force_bypasses_delay() {
        let now = Instant::now();
        let mut catalog = SourceRetry::default();
        let mut rankings = SourceRetry::default();
        catalog.record(true, now);
        rankings.record(false, now);
        assert!(!catalog.due(false, now));
        assert!(!rankings.due(false, now));
        assert!(rankings.due(true, now));
        let later = now + Duration::from_secs(30);
        assert!(!catalog.due(false, later));
        assert!(rankings.due(false, later));
        rankings.record(false, later);
        assert!(!rankings.due(false, later + Duration::from_secs(30)));
        assert!(rankings.due(false, later + Duration::from_secs(60)));
        rankings.record(true, later);
        assert!(!rankings.due(false, later + Duration::from_secs(3600)));
    }

    #[test]
    fn hex_ready_only_for_payload_changes_not_timestamp_or_error_text() {
        let empty = HexDataSnapshot::default();
        let mut current = HexDataSnapshot {
            notice: Some("offline".into()),
            fetched_at_ms: 1,
            ..Default::default()
        };
        assert!(!data_changed(&empty, &current));
        current.high_elo_heroes.push(HexHeroRankRow {
            champion_id: 1,
            rank: 1,
            rank_change: String::new(),
            tier_label: String::new(),
            grade: String::new(),
            win_rate: 0.5,
            pick_rate: 0.1,
            partners: Vec::new(),
        });
        assert!(data_changed(&empty, &current));
        let mut retry = current.clone();
        retry.fetched_at_ms += 1000;
        retry.notice = None;
        assert!(!data_changed(&current, &retry));
        retry.high_elo_heroes[0].win_rate = 0.52;
        assert!(data_changed(&current, &retry));
    }
}
