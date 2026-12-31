mod augment;
mod emit;
mod hero_build;
mod hex_data;
mod loadout;
pub use loadout::ManualGrant;
mod post_game;
pub use emit::emit_overlay_preview;
use emit::*;
use post_game::*;
use crate::lcu::live::{self, LiveClientSnapshot, LiveGameSnapshot};
use crate::lcu::matches::SgpTagCursor;
use crate::lcu::ws::{self, LcuWsEvent};
use crate::lcu::{self, ConnectionSnapshot, GameflowPhase, LcuCredentials};
use crate::ocr::{self, OcrAugmentResultEvent};
use crate::overlay::hotkeys::{HotkeyAction, HotkeyBindStatus, HotkeyManager};
use crate::overlay::{self, OverlayLayoutConfig, ScreenRect};
use crate::sources::aramkit::BigDataStageSnapshot;
use crate::sources::ddragon::DDragonCatalog;
use crate::sources::hex101::{self, HexDataSnapshot, HexHeroBuildDetail};
use crate::sources::patch_notes::PatchNotesSnapshot;
use crate::storage::MatchStorage;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, oneshot, Mutex as AsyncMutex, RwLock};
use tokio::task::JoinHandle;

// Keep the existing top-level layout fields for older webviews and leave
// transient binding/ordering data out of overlay_layout.json.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayLayoutSnapshot {
    #[serde(flatten)]
    pub config: OverlayLayoutConfig,
    pub layout_revision: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hotkey_status: Option<HotkeyBindStatus>,
}

impl OverlayLayoutSnapshot {
    pub fn new(config: OverlayLayoutConfig, hotkey_status: Option<HotkeyBindStatus>) -> Self {
        // Preview and restore can both be published for one saved layout.
        static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);
        Self {
            config,
            layout_revision: NEXT_REVISION.fetch_add(1, Ordering::Relaxed),
            hotkey_status,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayStateEvent {
    pub preview_active: bool,
    pub preview_remaining_sec: u64,
    pub visible_surfaces: Vec<String>,
    pub phase: GameflowPhase,
    pub game_window_found: bool,
    pub side_overlays_visible: bool,
    pub augments_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrTriggerEvent {
    pub timestamp_ms: u64,
    pub phase: GameflowPhase,
    pub preview: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchesAutoSyncedEvent {
    pub puuid: String,
    pub queue_filter: String,
    pub synced_new_matches: usize,
    pub channel_used: String,
    pub timestamp_ms: u64,
}

type PersonalAugmentCacheEntry = (String, u64, HashMap<u32, (u32, u32)>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct DerivedLiveCacheKey {
    hero_id: i64,
    has_build: bool,
    catalog_ver: u64,
    hero_build_ver: u64,
    owned_item_ids: Vec<u32>,
    picked_augments: Vec<u32>,
    is_dead: bool,
    layout_ver: u64,
    time_bucket: u8,
    players_hash: u64,
}

struct DerivedLiveCache {
    key: DerivedLiveCacheKey,
    tactics: Option<ocr::tactics::LiveTeamTactics>,
    advisories: Vec<ocr::tactics::BuildAdvisory>,
    active_archetype_key: Option<String>,
    archetype_switch_notice: Option<String>,
}

/// Hash ONLY the player fields consumed by the tactics & advisory engine (`champion_name`, `team`,
/// `item_ids`) so other players' live CS, KDA, level, or death state never invalidate the cache.
fn hash_players_structural(players: &[live::LiveClientPlayerState]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325 ^ (players.len() as u64);
    let mix = |acc: &mut u64, v: u64| {
        *acc ^= v;
        *acc = acc.wrapping_mul(0x100000001b3);
    };
    for p in players {
        for &b in p.champion_name.as_bytes() {
            mix(&mut h, b as u64);
        }
        for &b in p.team.as_bytes() {
            mix(&mut h, b as u64);
        }
        for &iid in &p.item_ids {
            mix(&mut h, iid as u64);
        }
    }
    h
}

fn advisory_time_bucket(game_time: f64) -> u8 {
    if game_time < 240.0 {
        0
    } else if game_time < 360.0 {
        1
    } else if game_time < 480.0 {
        2
    } else {
        3
    }
}

/// Called under the live-client write lock. Forced refreshes reuse the
/// original sample time, so only accept them against the exact source snapshot.
fn prepare_live_commit(
    current: &LiveClientSnapshot,
    next: &mut LiveClientSnapshot,
    revision: u64,
    refresh: bool,
) -> bool {
    if revision != next.augment_revision
        || (refresh
            && (current.live_sequence != next.live_sequence
                || current.updated_at_ms != next.updated_at_ms
                || current.active_champion_id != next.active_champion_id))
    {
        return false;
    }
    // Count transitions between committed polls only. An abandoned poll can
    // populate the advisory cache but must never advance the death counter.
    let died = !refresh && current.connected && !current.is_dead && next.is_dead;
    next.death_audit_count = current.death_audit_count.saturating_add(u32::from(died));
    true
}

pub struct AppRuntimeState {
    pub connection: RwLock<ConnectionSnapshot>,
    pub refresh_tx: mpsc::UnboundedSender<oneshot::Sender<ConnectionSnapshot>>,
    pub lcu_creds: RwLock<Option<LcuCredentials>>,
    pub layout: RwLock<OverlayLayoutConfig>,
    pub preview_until: RwLock<Option<Instant>>,
    pub preview_surfaces: RwLock<Vec<String>>,
    pub augments_active: AtomicBool,
    pub augments_watch_gen: AtomicU64,
    pub side_overlays_visible: AtomicBool,
    pub frontend_booted: AtomicBool,
    pub layout_version: AtomicU64,
    pub catalog_version: AtomicU64,
    pub hero_build_version: AtomicU64,
    pub hotkeys: Arc<HotkeyManager>,
    pub storage: Arc<MatchStorage>,
    pub ddragon: RwLock<Arc<DDragonCatalog>>,
    pub hex_data: RwLock<Arc<HexDataSnapshot>>,
    pub patch_notes: RwLock<Arc<PatchNotesSnapshot>>,
    pub ddragon_load_lock: AsyncMutex<()>,
    hex_loads: hex_data::HexLoads,
    pub patch_notes_load_lock: AsyncMutex<()>,
    hero_builds: Arc<hero_build::HeroBuildCache>,
    derived_live_cache: RwLock<Option<DerivedLiveCache>>,
    pub live_game: RwLock<LiveGameSnapshot>,
    pub live_client: RwLock<LiveClientSnapshot>,
    pub last_emitted_live_client: RwLock<LiveClientSnapshot>,
    pub last_ocr_result: RwLock<Option<OcrAugmentResultEvent>>,
    picked_augments: RwLock<loadout::Loadout>,
    pub big_data_stages: RwLock<Arc<BigDataStageSnapshot>>,
    big_data_load_lock: AsyncMutex<hex_data::SourceRetry>,
    pub auto_detect: RwLock<ocr::AutoDetectWindowController>,
    /// Cached personal augment history `(puuid, match_db_write_gen, map)` pre-warmed as soon as
    /// LCU connects in lobby and invalidated only when post-game sync stores new matches.
    pub personal_aug_cache: RwLock<Option<PersonalAugmentCacheEntry>>,
    pub match_db_write_gen: AtomicU64,
    pub in_progress_active: Arc<AtomicBool>,
    pub live_client_connected: AtomicBool,
    pub live_sync_gen: AtomicU64,
    pub live_roster_task: StdMutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    pub live_player_fetch_cooldown: RwLock<HashMap<(String, String), Instant>>,
    pub session_gen: AtomicU64,
    live_sequence: AtomicU64,
    pub post_game_sync_gen: AtomicU64,
    pub lcu_http: Client,
    pub sgp_http: Client,
    pub live_http: Client,
    pub hex_http: Client,
    pub sgp_cursors: RwLock<HashMap<(String, String), SgpTagCursor>>,
    pub rank_hydrator: crate::lcu::matches::lobby::RankHydrator,
    pub annual_report_sync_lock: AsyncMutex<()>,
    pub annual_report_cancel: Arc<AtomicBool>,
    pub annual_report_epoch: AtomicU64,
}

impl AppRuntimeState {
    pub fn new(
        hotkey_tx: mpsc::UnboundedSender<HotkeyAction>,
        refresh_tx: mpsc::UnboundedSender<oneshot::Sender<ConnectionSnapshot>>,
        storage: MatchStorage,
    ) -> Self {
        let layout = overlay::load_layout_config();
        let hotkeys = Arc::new(HotkeyManager::start(
            layout.ocr_hotkey.clone(),
            layout.toggle_side_hotkey.clone(),
            hotkey_tx,
        ));
        let lcu_http = lcu::build_lcu_http_client().expect("build shared LCU HTTP client");
        let sgp_http = Client::builder()
            .timeout(Duration::from_secs(10))
            .no_proxy()
            .build()
            .expect("build shared SGP HTTP client");
        let live_http = live::build_live_client_http().expect("build shared LiveClient HTTP client");
        let hex_http = Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("build shared Hex101 HTTP client");
        Self {
            connection: RwLock::new(ConnectionSnapshot::default()),
            refresh_tx,
            lcu_creds: RwLock::new(None),
            layout: RwLock::new(layout),
            preview_until: RwLock::new(None),
            preview_surfaces: RwLock::new(Vec::new()),
            augments_active: AtomicBool::new(false),
            augments_watch_gen: AtomicU64::new(0),
            side_overlays_visible: AtomicBool::new(true),
            frontend_booted: AtomicBool::new(false),
            layout_version: AtomicU64::new(1),
            catalog_version: AtomicU64::new(1),
            hero_build_version: AtomicU64::new(1),
            hotkeys,
            storage: Arc::new(storage),
            ddragon: RwLock::new(Arc::new(DDragonCatalog::default())),
            hex_data: RwLock::new(Arc::new(HexDataSnapshot::default())),
            patch_notes: RwLock::new(Arc::new(PatchNotesSnapshot::default())),
            ddragon_load_lock: AsyncMutex::new(()),
            hex_loads: Default::default(),
            patch_notes_load_lock: AsyncMutex::new(()),
            hero_builds: Default::default(),
            derived_live_cache: RwLock::new(None),
            live_game: RwLock::new(LiveGameSnapshot::default()),
            live_client: RwLock::new(LiveClientSnapshot::default()),
            last_emitted_live_client: RwLock::new(LiveClientSnapshot::default()),
            last_ocr_result: RwLock::new(None),
            picked_augments: RwLock::new(loadout::Loadout::default()),
            big_data_stages: RwLock::new(Arc::new(BigDataStageSnapshot::default())),
            big_data_load_lock: Default::default(),
            auto_detect: RwLock::new(ocr::AutoDetectWindowController::default()),
            personal_aug_cache: RwLock::new(None),
            match_db_write_gen: AtomicU64::new(0),
            in_progress_active: Arc::new(AtomicBool::new(false)),
            live_client_connected: AtomicBool::new(false),
            live_sync_gen: AtomicU64::new(0),
            live_roster_task: StdMutex::new(None),
            live_player_fetch_cooldown: RwLock::new(HashMap::new()),
            session_gen: AtomicU64::new(0),
            live_sequence: AtomicU64::new(0),
            post_game_sync_gen: AtomicU64::new(0),
            lcu_http,
            sgp_http,
            live_http,
            hex_http,
            sgp_cursors: RwLock::new(HashMap::new()),
            rank_hydrator: Default::default(),
            annual_report_sync_lock: AsyncMutex::new(()),
            annual_report_cancel: Arc::new(AtomicBool::new(false)),
            annual_report_epoch: AtomicU64::new(0),
        }
    }

    pub fn bump_layout_version(&self) {
        self.layout_version.fetch_add(1, Ordering::Relaxed);
    }

    pub fn layout_snapshot(&self, config: OverlayLayoutConfig) -> OverlayLayoutSnapshot {
        OverlayLayoutSnapshot::new(config, Some(self.hotkeys.status()))
    }

    pub async fn saved_layout_snapshot(&self) -> OverlayLayoutSnapshot {
        let config = self.layout.read().await;
        self.layout_snapshot(config.clone())
    }

    pub fn bump_catalog_version(&self) {
        self.catalog_version.fetch_add(1, Ordering::SeqCst);
    }

    pub fn bump_hero_build_version(&self) {
        self.hero_build_version.fetch_add(1, Ordering::SeqCst);
    }

    /// Singleflight Data Dragon loader:
    /// 1. Returns immediately if already in RAM.
    /// 2. Instant startup from local disk cache (<10ms under EcoQoS) when available,
    ///    falling back to full network download only on brand-new cache-empty installs.
    pub async fn ensure_ddragon_loaded(
        &self,
        app: Option<&AppHandle>,
    ) -> (Arc<DDragonCatalog>, bool) {
        {
            let cur = Arc::clone(&*self.ddragon.read().await);
            if !cur.champions.is_empty() {
                return (cur, false);
            }
        }
        let _guard = self.ddragon_load_lock.lock().await;
        {
            let cur = Arc::clone(&*self.ddragon.read().await);
            if !cur.champions.is_empty() {
                return (cur, false);
            }
        }
        let loaded = match crate::sources::ddragon::load_cached_catalog_async().await {
            Some(cached) if !cached.champions.is_empty() => cached,
            _ => crate::sources::ddragon::load_or_fetch_catalog(&self.hex_http).await,
        };
        if !loaded.champions.is_empty() {
            let ver = loaded.version.clone();
            let arc = Arc::new(loaded);
            {
                let mut w = self.ddragon.write().await;
                *w = Arc::clone(&arc);
            }
            self.bump_catalog_version();
            if let Some(ah) = app {
                let _ = ah.emit("ddragon:ready", &ver);
            }
            (arc, true)
        } else {
            (Arc::clone(&*self.ddragon.read().await), false)
        }
    }


    /// Singleflight patch-notes loader that cleanly waits on DDragon + HexData singleflight
    /// so Chinese champion/augment names always resolve cleanly with zero duplicate HTTP fetches.
    pub async fn ensure_patch_notes_loaded(
        &self,
        force_refresh: bool,
        app: Option<&AppHandle>,
    ) -> Arc<PatchNotesSnapshot> {
        if !force_refresh {
            let cur = Arc::clone(&*self.patch_notes.read().await);
            if !cur.patch_version.is_empty()
                && (!cur.champions.is_empty() || !cur.augments.is_empty())
            {
                return cur;
            }
        }
        let _guard = self.patch_notes_load_lock.lock().await;
        if !force_refresh {
            let cur = Arc::clone(&*self.patch_notes.read().await);
            if !cur.patch_version.is_empty()
                && (!cur.champions.is_empty() || !cur.augments.is_empty())
            {
                return cur;
            }
        }
        let ((dd, _), (hex, _)) = tokio::join!(
            self.ensure_ddragon_loaded(app),
            self.ensure_hex_data_loaded(false, app)
        );
        let snap = crate::sources::patch_notes::load_or_fetch_patch_notes(
            &self.sgp_http,
            &dd,
            &hex.catalog,
            force_refresh,
        )
        .await;
        if !snap.champions.is_empty() || !snap.augments.is_empty() {
            let arc = Arc::new(snap);
            {
                let mut w = self.patch_notes.write().await;
                *w = Arc::clone(&arc);
            }
            if let Some(ah) = app {
                let _ = ah.emit("patchnotes:ready", &*arc);
            }
            arc
        } else {
            Arc::new(snap)
        }
    }

    pub fn bump_match_db_write_gen(&self) {
        self.match_db_write_gen.fetch_add(1, Ordering::SeqCst);
    }

    /// Cancel-safe singleflight background refresh for AramKit per-stage big-data stats.
    /// Non-forced callers skip if a load is already running; forced callers serialize cleanly.
    pub fn spawn_big_data_stages_refresh(self: &Arc<Self>, force: bool) {
        let st = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            if !force && !st.big_data_stages.read().await.by_augment.is_empty() {
                return;
            }
            let mut retry = if force {
                st.big_data_load_lock.lock().await
            } else {
                match st.big_data_load_lock.try_lock() {
                    Ok(g) => g,
                    Err(_) => return,
                }
            };
            if !retry.due(force, Instant::now()) {
                return;
            }
            let bd =
                crate::sources::aramkit::load_or_fetch_bigdata_stages(&st.hex_http, force).await;
            retry.record(!bd.by_augment.is_empty(), Instant::now());
            if !bd.by_augment.is_empty() {
                let mut guard = st.big_data_stages.write().await;
                *guard = Arc::new(bd);
            }
        });
    }

    pub fn dismiss_augments_watch(&self) {
        self.augments_watch_gen.fetch_add(1, Ordering::SeqCst);
        self.augments_active.store(false, Ordering::SeqCst);
    }

    pub async fn resolve_lcu_creds(&self) -> Option<LcuCredentials> {
        let existing = self.lcu_creds.read().await.clone();
        if let Some(c) = existing {
            return Some(c);
        }
        discover_credentials_blocking().await
    }


    pub async fn current_augment_round(&self) -> u8 {
        let completed = self.auto_detect.read().await.rounds_completed;
        let lc = self.live_client.read().await;
        ocr::tactics::infer_current_round(completed, lc.active_level, lc.game_time, None)
    }

    /// Single source of truth for enriching a `LiveClientSnapshot` with tactics, build advisories,
    /// recipe-aware next item goal, picked augments, and current augment round.
    /// Memoizes heavy tactics/archetype/advisory computation by structural state signature so static
    /// 1s ticks skip `analyze_live_team_tactics` & `compute_build_advisories_with_audit` completely.
    pub async fn enrich_live_client_derived(
        &self,
        lc: &mut LiveClientSnapshot,
        hero_id: i64,
        hero_build: Option<Arc<HexHeroBuildDetail>>,
    ) {
        let ddragon = Arc::clone(&*self.ddragon.read().await);
        {
            let conn = self.connection.read().await;
            lc.can_correct_augments = loadout::can_correct(&conn.phase, conn.queue_id, lc);
        }
        let picked = {
            let loadout = self.picked_augments.read().await;
            loadout.write_status(lc);
            loadout.ids.clone()
        };
        let completed = self.auto_detect.read().await.rounds_completed;
        let layout_ver = self.layout_version.load(Ordering::Relaxed);
        let catalog_ver = self.catalog_version.load(Ordering::Acquire);
        let hero_build_ver = self.hero_build_version.load(Ordering::Acquire);
        // A background refresh may have completed while we were reading layout and OCR data.
        // Pair this version with the newest available build, never an older captured Arc.
        let effective_build = self.hero_builds.get(hero_id)
            .or(hero_build)
            .filter(|b| b.champion_id == hero_id);

        let cache_key = DerivedLiveCacheKey {
            hero_id,
            has_build: effective_build.is_some(),
            catalog_ver,
            hero_build_ver,
            owned_item_ids: lc.owned_item_ids.clone(),
            picked_augments: picked.clone(),
            is_dead: lc.is_dead,
            layout_ver,
            time_bucket: advisory_time_bucket(lc.game_time),
            players_hash: hash_players_structural(&lc.players),
        };

        let cached_hit = {
            let guard = self.derived_live_cache.read().await;
            guard.as_ref().and_then(|c| {
                if c.key == cache_key {
                    Some((
                        c.tactics.clone(),
                        c.advisories.clone(),
                        c.active_archetype_key.clone(),
                        c.archetype_switch_notice.clone(),
                    ))
                } else {
                    None
                }
            })
        };

        let (tactics, advisories, active_archetype_key, archetype_switch_notice) =
            if let Some(hit) = cached_hit {
                hit
            } else {
                let hex_data = Arc::clone(&*self.hex_data.read().await);
                let (rules, disabled_groups) = {
                    let layout = self.layout.read().await;
                    (
                        layout.effective_special_build_rules(),
                        layout.disabled_tactical_rule_groups.clone(),
                    )
                };
                let players_c = lc.players.clone();
                let active_riot_id_c = lc.active_riot_id.clone();
                let active_champ_name_c = lc.active_champion_name.clone();
                let owned_items_c = lc.owned_item_ids.clone();
                let picked_c = picked.clone();
                let ddragon_c = Arc::clone(&ddragon);
                let build_c = effective_build.clone();
                let game_time_c = lc.game_time;
                let is_dead_c = lc.is_dead;

                let computed = tokio::task::spawn_blocking(move || {
                    let _prio = ocr::BgThreadPriorityGuard::enter();
                    let mut tactics = ocr::tactics::analyze_live_team_tactics(
                        &players_c,
                        &active_riot_id_c,
                        hero_id,
                        &active_champ_name_c,
                        &owned_items_c,
                        &ddragon_c,
                    );
                    let archetype_decision = build_c.as_deref().and_then(|b| {
                        crate::sources::kiwi_guides::resolve_active_archetype(
                            b,
                            &owned_items_c,
                            &picked_c,
                            &ddragon_c,
                        )
                    });
                    if let Some(ref mut t) = tactics {
                        if let Some(ref dec) = archetype_decision {
                            let should_sync_tactics = dec.switched
                                || !ocr::tactics::is_live_item_overridden_label(
                                    &t.self_archetype_label,
                                );
                            if should_sync_tactics {
                                let core_items: &[u32] = build_c
                                    .as_deref()
                                    .and_then(|b| {
                                        b.build_archetypes.iter().find(|a| a.key == dec.key)
                                    })
                                    .and_then(|a| a.core.first())
                                    .map(|r| r.item_ids.as_slice())
                                    .unwrap_or(&[]);
                                ocr::tactics::apply_pivoted_archetype_to_tactics(
                                    t,
                                    &dec.key,
                                    Some(&dec.label),
                                    core_items,
                                    &ddragon_c,
                                );
                            }
                        }
                        ocr::tactics::apply_stat_conversion_augments_to_tactics(t, &picked_c);
                    }
                    let raw_advisories = ocr::tactics::compute_build_advisories_with_audit(
                        tactics.as_ref(),
                        &owned_items_c,
                        &picked_c,
                        &rules,
                        &hex_data,
                        &ddragon_c,
                        game_time_c,
                        is_dead_c,
                    );
                    let advisories = ocr::tactics::filter_advisories_by_disabled_groups(
                        raw_advisories,
                        &disabled_groups,
                    );
                    let active_archetype_key = archetype_decision.as_ref().map(|d| d.key.clone());
                    let archetype_switch_notice = archetype_decision.and_then(|d| d.notice);
                    (
                        tactics,
                        advisories,
                        active_archetype_key,
                        archetype_switch_notice,
                    )
                })
                .await
                .unwrap_or_else(|_| (None, Vec::new(), None, None));

                let (tactics, advisories, active_archetype_key, archetype_switch_notice) = computed;

                let mut guard = self.derived_live_cache.write().await;
                *guard = Some(DerivedLiveCache {
                    key: cache_key,
                    tactics: tactics.clone(),
                    advisories: advisories.clone(),
                    active_archetype_key: active_archetype_key.clone(),
                    archetype_switch_notice: archetype_switch_notice.clone(),
                });
                (tactics, advisories, active_archetype_key, archetype_switch_notice)
            };

        lc.next_item_goal = live::compute_next_item_goal(
            lc.current_gold,
            &lc.owned_item_ids,
            effective_build.as_deref(),
            active_archetype_key.as_deref(),
            &advisories,
            &ddragon,
        );
        lc.active_archetype_key = active_archetype_key;
        lc.archetype_switch_notice = archetype_switch_notice;
        lc.tactics = tactics;
        lc.build_advisories = advisories;
        lc.picked_augments = picked;
        lc.current_round = ocr::tactics::infer_current_round(
            completed,
            lc.active_level,
            lc.game_time,
            None,
        );
        lc.economy_hint = live::compute_live_economy_hint(lc);
        lc.stat_warnings = live::compute_live_stat_warnings(lc, lc.tactics.as_ref(), &ddragon);
    }

    pub async fn correct_live_augments(
        &self,
        app: &AppHandle,
        revision: u64,
        ids: Vec<u32>,
        grants: Vec<ManualGrant>,
        ignored_sources: Vec<u32>,
    ) -> Result<(), String> {
        let session = self.session_gen.load(Ordering::SeqCst);
        let conn = self.connection.read().await.clone();
        {
            let lc = self.live_client.read().await;
            if !loadout::can_correct(&conn.phase, conn.queue_id, &lc) {
                return Err("请在海克斯大乱斗对局中校正强化".into());
            }
        }
        let data = Arc::clone(&*self.hex_data.read().await);
        {
            let mut picks = self.picked_augments.write().await;
            if session != self.session_gen.load(Ordering::SeqCst) {
                return Err("对局已更换，请重新核对".into());
            }
            picks.correct(revision, ids, &grants, &ignored_sources, &data)?;
        }
        self.refresh_live_client_advisories(app).await;
        Ok(())
    }

    pub async fn refresh_live_client_advisories(&self, app: &AppHandle) {
        let my_session_gen = self.session_gen.load(Ordering::SeqCst);
        let mut lc = self.live_client.read().await.clone();
        let hero_id = if lc.active_champion_id > 0 {
            lc.active_champion_id
        } else {
            self.live_game.read().await.local_champion_id
        };
        let hero_build = if hero_id > 0 {
            self.hero_builds.get(hero_id)
        } else {
            None
        };
        self.enrich_live_client_derived(&mut lc, hero_id, hero_build)
            .await;
        self.publish_live_client(app, lc, my_session_gen, true).await;
    }

    // Both periodic polls and forced recalculations may finish after an edit.
    // Validate their inputs at the point of publication, after the expensive work.
    async fn publish_live_client(
        &self,
        app: &AppHandle,
        mut lc: LiveClientSnapshot,
        session: u64,
        refresh: bool,
    ) {
        let loadout_changed = {
            let picks = self.picked_augments.read().await;
            let mut guard = self.live_client.write().await;
            let mut last = self.last_emitted_live_client.write().await;
            if self.session_gen.load(Ordering::SeqCst) != session
                || !prepare_live_commit(&guard, &mut lc, picks.revision, refresh)
            {
                return;
            }
            if !refresh {
                self.live_client_connected.store(lc.connected, Ordering::Release);
            }
            lc.live_sequence = self.live_sequence.fetch_add(1, Ordering::SeqCst) + 1;
            *guard = lc.clone();
            if !refresh && !live_client_should_emit(&last, &lc) {
                return;
            }
            let changed = last.augment_revision != lc.augment_revision
                || last.can_correct_augments != lc.can_correct_augments;
            *last = lc.clone();
            changed
        };
        emit_live_client_targeted(app, &lc, loadout_changed);
    }

    /// Return cached personal augment `(games, wins)` map keyed by `(puuid, match_db_write_gen)`,
    /// pre-warmed on LCU login/lobby so InProgress t=0..15s has 0 SQLite scans.
    pub async fn get_personal_augment_map_cached(
        &self,
        local_puuid: &str,
    ) -> HashMap<u32, (u32, u32)> {
        if local_puuid.trim().is_empty() {
            return HashMap::new();
        }
        let cur_gen = self.match_db_write_gen.load(Ordering::SeqCst);
        {
            let guard = self.personal_aug_cache.read().await;
            if let Some((ref p, g, ref map)) = *guard {
                if g == cur_gen && p == local_puuid {
                    return map.clone();
                }
            }
        }
        let st_ref = Arc::clone(&self.storage);
        let p_ref = local_puuid.to_string();
        let computed = tokio::task::spawn_blocking(move || {
            let _prio = ocr::BgThreadPriorityGuard::enter();
            crate::lcu::analytics::compute_personal_augment_map(&st_ref, &p_ref)
        })
        .await
        .unwrap_or_default();
        {
            let mut guard = self.personal_aug_cache.write().await;
            *guard = Some((local_puuid.to_string(), cur_gen, computed.clone()));
        }
        computed
    }

    /// Capture lightweight O(1)-Arc OCR context without blocking on network hero-build fetches.
    pub async fn capture_ocr_context(&self, app: &AppHandle) -> OcrContext {
        self.capture_ocr_context_inner(app, true).await
    }

    async fn capture_ocr_context_inner(&self, app: &AppHandle, include_personal: bool) -> OcrContext {
        let hex_data = Arc::clone(&*self.hex_data.read().await);
        let ddragon = Arc::clone(&*self.ddragon.read().await);
        let big_data = Arc::clone(&*self.big_data_stages.read().await);
        let special_rules = self.layout.read().await.effective_special_build_rules();
        let completed = self.auto_detect.read().await.rounds_completed;
        let (champion_id, picked_augments, owned_items, tactics, current_round) = {
            let lc = self.live_client.read().await;
            (
                lc.active_champion_id,
                lc.picked_augments.clone(),
                lc.owned_item_ids.clone(),
                lc.tactics.clone(),
                augment::scoring_round(&lc, completed),
            )
        };
        let hero_id = if champion_id > 0 {
            champion_id
        } else {
            self.live_game.read().await.local_champion_id
        };
        let hero_build = if hero_id > 0 {
            self.hero_builds.get(hero_id)
        } else {
            None
        };
        let local_puuid = self
            .connection
            .read()
            .await
            .summoner
            .as_ref()
            .map(|s| s.puuid.clone())
            .unwrap_or_default();
        let personal_aug_map = if include_personal && !local_puuid.is_empty() {
            self.get_personal_augment_map_cached(&local_puuid).await
        } else {
            HashMap::new()
        };
        let _ = app;
        OcrContext {
            hex_data,
            ddragon,
            big_data,
            hero_id,
            hero_build,
            owned_items,
            tactics,
            special_rules,
            picked_augments,
            current_round,
            personal_aug_map,
        }
    }
}

#[derive(Clone)]
#[cfg_attr(test, derive(Default))]
pub struct OcrContext {
    pub hex_data: Arc<HexDataSnapshot>,
    pub ddragon: Arc<DDragonCatalog>,
    pub big_data: Arc<BigDataStageSnapshot>,
    pub hero_id: i64,
    pub hero_build: Option<Arc<HexHeroBuildDetail>>,
    pub owned_items: Vec<u32>,
    pub tactics: Option<ocr::tactics::LiveTeamTactics>,
    pub special_rules: Vec<overlay::SpecialBuildRule>,
    pub picked_augments: Vec<u32>,
    pub current_round: u8,
    pub personal_aug_map: HashMap<u32, (u32, u32)>,
}

pub async fn clear_live_state(app: &AppHandle, state: &AppRuntimeState) {
    if let Ok(mut guard) = state.live_roster_task.lock() {
        state.live_sync_gen.fetch_add(1, Ordering::SeqCst);
        if let Some(prev_handle) = guard.take() {
            prev_handle.abort();
        }
    } else {
        state.live_sync_gen.fetch_add(1, Ordering::SeqCst);
    }
    state.session_gen.fetch_add(1, Ordering::SeqCst);
    state.live_client_connected.store(false, Ordering::Release);
    state.dismiss_augments_watch();
    state.side_overlays_visible.store(true, Ordering::Relaxed);
    let empty_game = LiveGameSnapshot::default();
    let mut empty_client = LiveClientSnapshot::default();
    {
        let mut g = state.live_game.write().await;
        *g = empty_game.clone();
    }
    {
        let mut picks = state.picked_augments.write().await;
        let mut c = state.live_client.write().await;
        picks.clear();
        picks.write_status(&mut empty_client);
        empty_client.live_sequence = state.live_sequence.fetch_add(1, Ordering::SeqCst) + 1;
        *c = empty_client.clone();
    }
    {
        let mut o = state.last_ocr_result.write().await;
        *o = None;
    }
    {
        let mut ad = state.auto_detect.write().await;
        ad.reset();
    }
    {
        let mut dcache = state.derived_live_cache.write().await;
        *dcache = None;
    }
    {
        let mut emitted = state.last_emitted_live_client.write().await;
        *emitted = empty_client.clone();
    }
    emit_live_snapshot_targeted(app, &empty_game);
    emit_live_client_targeted(app, &empty_client, true);
    emit_hero_build_targeted(app, &Option::<HexHeroBuildDetail>::None);
    emit_ocr_clear_targeted(app);
}

/// Preserve OCR-detected pre-pick Champion Cards AND their computed personal win-rate stats
/// across LCU roster refreshes (Phase 1 & Phase 2) while `local_champion_id == 0`.
/// Also prevents a stale 2-card or empty snapshot from regressing a newer 3-card OCR upgrade.
fn preserve_champ_select_ocr_cards(snap: &mut LiveGameSnapshot, prev: &LiveGameSnapshot) -> bool {
    if snap.phase != GameflowPhase::ChampSelect
        || snap.local_champion_id != 0
        || prev.phase != GameflowPhase::ChampSelect
        || prev.offered_champion_ids.is_empty()
    {
        return false;
    }
    let snap_valid = snap.offered_champion_ids.iter().filter(|&&id| id > 0).count();
    let prev_valid = prev.offered_champion_ids.iter().filter(|&&id| id > 0).count();
    let mut changed = false;
    if snap.offered_champion_ids.is_empty() || prev_valid > snap_valid {
        snap.offered_champion_ids = prev.offered_champion_ids.clone();
        changed = true;
    }
    for &cid in &snap.offered_champion_ids {
        if cid > 0 && !snap.personal_champion_stats.contains_key(&cid) {
            if let Some(mem) = prev.personal_champion_stats.get(&cid) {
                snap.personal_champion_stats.insert(cid, mem.clone());
                changed = true;
            }
        }
    }
    changed
}

pub fn spawn_live_roster_refresh(
    app: AppHandle,
    state: Arc<AppRuntimeState>,
    phase: GameflowPhase,
    queue_id: Option<i64>,
    force_network: bool,
) {
    // Serialize generation increment + task handle swap under `live_roster_task` so two concurrent
    // callers can never swap out-of-order and accidentally abort the newer refresh task.
    let state_for_handle = Arc::clone(&state);
    let mut task_guard = state_for_handle.live_roster_task.lock().ok();
    let my_gen = state.live_sync_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let handle = tauri::async_runtime::spawn(async move {
        let Some(creds) = state.resolve_lcu_creds().await else {
            return;
        };
        let local_puuid = state
            .connection
            .read()
            .await
            .summoner
            .as_ref()
            .map(|s| s.puuid.clone());

        let known_names: HashMap<String, (String, String)> = {
            let prev = state.live_game.read().await;
            prev.blue_team
                .iter()
                .chain(prev.red_team.iter())
                .filter(|c| !c.puuid.is_empty() && !c.game_name.is_empty())
                .map(|c| (c.puuid.clone(), (c.game_name.clone(), c.tag_line.clone())))
                .collect()
        };

        let Some(mut snap) = live::fetch_live_roster(
            &state.lcu_http,
            &creds,
            &phase,
            queue_id,
            local_puuid.as_deref(),
            &known_names,
        )
        .await
        else {
            return;
        };

        if state.live_sync_gen.load(Ordering::SeqCst) != my_gen {
            return;
        }

        let catalog = Arc::clone(&*state.ddragon.read().await);
        let hex_data = Arc::clone(&*state.hex_data.read().await);

        // Preserve OCR-detected pre-pick Champion Cards AND attempt RAM card reuse
        // so ChampSelect swaps/rerolls skip full Phase 1 SQLite re-scoring completely.
        let reused_all = {
            let prev = state.live_game.read().await;
            preserve_champ_select_ocr_cards(&mut snap, &prev);
            !force_network && live::reuse_cached_roster_cards(&mut snap, &prev)
        };

        if reused_all {
            // Fast path: only fetch personal mastery for newly appeared bench/offered champion IDs
            let storage_inc = Arc::clone(&state.storage);
            let catalog_inc = Arc::clone(&catalog);
            snap = match tokio::task::spawn_blocking(move || {
                let _prio = ocr::BgThreadPriorityGuard::enter();
                live::backfill_missing_personal_champ_stats(&mut snap, &storage_inc, &catalog_inc);
                snap
            })
            .await
            {
                Ok(updated) => updated,
                Err(_) => return,
            };
        } else {
            // Phase 1: Offload local SQLite cache hydration to blocking thread pool under EcoQoS
            let storage_p1 = Arc::clone(&state.storage);
            let catalog_p1 = Arc::clone(&catalog);
            let hex_p1 = Arc::clone(&hex_data);
            snap = match tokio::task::spawn_blocking(move || {
                let _prio = ocr::BgThreadPriorityGuard::enter();
                live::hydrate_snapshot_from_cache(&mut snap, &storage_p1, &catalog_p1, &hex_p1);
                snap
            })
            .await
            {
                Ok(hydrated) => hydrated,
                Err(_) => return,
            };
        };

        if state.live_sync_gen.load(Ordering::SeqCst) != my_gen {
            return;
        }
        {
            let mut guard = state.live_game.write().await;
            // Re-merge in case OCR finished while Phase 1 SQLite hydration was in flight
            preserve_champ_select_ocr_cards(&mut snap, &guard);
            *guard = snap.clone();
        }
        emit_live_snapshot_targeted(&app, &snap);

        // Pre-warm personal augment history RAM cache during KIWI ChampSelect (under EcoQoS)
        // so Round 1 augment detection in InProgress t=0..15s does 0 SQLite scans!
        if phase == GameflowPhase::ChampSelect
            && (matches!(queue_id, Some(2400) | Some(3270)) || snap.queue_filter == "kiwi")
        {
            if let Some(ref puuid) = local_puuid {
                if !puuid.trim().is_empty() {
                    let st_warm = Arc::clone(&state);
                    let p_warm = puuid.clone();
                    tauri::async_runtime::spawn(async move {
                        let _ = st_warm.get_personal_augment_map_cached(&p_warm).await;
                    });
                }
            }
        }

        // Pre-fetch active champion's 101 build & hero-specific augment ranks
        if snap.local_champion_id > 0 {
            let app_b = app.clone();
            let state_b = Arc::clone(&state);
            let cid = snap.local_champion_id;
            tauri::async_runtime::spawn(async move {
                state_b.ensure_hero_build(&app_b, cid, false).await;
            });
        }

        // Phase 2: Throttled 1-page SGP/LCU network sync (capped at 20 matches, single-tx batch upsert).
        // - Single-screen occluded behind LoL (and overlay-players disabled): defer 20s + concurrency 1 -> 0 opening I/O.
        // - Dual-monitor where `main` is visible side-by-side on Monitor 2: burst at concurrency 3 during the
        //   2D loading screen (`!live_client_connected`) so all 10 players finish BEFORE 3D spawn, automatically
        //   stepping down to concurrency 1 under EcoQoS if any tail remains once 3D gameplay starts!
        if snap.loading_players || force_network {
            // Build per-(puuid, queue_filter) cooldown skip set (120s) so <15-match smurfs never
            // trigger repeated SGP/LCU fetches on every ChampSelect swap/reroll.
            const FETCH_COOLDOWN: Duration = Duration::from_secs(120);
            let mut skip_puuids: std::collections::HashSet<String> = std::collections::HashSet::new();
            if !force_network {
                let now_cd = Instant::now();
                let cd_guard = state.live_player_fetch_cooldown.read().await;
                for card in snap.blue_team.iter().chain(snap.red_team.iter()) {
                    if !card.puuid.is_empty() && card.is_loading {
                        if let Some(ts) = cd_guard.get(&(card.puuid.clone(), snap.queue_filter.clone())) {
                            if now_cd.duration_since(*ts) < FETCH_COOLDOWN {
                                skip_puuids.insert(card.puuid.clone());
                            }
                        }
                    }
                }
            }

            let targets_to_fetch: Vec<String> = snap
                .blue_team
                .iter()
                .chain(snap.red_team.iter())
                .filter(|c| {
                    !c.puuid.is_empty()
                        && (force_network || (c.is_loading && !skip_puuids.contains(&c.puuid)))
                })
                .map(|c| c.puuid.clone())
                .collect();
            if targets_to_fetch.is_empty() {
                let mut changed = false;
                for card in snap.blue_team.iter_mut().chain(snap.red_team.iter_mut()) {
                    if skip_puuids.contains(&card.puuid) && card.is_loading {
                        card.is_loading = false;
                        changed = true;
                    }
                }
                if changed || snap.loading_players {
                    snap.loading_players = false;
                    let mut guard = state.live_game.write().await;
                    preserve_champ_select_ocr_cards(&mut snap, &guard);
                    *guard = snap.clone();
                    drop(guard);
                    emit_live_snapshot_targeted(&app, &snap);
                }
                return;
            }

            let loading_concurrency = 3usize;
            let mut in_game_concurrency = 3usize;
            if phase == GameflowPhase::InProgress && !force_network {
                let players_overlay_enabled = state.layout.read().await.players.enabled;
                if !players_overlay_enabled {
                    in_game_concurrency = 1;
                    if is_main_occluded_by_game(&app) {
                        tokio::time::sleep(Duration::from_secs(20)).await;
                        if state.live_sync_gen.load(Ordering::SeqCst) != my_gen {
                            return;
                        }
                    }
                }
            }

            let local_will_sync = snap.local_puuid.as_deref().is_some_and(|lp| {
                !lp.is_empty()
                    && snap
                        .blue_team
                        .iter()
                        .chain(snap.red_team.iter())
                        .any(|c| c.puuid == lp && (force_network || c.is_loading))
            });

            live::enrich_snapshot_network(
                &mut snap,
                &state.lcu_http,
                &state.sgp_http,
                &state.sgp_cursors,
                Some(&creds),
                &state.storage,
                &catalog,
                &hex_data,
                force_network,
                loading_concurrency,
                in_game_concurrency,
                Some(&state.live_client_connected),
                &skip_puuids,
                Some((&state.live_sync_gen, my_gen)),
            )
            .await;

            if state.live_sync_gen.load(Ordering::SeqCst) != my_gen {
                return;
            }
            {
                let now_cd = Instant::now();
                let mut cd_guard = state.live_player_fetch_cooldown.write().await;
                for p in targets_to_fetch {
                    cd_guard.insert((p, snap.queue_filter.clone()), now_cd);
                }
                if cd_guard.len() > 256 {
                    cd_guard.retain(|_, ts| now_cd.duration_since(*ts) < Duration::from_secs(600));
                }
            }

            if local_will_sync {
                state.bump_match_db_write_gen();
            }

            {
                let mut guard = state.live_game.write().await;
                // Preserve OCR cards & personal win-rate stats discovered during Phase 2 network sync
                preserve_champ_select_ocr_cards(&mut snap, &guard);
                *guard = snap.clone();
            }
            emit_live_snapshot_targeted(&app, &snap);
        }
    });
    if let Some(ref mut guard) = task_guard {
        if let Some(prev_handle) = guard.replace(handle) {
            prev_handle.abort();
        }
    };
}

/// Launch OCR scan + presence watcher for the 3-choice augment overlay:
/// - Runs an immediate PaddleOCR ONNX scan on the 3/4 augment title boxes (or consumes a precomputed
///   silent auto-probe hit with 0ms extra delay).
/// - While >= 2 augment names remain recognized on screen, keeps the overlay open indefinitely
///   (no fixed timeout!) and automatically re-emits whenever card IDs change (reroll).
/// - Once 2 consecutive scans (350ms cadence) see < 2 matched cards (player clicked an augment
///   and the choice modal closed), automatically hides `overlay-augments`, clears stale cards,
///   notifies `auto_detect` for cooldown/round counting, and exits back to 0% background CPU.
pub fn spawn_augment_ocr_watcher(
    app: AppHandle,
    state: Arc<AppRuntimeState>,
    initial_game_rect: Option<ScreenRect>,
    precomputed_first: Option<OcrAugmentResultEvent>,
) {
    spawn_augment_ocr_watcher_with_sig(
        app,
        state,
        initial_game_rect,
        precomputed_first,
        None,
        None,
    );
}

fn spawn_augment_ocr_watcher_with_sig(
    app: AppHandle,
    state: Arc<AppRuntimeState>,
    initial_game_rect: Option<ScreenRect>,
    precomputed_first: Option<OcrAugmentResultEvent>,
    precomputed_fp: Option<ocr::StripFingerprint>,
    precomputed_sig: Option<u64>,
) {
    let my_gen = state.augments_watch_gen.fetch_add(1, Ordering::SeqCst) + 1;
    state.augments_active.store(true, Ordering::SeqCst);

    tauri::async_runtime::spawn(async move {
        let ctx = state.capture_ocr_context(&app).await;

        // If hero build or big-data stage cache is missing, kick off non-blocking background prefetch
        if ctx.hero_id > 0 && ctx.hero_build.is_none() {
            let app_b = app.clone();
            let st_b = Arc::clone(&state);
            let cid = ctx.hero_id;
            tauri::async_runtime::spawn(async move {
                st_b.ensure_hero_build(&app_b, cid, false).await;
            });
        }
        if ctx.big_data.by_augment.is_empty() {
            state.spawn_big_data_stages_refresh(false);
        }

        let mut ctx = Arc::new(ctx);
        let hero_id = ctx.hero_id;
        let mut precomputed = precomputed_first.filter(|event| {
            event.hero_champion_id == hero_id && event.current_round == ctx.current_round
        });
        let mut bonus = ocr::BonusReader::default();

        let run_once = |ctx: Arc<OcrContext>,
                        rect: Option<ScreenRect>,
                        build_for_scan: Option<Arc<HexHeroBuildDetail>>,
                        prev_fp: Option<ocr::StripFingerprint>,
                        prev_sig: Option<u64>,
                        allow_skip: bool,
                        empty_mode: ocr::EmptyFrameMode,
                        reuse_hint: Option<ocr::SlotReuseHint>| {
            tokio::task::spawn_blocking(move || {
                ocr::run_native_augment_ocr_incremental(
                    rect,
                    &ctx.hex_data,
                    hero_id,
                    build_for_scan.as_deref(),
                    &ctx.owned_items,
                    ctx.tactics.as_ref(),
                    &ctx.special_rules,
                    ctx.current_round,
                    &ctx.big_data,
                    &ctx.ddragon,
                    prev_fp,
                    prev_sig,
                    allow_skip,
                    empty_mode,
                    reuse_hint.as_ref(),
                )
            })
        };

        ocr::reset_mouse_click_latch();
        let mut watch_tracker = ocr::AugmentWatchTracker::default();
        let mut last_emitted_event: Option<OcrAugmentResultEvent> = None;
        let mut last_strip_fp: Option<ocr::StripFingerprint> = precomputed_fp;
        let mut last_strip_sig: Option<u64> = precomputed_sig;
        let mut last_confirmed_fp: Option<ocr::StripFingerprint> = precomputed_fp;
        let mut last_scored_build = None;
        let mut scan_idx: usize = 0;
        let mut current_card_count: usize = 3;
        let mut clicks = augment::ClickTracker::default();
        let mut last_full_title_read = None;
        let mut scan_errors = 0u8;
        let mut dismissed_by_tracker = false;

        loop {
            if state.augments_watch_gen.load(Ordering::SeqCst) != my_gen {
                return;
            }
            // No fixed timeout while hesitating! Only exit when user picks, presses Esc, or game ends.

            let rect = if scan_idx == 0 {
                initial_game_rect.or_else(overlay::find_riot_game_client_rect)
            } else {
                overlay::find_riot_game_client_rect()
            };
            if rect.is_none() && scan_idx > 0 {
                break;
            }
            if ocr::is_scoreboard_tab_held() {
                // The scoreboard can leave enough titles visible to look like
                // another layout. Require a fresh frame after it is released.
                precomputed = None;
                last_strip_fp = None;
                last_strip_sig = None;
                last_confirmed_fp = None;
                watch_tracker.pause_for_scoreboard(clicks.recent_pick());
                clicks.pause_input();
                tokio::time::sleep(Duration::from_millis(150)).await;
                continue;
            }
            if let Some(r) = rect {
                clicks.sample(r, current_card_count);
            }
            if clicks.has_reroll() {
                clicks.invalidate_rerolls(&mut watch_tracker, &mut bonus);
                precomputed = None;
                last_strip_fp = None;
                last_strip_sig = None;
            }
            let cursor_slot_before_scan =
                rect.and_then(|r| ocr::detect_cursor_card_slot_n(r, current_card_count));

            let latest_build = state
                .hero_builds
                .get(hero_id)
                .or_else(|| ctx.hero_build.clone());
            // The raw frame alone controls title reuse. A change in scoring
            // inputs can always be handled from confirmed IDs without OCR.
            let may_reuse_titles = augment::may_reuse(last_full_title_read, Instant::now());
            let allow_static_skip = watch_tracker.can_skip_titles() && may_reuse_titles;
            let reuse_hint = if watch_tracker.has_seen_modal && may_reuse_titles {
                last_confirmed_fp.and_then(|prev_fp| {
                    let prev_ev = last_emitted_event.as_ref()?;
                    let confirmed_ids = watch_tracker.confirmed_ids();
                    if prev_ev.slots.len() != confirmed_ids.len()
                        || usize::from(prev_fp.card_count) != confirmed_ids.len()
                    {
                        return None;
                    }
                    let confirmed: Vec<Option<(u32, String, f64)>> = confirmed_ids
                        .iter()
                        .enumerate()
                        .map(|(i, opt_id)| {
                            let id = (*opt_id)?;
                            let slot = prev_ev.slots.get(i)?;
                            (slot.augment_id == Some(id)
                                && slot.match_confidence.is_finite()
                                && slot.match_confidence >= 0.85)
                                .then(|| (id, slot.raw_text.clone(), slot.match_confidence))
                        })
                        .collect();
                    (confirmed.iter().flatten().count() >= 2).then_some(ocr::SlotReuseHint {
                        prev_fp,
                        card_count: confirmed.len(),
                        confirmed,
                    })
                })
            } else {
                None
            };
            let empty_mode = if watch_tracker.has_seen_modal {
                ocr::EmptyFrameMode::FastEmptyMiss
            } else {
                ocr::EmptyFrameMode::FullScan
            };

            let used_precomputed = precomputed.is_some();
            let (maybe_event, next_fp, next_sig, used_incremental) =
                if let Some(event) = precomputed.take() {
                    (Some(event), precomputed_fp, precomputed_sig, false)
                } else {
                    let Ok(frame) = run_once(
                        Arc::clone(&ctx),
                        rect,
                        latest_build.clone(),
                        last_strip_fp,
                        last_strip_sig,
                        allow_static_skip,
                        empty_mode,
                        reuse_hint,
                    )
                    .await
                    else {
                        break;
                    };
                    frame
                };
            if state.augments_watch_gen.load(Ordering::SeqCst) != my_gen {
                return;
            }
            // Active scans return None only for a verified static frame.
            let static_frame = maybe_event.is_none();
            let mut event = match maybe_event {
                Some(event) => event,
                None if allow_static_skip && next_fp.is_some() => {
                    let Some(event) = last_emitted_event.clone() else {
                        break;
                    };
                    event
                }
                None => break,
            };
            if ocr::is_scoreboard_tab_held() {
                watch_tracker.pause_for_scoreboard(clicks.recent_pick());
                clicks.pause_input();
                last_strip_fp = None;
                last_strip_sig = None;
                last_confirmed_fp = None;
                continue;
            }
            let masked = watch_tracker.mask_pending_rerolls(&mut event.slots);
            let raw_matched_count = event.slots.iter().filter(|s| s.matched).count();
            let visible = event.error.is_none() && raw_matched_count >= 2;
            current_card_count =
                augment::click_layout(current_card_count, event.card_count, visible);
            // Capture any click that happened during OCR inference via latched 0x8001 bit
            if let Some(r) = rect {
                clicks.sample(r, current_card_count);
            }

            if clicks.has_reroll() {
                // A reroll during capture makes this frame stale even if it
                // arrived with a full set of plausible titles.
                continue;
            }
            if event.error.is_some() {
                // Capture/inference failure is not a disappearance. Keep the
                // last good result, invalidate the skip and retry while visible.
                watch_tracker.scan_failed();
                last_strip_fp = None;
                last_strip_sig = None;
                last_confirmed_fp = None;
                scan_errors += 1;
                if !watch_tracker.has_seen_modal
                    || scan_errors >= 5
                    || watch_tracker.lost_tracking()
                {
                    {
                        let mut guard = state.last_ocr_result.write().await;
                        if state.augments_watch_gen.load(Ordering::SeqCst) != my_gen {
                            return;
                        }
                        *guard = Some(event.clone());
                    }
                    emit_ocr_result_targeted(&app, &event);
                    tokio::time::sleep(Duration::from_millis(1400)).await;
                    break;
                }
                clicks
                    .sleep_sampling_clicks(None, 400, rect, current_card_count)
                    .await;
                continue;
            }
            scan_errors = 0;
            if visible && !static_frame && !used_incremental {
                last_full_title_read = Some(Instant::now());
            }
            let clicked_recently = clicks.recent_pick();
            let action = watch_tracker.observe_frame(
                &event.slots,
                clicked_recently,
                raw_matched_count == 0 && ocr::is_riot_game_foreground(),
            );
            if action == ocr::AugmentWatchAction::DismissOverlay {
                dismissed_by_tracker = !watch_tracker.lost_tracking();
                if !watch_tracker.has_seen_modal {
                    tokio::time::sleep(Duration::from_millis(1400)).await;
                }
                break;
            }

            if visible {
                last_confirmed_fp = next_fp;
            }
            if watch_tracker.can_skip_titles() && visible {
                last_strip_fp = next_fp;
                last_strip_sig = next_sig;
            } else {
                last_strip_fp = None;
                last_strip_sig = None;
            }
            let mut context_changed = false;
            let mut body_cleared = false;
            if visible {
                // Changes to scoring inputs never invalidate a confirmed title strip.
                let stages = Arc::clone(&*state.big_data_stages.read().await);
                let completed = state.auto_detect.read().await.rounds_completed;
                let previous_round = ctx.current_round;
                {
                    let lc = state.live_client.read().await;
                    context_changed =
                        augment::refresh_scoring_context(&mut ctx, &lc, completed, &stages);
                }
                if previous_round != ctx.current_round {
                    bonus = ocr::BonusReader::default();
                }
                if let Some(slot) = cursor_slot_before_scan {
                    clicks.last_hovered = Some((Instant::now(), slot));
                }
                if let (Some(rect), Some(fp)) = (rect, next_fp) {
                    body_cleared = bonus.observe(rect, fp, watch_tracker.confirmed_ids());
                }
            }

            let body_changed = visible && bonus.collect().await;
            let scores_changed = augment::build_changed(&last_scored_build, &latest_build)
                || context_changed
                || body_cleared
                || body_changed;
            if scan_idx == 0 || augment::should_publish(action, visible, scores_changed) {
                // Do not recirculate a healed/boosted score. Rebuild from the
                // recognized slot IDs, preserving icon-only matches.
                if used_precomputed
                    || masked
                    || context_changed
                    || static_frame
                    || bonus.texts().iter().any(|text| !text.is_empty())
                {
                    augment::rescore(&ctx, &mut event, latest_build.as_deref(), bonus.texts());
                }
                augment::annotate_picks(&ctx, &mut event, latest_build.as_deref());
                event.timestamp_ms = lcu::now_ms();
                {
                    let mut guard = state.last_ocr_result.write().await;
                    if state.augments_watch_gen.load(Ordering::SeqCst) != my_gen {
                        return;
                    }
                    *guard = Some(event.clone());
                }
                emit_ocr_result_targeted(&app, &event);
                last_emitted_event = Some(event);
                last_scored_build = latest_build;
            }
            // Start expensive body inference only AFTER the title event. Results
            // stay local to this watcher and are consumed after a new title check.
            if visible && !clicked_recently {
                bonus.start();
            }

            scan_idx += 1;
            let wait_ms = augment::watcher_wait_ms(
                watch_tracker.can_skip_titles(),
                watch_tracker.has_pending_reroll(),
                visible,
                clicked_recently,
            );
            clicks
                .sleep_sampling_clicks(visible.then_some(&bonus), wait_ms, rect, current_card_count)
                .await;
        }

        // Only clean up if this watcher generation is still the active one
        if state.augments_watch_gen.load(Ordering::SeqCst) == my_gen {
            if watch_tracker.has_seen_modal {
                let is_dead_now = state.live_client.read().await.is_dead;
                let recent_click = clicks
                    .last_click
                    .filter(|(t, _)| t.elapsed() <= Duration::from_secs(6));
                let recent_hover = clicks
                    .last_hovered
                    .filter(|(t, _)| t.elapsed() <= Duration::from_secs(6))
                    .map(|(_, s)| s);
                let decision = ocr::resolve_watcher_dismiss(&ocr::WatcherDismissContext {
                    dismissed_by_tracker,
                    confirmed_click: recent_click.is_some(),
                    clicked_slot: recent_click.and_then(|(_, s)| s),
                    recent_hovered_slot: recent_hover,
                    clean_zero_match_streak: watch_tracker.clean_zero_match_streak,
                    riot_foreground: ocr::is_riot_game_foreground(),
                    last_ids: watch_tracker.confirmed_ids(),
                });
                {
                    let mut ad = state.auto_detect.write().await;
                    if state.augments_watch_gen.load(Ordering::SeqCst) != my_gen {
                        return;
                    }
                    if decision.advance_round {
                        ad.on_round_dismissed(Instant::now(), is_dead_now);
                    } else {
                        ad.on_unconfirmed_dismiss(Instant::now(), is_dead_now);
                    }
                }
                let mut added_pick = false;
                if let (Some(aug_id), Some((clicked_at, _))) = (decision.picked_augment_id, recent_click) {
                    let mut picked = state.picked_augments.write().await;
                    if state.augments_watch_gen.load(Ordering::SeqCst) != my_gen {
                        return;
                    }
                    added_pick = picked.record(aug_id, clicked_at, &ctx.hex_data);
                }
                if added_pick {
                    state.refresh_live_client_advisories(&app).await;
                }
            }
            {
                let mut guard = state.last_ocr_result.write().await;
                if state.augments_watch_gen.load(Ordering::SeqCst) != my_gen {
                    return;
                }
                *guard = None;
                state.augments_active.store(false, Ordering::SeqCst);
            }
            overlay::hide_overlay(&app, "overlay-augments");
            state.bump_layout_version();
            emit_ocr_clear_targeted(&app);
        }
    });
}

/// Silent single-frame OCR probe run only inside smart KIWI augment windows (opening fountain + post-death/respawn).
/// Stays completely invisible when < 2 augment names are present; hands off seamlessly to the active watcher on >= 2 hits.
fn spawn_silent_augment_auto_probe(
    app: AppHandle,
    state: Arc<AppRuntimeState>,
    game_rect: ScreenRect,
    inflight: Arc<AtomicBool>,
    last_fp_slot: Arc<StdMutex<Option<ocr::StripFingerprint>>>,
) {
    let start_session_gen = state.session_gen.load(Ordering::SeqCst);
    let start_watch_gen = state.augments_watch_gen.load(Ordering::SeqCst);
    tauri::async_runtime::spawn(async move {
        // Zero SQLite I/O on empty frames: personal augment map is fetched (from per-match RAM cache)
        // ONLY if this probe actually detects >= 2 augment cards on screen!
        let ctx = state.capture_ocr_context_inner(&app, false).await;
        if ctx.hex_data.catalog.is_empty() {
            inflight.store(false, Ordering::Release);
            return;
        }
        let prev_fp = last_fp_slot.lock().ok().and_then(|g| *g);

        let res = tokio::task::spawn_blocking(move || {
            ocr::run_native_augment_ocr_ex(
                Some(game_rect),
                &ctx.hex_data,
                ctx.hero_id,
                ctx.hero_build.as_deref(),
                &ctx.owned_items,
                ctx.tactics.as_ref(),
                &ctx.special_rules,
                ctx.current_round,
                &ctx.big_data,
                &ctx.ddragon,
                prev_fp,
                prev_fp.map(|fp| fp.to_u64_sig()),
                true,
                ocr::EmptyFrameMode::SilentNone,
            )
        })
        .await;

        if let Ok((maybe_event, next_fp, next_sig)) = res {
            let in_progress = state.connection.read().await.phase == GameflowPhase::InProgress;
            let current = || {
                state.session_gen.load(Ordering::SeqCst) == start_session_gen
                    && state.augments_watch_gen.load(Ordering::SeqCst) == start_watch_gen
                    && !state.augments_active.load(Ordering::Acquire)
            };
            // A delayed probe must never make a subsequent window skip a
            // visible card. Cache only negative probes in the current session.
            if let Ok(mut g) = last_fp_slot.lock() {
                if in_progress && current() {
                    *g = if maybe_event.is_none() { next_fp } else { None };
                }
            }
            if let Some(event) = maybe_event {
                if in_progress && current() && event.slots.iter().filter(|s| s.matched).count() >= 2
                {
                    spawn_augment_ocr_watcher_with_sig(
                        app,
                        Arc::clone(&state),
                        Some(game_rect),
                        Some(event),
                        next_fp,
                        next_sig,
                    );
                }
            }
        }
        inflight.store(false, Ordering::Release);
    });
}

pub async fn cancel_preview_and_hide_all(app: &AppHandle, state: &AppRuntimeState) {
    let was_preview = {
        let mut guard = state.preview_until.write().await;
        guard.take().is_some()
    };
    state.preview_surfaces.write().await.clear();
    emit_overlay_preview(app, false);
    state.dismiss_augments_watch();
    // Ending a desktop preview must NOT permanently disable side overlays for the next match!
    let side_vis_after = if was_preview {
        state.side_overlays_visible.load(Ordering::Relaxed)
    } else {
        state.side_overlays_visible.store(false, Ordering::Relaxed);
        false
    };
    {
        let mut guard = state.last_ocr_result.write().await;
        *guard = None;
    }
    state.bump_layout_version();
    overlay::hide_all_overlays(app);
    // Restore saved layout to all overlay webviews in case unsaved preview config was broadcasted
    let saved_cfg = state.saved_layout_snapshot().await;
    let _ = app.emit("overlay:layout", &saved_cfg);
    emit_ocr_clear_targeted(app);
    let phase = state.connection.read().await.phase.clone();
    let _ = app.emit_to(
        "main",
        "overlay:state",
        OverlayStateEvent {
            preview_active: false,
            preview_remaining_sec: 0,
            visible_surfaces: Vec::new(),
            phase,
            game_window_found: overlay::find_riot_game_client_rect().is_some(),
            side_overlays_visible: side_vis_after,
            augments_active: false,
        },
    );
}

async fn discover_credentials_blocking() -> Option<LcuCredentials> {
    match tokio::task::spawn_blocking(|| {
        let _prio = ocr::BgThreadPriorityGuard::enter();
        lcu::discover_credentials()
    })
    .await
    {
        Ok(creds) => creds,
        Err(e) => {
            tracing::warn!("discover_credentials task join error: {e}");
            None
        }
    }
}

fn compute_http_poll_interval(
    ws_connected: bool,
    in_progress: bool,
    summoner_missing: bool,
    summoner_hydration_misses: u32,
    sgp_missing: bool,
    sgp_hydration_misses: u32,
) -> Duration {
    if !ws_connected {
        Duration::from_millis(1200)
    } else if summoner_missing {
        if summoner_hydration_misses < 20 {
            Duration::from_millis(1200)
        } else {
            Duration::from_secs(5)
        }
    } else if sgp_missing && sgp_hydration_misses < 10 {
        Duration::from_millis(1500)
    } else if in_progress {
        Duration::from_secs(25)
    } else {
        Duration::from_secs(30)
    }
}

pub fn spawn_fsm_loop(
    app: AppHandle,
    state: Arc<AppRuntimeState>,
    mut hotkey_rx: mpsc::UnboundedReceiver<HotkeyAction>,
    mut refresh_rx: mpsc::UnboundedReceiver<oneshot::Sender<ConnectionSnapshot>>,
) {
    // Registration can finish after the initial snapshot or the bounded save
    // reply. Broadcast the latest outcome independently of LCU polling.
    #[cfg(windows)]
    {
        let mut updates = state.hotkeys.subscribe();
        updates.mark_changed();
        let events = app.clone();
        tauri::async_runtime::spawn(async move {
            while updates.changed().await.is_ok() {
                let status = updates.borrow_and_update().clone();
                if !status.pending {
                    let _ = events.emit("hotkeys:status", status);
                }
            }
        });
    }
    tauri::async_runtime::spawn(async move {
        let http = state.lcu_http.clone();

        let (ws_tx, mut ws_rx) = mpsc::unbounded_channel::<(u64, LcuWsEvent)>();
        let mut ws_task: Option<JoinHandle<()>> = None;
        let mut ws_conn_id: u64 = 0;
        let mut ws_creds_key: Option<(u16, String)> = None;
        let mut ws_connected = false;
        let mut ws_next_retry_at: Option<Instant> = None;

        let mut last_emitted_snap = ConnectionSnapshot::default();
        let mut last_overlay_event: Option<OverlayStateEvent> = None;
        let mut disconnect_since: Option<Instant> = None;
        let mut cached_creds: Option<LcuCredentials> = None;
        let mut last_discover_at: Option<Instant> = None;
        let mut idle_discover_misses: u32 = 0;
        let mut last_http_poll_at: Option<Instant> = None;
        let mut next_hex_retry_check = Instant::now() + Duration::from_secs(5);
        let mut force_http_refresh = true;
        let mut force_session_refresh = true;
        let mut force_summoner_refresh = false;
        let mut summoner_hydration_misses: u32 = 0;
        let mut sgp_hydration_misses: u32 = 0;
        let mut last_summoner_ws_refresh_at: Option<Instant> = None;
        let mut last_account: Option<String> = None;
        let mut pending_refresh_replies: Vec<oneshot::Sender<ConnectionSnapshot>> = Vec::new();
        let mut last_ok_snap: Option<ConnectionSnapshot> = None;
        let mut tracker = OverlaySyncTracker::default();
        let mut post_game_tracker = PostGameSyncTracker::default();
        let mut was_preview = false;
        let mut last_live_phase = GameflowPhase::Disconnected;
        let mut active_game_id = None;
        let mut last_champ_select_refresh_at: Option<Instant> = None;
        let mut last_live_client_poll_at: Option<Instant> = None;
        let live_client_inflight = Arc::new(AtomicBool::new(false));
        let mut last_auto_probe_at: Option<Instant> = None;
        let auto_probe_inflight = Arc::new(AtomicBool::new(false));
        let auto_probe_last_fp: Arc<StdMutex<Option<ocr::StripFingerprint>>> =
            Arc::new(StdMutex::new(None));
        let mut prev_augments_active = false;
        let mut cached_layout_ver: u64 = 0;
        let mut cached_layout_cfg = state.layout.read().await.clone();
        let mut last_draft_ocr_at: Option<Instant> = None;
        let mut two_card_watch_started_at: Option<Instant> = None;
        let two_card_last_fp: Arc<StdMutex<Option<ocr::StripFingerprint>>> =
            Arc::new(StdMutex::new(None));
        let draft_ocr_inflight = Arc::new(AtomicBool::new(false));
        let mut last_cursor_by_surface: HashMap<&'static str, overlay::OverlayCursorEvent> =
            HashMap::new();
        let mut last_cursor_sample_at: Option<Instant> = None;
        let mut main_paused_for_game = false;
        let mut prev_visible_surfaces: Vec<String> = Vec::new();
        let mut last_warmed_puuid: Option<String> = None;
        let mut in_game_probe_window_open = false;
        let mut dxgi_idle_since: Option<Instant> = None;
        let dxgi_release_inflight = Arc::new(AtomicBool::new(false));

        let mut ticker = tokio::time::interval(Duration::from_millis(100));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            let mut deleted_account = false;
            let mut expected_account = None;
            tokio::select! {
                Some(first_ws) = ws_rx.recv() => {
                    let mut next_ws = Some(first_ws);
                    while let Some((ev_conn_id, ws_ev)) = next_ws {
                        next_ws = ws_rx.try_recv().ok();
                        if ev_conn_id != ws_conn_id {
                            continue;
                        }
                        match ws_ev {
                            LcuWsEvent::Connected => {
                                ws_connected = true;
                                ws_next_retry_at = None;
                                if let Some(ref mut snap) = last_ok_snap {
                                    snap.transport = "websocket".to_string();
                                    // A same-port login change may have been missed during the gap.
                                    snap.invalidate_identity();
                                }
                                summoner_hydration_misses = 0;
                                sgp_hydration_misses = 0;
                                force_http_refresh = true;
                                force_session_refresh = true;
                                force_summoner_refresh = true;
                            }
                            LcuWsEvent::GameflowPhaseChanged(new_phase) => {
                                disconnect_since = None;
                                let prev_phase = last_ok_snap.as_ref().map(|s| s.phase.clone());
                                if let Some(ref mut snap) = last_ok_snap {
                                    snap.phase = new_phase.clone();
                                    snap.transport = "websocket".to_string();
                                    snap.updated_at_ms = lcu::now_ms();
                                } else if let Some(ref creds) = cached_creds {
                                    last_ok_snap = Some(ConnectionSnapshot {
                                        connected: true,
                                        source: creds.source.to_string(),
                                        transport: "websocket".to_string(),
                                        port: Some(creds.port),
                                        phase: new_phase.clone(),
                                        ..Default::default()
                                    });
                                }
                                if prev_phase.as_ref() != Some(&new_phase)
                                    && matches!(new_phase, GameflowPhase::ChampSelect | GameflowPhase::InProgress)
                                {
                                    spawn_tray_window_mode_advisory(
                                        app.clone(),
                                        cached_creds.as_ref().and_then(|c| c.install_dir.clone()),
                                    );
                                }
                                if !matches!(new_phase, GameflowPhase::InProgress) {
                                    state.dismiss_augments_watch();
                                }
                                summoner_hydration_misses = 0;
                                force_http_refresh = true;
                                force_session_refresh = true;
                            }
                            LcuWsEvent::GameflowSessionChanged { queue_id, game_id } => {
                                if let Some(ref mut snap) = last_ok_snap {
                                    snap.queue_id = queue_id;
                                    snap.game_id = game_id;
                                    snap.updated_at_ms = lcu::now_ms();
                                }
                            }
                            LcuWsEvent::ChampSelectUpdated => {
                                // Only refresh roster when already in ChampSelect; never bounce back
                                // from InProgress/Lobby/None on a late WS frame.
                                if let Some(ref snap) = last_ok_snap {
                                    if snap.phase == GameflowPhase::ChampSelect {
                                        let can_refresh = last_champ_select_refresh_at
                                            .map(|t| t.elapsed() >= Duration::from_millis(250))
                                            .unwrap_or(true);
                                        if can_refresh {
                                            last_champ_select_refresh_at = Some(Instant::now());
                                            spawn_live_roster_refresh(
                                                app.clone(),
                                                Arc::clone(&state),
                                                GameflowPhase::ChampSelect,
                                                snap.queue_id,
                                                false,
                                            );
                                        }
                                    }
                                }
                            }
                            LcuWsEvent::CurrentSummonerUpdated { deleted, puuid } => {
                                deleted_account = deleted;
                                let cached_puuid = last_ok_snap
                                    .as_ref()
                                    .and_then(|s| s.summoner.as_ref())
                                    .map(|u| u.puuid.as_str());
                                let changed = deleted || cached_puuid.is_none()
                                    || puuid.as_deref().is_some_and(|p| Some(p) != cached_puuid);
                                let throttle_elapsed = last_summoner_ws_refresh_at
                                    .map(|t| t.elapsed() >= Duration::from_millis(750))
                                    .unwrap_or(true);
                                if changed {
                                    expected_account = puuid;
                                    if let Some(snap) = last_ok_snap.as_mut() {
                                        snap.invalidate_identity();
                                    }
                                }
                                if changed || throttle_elapsed {
                                    force_http_refresh = true;
                                    force_summoner_refresh = true;
                                    summoner_hydration_misses = 0;
                                    sgp_hydration_misses = 0;
                                    last_summoner_ws_refresh_at = Some(Instant::now());
                                }
                            }
                            LcuWsEvent::Disconnected(reason) => {
                                tracing::debug!("LCU WS disconnected: {reason}");
                                ws_conn_id = ws_conn_id.wrapping_add(1);
                                ws_connected = false;
                                if let Some(handle) = ws_task.take() {
                                    handle.abort();
                                }
                                ws_creds_key = None;
                                ws_next_retry_at = Some(Instant::now() + Duration::from_secs(3));
                                if let Some(ref mut snap) = last_ok_snap {
                                    snap.transport = "http-poll".to_string();
                                }
                                force_http_refresh = true;
                            }
                        }
                    }
                }

                Some(hk) = hotkey_rx.recv() => {
                    let now = Instant::now();
                    match hk {
                        HotkeyAction::TriggerOcr => {
                            let preview_active = state.preview_until.read().await.map(|d| now < d).unwrap_or(false);
                            let game_rect = overlay::find_riot_game_client_rect();
                            let has_game_win = game_rect.is_some();

                            // Fire whenever RiotWindowClass is live on screen (never drop on transient LCU phase lag)
                            if has_game_win || preview_active {
                                tracker.invalidate();
                                let phase = state.connection.read().await.phase.clone();
                                let _ = app.emit(
                                    "hotkey:ocr-trigger",
                                    OcrTriggerEvent {
                                        timestamp_ms: lcu::now_ms(),
                                        phase,
                                        preview: preview_active,
                                    },
                                );
                                // Trigger PaddleOCR + presence watcher (auto-updates on reroll, stays open while thinking)
                                if has_game_win {
                                    spawn_augment_ocr_watcher(
                                        app.clone(),
                                        Arc::clone(&state),
                                        game_rect,
                                        None,
                                    );
                                }
                            }
                        }
                        HotkeyAction::ToggleSideOverlays => {
                            let prev = state.side_overlays_visible.load(Ordering::Relaxed);
                            let next = !prev;
                            state.side_overlays_visible.store(next, Ordering::Relaxed);
                            tracing::info!("Toggled side overlays visibility -> {}", next);
                            tracker.invalidate();
                        }
                    }
                }

                Some(reply) = refresh_rx.recv() => {
                    pending_refresh_replies.push(reply);
                    while let Ok(extra) = refresh_rx.try_recv() {
                        pending_refresh_replies.push(extra);
                    }
                    force_http_refresh = true;
                    force_session_refresh = true;
                    force_summoner_refresh = true;
                    last_discover_at = None;
                    idle_discover_misses = 0;
                    summoner_hydration_misses = 0;
                    sgp_hydration_misses = 0;
                }

                _ = ticker.tick() => {}
            }

            let now = Instant::now();

            if now >= next_hex_retry_check {
                next_hex_retry_check = now + Duration::from_secs(5);
                if state.hex_loads.retry_due(now) {
                    let st = Arc::clone(&state);
                    let handle = app.clone();
                    tauri::async_runtime::spawn(async move {
                        st.ensure_hex_data_loaded(false, Some(&handle)).await;
                    });
                }
            }

            // 1. Handle temporary desktop preview timer from Settings (read-first to avoid 10Hz write lock)
            let (preview_rem, preview_expired) = {
                let deadline = *state.preview_until.read().await;
                match deadline {
                    Some(d) if now < d => (Some((d - now).as_secs().max(1)), false),
                    Some(_) => (None, true),
                    None => (None, false),
                }
            };
            if preview_expired {
                {
                    let mut guard = state.preview_until.write().await;
                    if guard.map(|d| now >= d).unwrap_or(false) {
                        *guard = None;
                    }
                }
                state.preview_surfaces.write().await.clear();
                emit_overlay_preview(&app, false);
                emit_ocr_clear_targeted(&app);
                overlay::hide_all_overlays(&app);
                // Re-broadcast persisted layout so unsaved preview opacity/coords never stick
                let saved_cfg = state.saved_layout_snapshot().await;
                let _ = app.emit("overlay:layout", &saved_cfg);
                tracker.invalidate();
            }

            // 2. Check OCR-driven augment overlay presence flag (auto-cleared when modal closes)
            let augments_active = state.augments_active.load(Ordering::Acquire);
            if prev_augments_active && !augments_active {
                if let Ok(mut g) = auto_probe_last_fp.lock() {
                    *g = None;
                }
            }
            prev_augments_active = augments_active;

            // 3. Throttled credential discovery, WS lifecycle, & HTTP snapshot reconciliation
            let is_manual_refresh = !pending_refresh_replies.is_empty();
            let in_progress_now = last_ok_snap
                .as_ref()
                .map(|s| s.phase == GameflowPhase::InProgress)
                .unwrap_or(false);
            let summoner_missing = last_ok_snap
                .as_ref()
                .map(|s| {
                    s.summoner
                        .as_ref()
                        .map(|u| u.puuid.trim().is_empty())
                        .unwrap_or(true)
                })
                .unwrap_or(false);
            let sgp_missing = last_ok_snap
                .as_ref()
                .map(|s| !s.sgp_ready || s.sgp_region.is_none())
                .unwrap_or(false);
            let poll_interval = compute_http_poll_interval(
                ws_connected,
                in_progress_now,
                summoner_missing,
                summoner_hydration_misses,
                sgp_missing,
                sgp_hydration_misses,
            );
            let should_poll = force_http_refresh
                || last_ok_snap.as_ref().is_some_and(|s| {
                    s.summoner.is_some() && s.identity_expired(now)
                })
                || last_http_poll_at
                    .map(|t| now.duration_since(t) >= poll_interval)
                    .unwrap_or(true);
            let polled_this_tick = should_poll;

            if should_poll {
                force_http_refresh = false;

                let had_cached_creds = cached_creds.is_some();
                if cached_creds.is_none() {
                    let discover_backoff = if idle_discover_misses >= 3 {
                        Duration::from_millis(3500)
                    } else {
                        Duration::from_millis(1500)
                    };
                    let can_discover = last_discover_at
                        .map(|t| now.duration_since(t) >= discover_backoff)
                        .unwrap_or(true);
                    if can_discover {
                        last_discover_at = Some(now);
                        cached_creds = discover_credentials_blocking().await;
                        if cached_creds.is_some() {
                            idle_discover_misses = 0;
                        } else {
                            idle_discover_misses = idle_discover_misses.saturating_add(1);
                        }
                    }
                }

                if let Some(mut creds) = cached_creds.clone() {
                    let mut poll_res = lcu::poll_snapshot_with_cache(
                        &http,
                        &creds,
                        last_ok_snap.as_ref(),
                        force_session_refresh,
                        force_summoner_refresh,
                    )
                    .await;

                    if poll_res.is_err() && had_cached_creds && !pending_refresh_replies.is_empty()
                    {
                        last_discover_at = Some(Instant::now());
                        let rediscovered = discover_credentials_blocking().await;
                        if let Some(fresh_creds) = rediscovered {
                            if fresh_creds.port != creds.port || fresh_creds.token != creds.token {
                                ws_conn_id = ws_conn_id.wrapping_add(1);
                                ws_connected = false;
                                ws_creds_key = None;
                                ws_next_retry_at = None;
                                if let Some(handle) = ws_task.take() {
                                    handle.abort();
                                }
                                last_ok_snap = None;
                                cached_creds = Some(fresh_creds.clone());
                                creds = fresh_creds;
                                poll_res = lcu::poll_snapshot_with_cache(
                                    &http,
                                    &creds,
                                    None,
                                    true,
                                    true,
                                )
                                .await;
                            }
                        }
                    }

                    match poll_res {
                        Ok(mut snap) => {
                            if deleted_account || expected_account.as_deref().is_some_and(|p| {
                                snap.summoner.as_ref().is_some_and(|s| s.puuid != p)
                            }) {
                                // A lagging HTTP response must not restore the previous account.
                                snap.invalidate_identity();
                            }
                            force_session_refresh = false;
                            force_summoner_refresh = false;
                            if snap
                                .summoner
                                .as_ref()
                                .map(|u| !u.puuid.trim().is_empty())
                                .unwrap_or(false)
                            {
                                summoner_hydration_misses = 0;
                            } else {
                                summoner_hydration_misses =
                                    summoner_hydration_misses.saturating_add(1);
                            }
                            if snap.sgp_ready && snap.sgp_region.is_some() {
                                sgp_hydration_misses = 0;
                            } else if snap.summoner.is_some() {
                                sgp_hydration_misses = sgp_hydration_misses.saturating_add(1);
                            }
                            let prev_phase = last_ok_snap.as_ref().map(|s| s.phase.clone());
                            if ws_connected {
                                snap.transport = "websocket".to_string();
                            }
                            disconnect_since = None;
                            {
                                let mut cguard = state.lcu_creds.write().await;
                                *cguard = Some(creds.clone());
                            }
                            let entered_match_stage = prev_phase.as_ref() != Some(&snap.phase)
                                && matches!(
                                    snap.phase,
                                    GameflowPhase::ChampSelect | GameflowPhase::InProgress
                                );
                            last_ok_snap = Some(snap);

                            if entered_match_stage {
                                spawn_tray_window_mode_advisory(
                                    app.clone(),
                                    creds.install_dir.clone(),
                                );
                            }

                            // Ensure WS connection is running for these credentials
                            let key = (creds.port, creds.token.clone());
                            let can_retry_ws = ws_next_retry_at
                                .map(|t| Instant::now() >= t)
                                .unwrap_or(true);
                            if ws_creds_key.as_ref() != Some(&key) && can_retry_ws {
                                if let Some(handle) = ws_task.take() {
                                    handle.abort();
                                }
                                ws_conn_id = ws_conn_id.wrapping_add(1);
                                ws_connected = false;
                                ws_creds_key = Some(key);
                                ws_task = Some(ws::spawn_lcu_ws(ws_conn_id, creds, ws_tx.clone()));
                            }
                        }
                        Err(e) => {
                            tracing::debug!("LCU snapshot poll failed: {e}");
                            force_summoner_refresh = false;
                            summoner_hydration_misses = 0;
                            sgp_hydration_misses = 0;
                            cached_creds = None;
                            {
                                let mut cguard = state.lcu_creds.write().await;
                                *cguard = None;
                            }
                            ws_conn_id = ws_conn_id.wrapping_add(1);
                            ws_connected = false;
                            ws_creds_key = None;
                            ws_next_retry_at = None;
                            if let Some(handle) = ws_task.take() {
                                handle.abort();
                            }
                            disconnect_since.get_or_insert_with(Instant::now);
                            last_ok_snap = None;
                        }
                    }
                } else {
                    force_summoner_refresh = false;
                    summoner_hydration_misses = 0;
                    sgp_hydration_misses = 0;
                    disconnect_since.get_or_insert_with(Instant::now);
                    last_ok_snap = None;
                }

                last_http_poll_at = Some(Instant::now());
            }

            let now = Instant::now();

            let (effective_snap, hard_disconnected) = if let Some(ref snap) = last_ok_snap {
                (snap.clone(), false)
            } else if is_manual_refresh || deleted_account || expected_account.is_some() {
                (ConnectionSnapshot::default(), true)
            } else {
                let started = *disconnect_since.get_or_insert(now);
                if now.duration_since(started) >= Duration::from_secs(3) {
                    (ConnectionSnapshot::default(), true)
                } else {
                    // Within 3s debounce window: keep live state intact so single LCU hiccups never wipe match progress
                    let prev = state.connection.read().await.clone();
                    (prev, false)
                }
            };

            let current_account = effective_snap.summoner.as_ref().map(|s| s.puuid.as_str());
            let account_hydrated = current_account.is_some() && last_emitted_snap.summoner.is_none();
            let account_changed = deleted_account
                || matches!((last_account.as_deref(), expected_account.as_deref()), (Some(old), Some(new)) if old != new)
                || matches!((last_account.as_deref(), current_account), (Some(old), Some(new)) if old != new);
            if account_changed {
                active_game_id = None;
                post_game_tracker = PostGameSyncTracker::default();
                state.post_game_sync_gen.fetch_add(1, Ordering::SeqCst);
                *state.personal_aug_cache.write().await = None;
                state.live_player_fetch_cooldown.write().await.clear();
                last_warmed_puuid = None;
                clear_live_state(&app, &state).await;
            }
            // Retain only the last verified key across logout so a later login can
            // invalidate any match context collected while the account was unknown.
            if current_account.is_some() && current_account != last_account.as_deref() {
                last_account = current_account.map(str::to_owned);
            }

            // The game ID is internal, but keep it up to date for the
            // disconnect debounce fallback, even when the UI is unchanged.
            let snap_changed = !effective_snap.semantically_eq(&last_emitted_snap);
            if !snap_changed && last_emitted_snap.game_id != effective_snap.game_id {
                state.connection.write().await.game_id = effective_snap.game_id;
                last_emitted_snap.game_id = effective_snap.game_id;
            }
            if snap_changed {
                {
                    let mut guard = state.connection.write().await;
                    *guard = effective_snap.clone();
                }
                last_emitted_snap = effective_snap.clone();
                let _ = app.emit_to("main", "lcu:state", &effective_snap);
            }

            if polled_this_tick && !pending_refresh_replies.is_empty() {
                for tx in pending_refresh_replies.drain(..) {
                    let _ = tx.send(effective_snap.clone());
                }
            }

            // 3.5 Drive live roster sync & 1s Live Client Data polling on phase transitions
            let current_live_phase = if hard_disconnected {
                GameflowPhase::Disconnected
            } else {
                effective_snap.phase.clone()
            };
            let new_game = loadout::switched_game(&mut active_game_id, &current_live_phase, effective_snap.game_id);
            if new_game || (!account_changed && last_live_phase == GameflowPhase::InProgress
                && current_live_phase == GameflowPhase::ChampSelect)
            {
                clear_live_state(&app, &state).await;
                last_live_client_poll_at = None;
            }
            state.in_progress_active.store(
                current_live_phase == GameflowPhase::InProgress,
                Ordering::Release,
            );
            // Pre-warm personal augment history RAM cache as soon as LCU connects in lobby (EcoQoS)
            if current_live_phase != GameflowPhase::InProgress {
                if let Some(puuid) = effective_snap
                    .summoner
                    .as_ref()
                    .map(|s| s.puuid.as_str())
                    .filter(|p| !p.trim().is_empty())
                {
                    if last_warmed_puuid.as_deref() != Some(puuid) {
                        last_warmed_puuid = Some(puuid.to_string());
                        let st_warm = Arc::clone(&state);
                        let p_warm = puuid.to_string();
                        tauri::async_runtime::spawn(async move {
                            let _ = st_warm.get_personal_augment_map_cached(&p_warm).await;
                        });
                    }
                }
            }
            match post_game_tracker.observe(
                &current_live_phase,
                effective_snap.summoner.as_ref().map(|s| s.puuid.as_str()),
                effective_snap.queue_id,
                effective_snap.game_id,
                lcu::now_ms(),
            ) {
                PostGameSyncAction::CancelPending => {
                    state.post_game_sync_gen.fetch_add(1, Ordering::SeqCst);
                }
                PostGameSyncAction::TriggerSync(ctx) => {
                    spawn_post_game_match_sync(app.clone(), Arc::clone(&state), ctx);
                }
                PostGameSyncAction::None => {}
            }
            let hydrate_roster = account_hydrated
                && matches!(current_live_phase, GameflowPhase::ChampSelect | GameflowPhase::InProgress);
            if current_live_phase != last_live_phase || account_changed || new_game || hydrate_roster {
                last_live_phase = current_live_phase.clone();
                two_card_watch_started_at = None;
                if let Ok(mut g) = two_card_last_fp.lock() {
                    *g = None;
                }
                if let Ok(mut g) = auto_probe_last_fp.lock() {
                    *g = None;
                }
                match current_live_phase {
                    GameflowPhase::ChampSelect | GameflowPhase::InProgress => {
                        last_champ_select_refresh_at = Some(now);
                        spawn_live_roster_refresh(
                            app.clone(),
                            Arc::clone(&state),
                            current_live_phase.clone(),
                            effective_snap.queue_id,
                            false,
                        );
                    }
                    _ if !account_changed => {
                        clear_live_state(&app, &state).await;
                    }
                    _ => {}
                }
            }

            if current_live_phase == GameflowPhase::InProgress {
                let should_poll_live = last_live_client_poll_at
                    .map(|t| now.duration_since(t) >= Duration::from_millis(500))
                    .unwrap_or(true);
                if should_poll_live
                    && live_client_inflight
                        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                        .is_ok()
                {
                    last_live_client_poll_at = Some(now);
                    let flag = Arc::clone(&live_client_inflight);
                    let app_lc = app.clone();
                    let state_lc = Arc::clone(&state);
                    let my_session_gen = state.session_gen.load(Ordering::SeqCst);
                    tauri::async_runtime::spawn(async move {
                        let ddragon = Arc::clone(&*state_lc.ddragon.read().await);
                        let fallback_champ = state_lc.live_game.read().await.local_champion_id;

                        if let Some(mut next_lc) = live::poll_live_client_data(
                            &state_lc.live_http,
                            &ddragon,
                            fallback_champ,
                        )
                        .await
                        {
                            // Abort immediately if match ended or phase switched while HTTP poll was in flight
                            if state_lc.session_gen.load(Ordering::SeqCst) != my_session_gen {
                                flag.store(false, Ordering::Release);
                                return;
                            }

                            let hero_id = if next_lc.active_champion_id > 0 {
                                next_lc.active_champion_id
                            } else {
                                fallback_champ
                            };
                            let effective_build = state_lc.live_build(&app_lc, hero_id, my_session_gen);

                            if state_lc.session_gen.load(Ordering::SeqCst) != my_session_gen {
                                flag.store(false, Ordering::Release);
                                return;
                            }

                            // Read picked_augments/special_rules AFTER all network awaits
                            // so manual clicks or OCR picks during the poll are never overwritten
                            state_lc
                                .enrich_live_client_derived(
                                    &mut next_lc,
                                    hero_id,
                                    effective_build,
                                )
                                .await;

                            state_lc.publish_live_client(&app_lc, next_lc, my_session_gen, false).await;
                        }
                        flag.store(false, Ordering::Release);
                    });
                }
            }

            // 4. Drive overlays unless desktop preview is currently active
            let layout_ver = state.layout_version.load(Ordering::Relaxed);
            if layout_ver != cached_layout_ver {
                cached_layout_cfg = state.layout.read().await.clone();
                cached_layout_ver = layout_ver;
            }
            let cfg = &cached_layout_cfg;
            let game_rect = if preview_rem.is_some()
                || effective_snap.phase == GameflowPhase::InProgress
            {
                overlay::find_riot_game_client_rect()
            } else {
                None
            };
            let game_window_found = game_rect.is_some();
            let side_visible = state.side_overlays_visible.load(Ordering::Relaxed);

            if let Some(rem) = preview_rem {
                was_preview = true;
                let recorded = state.preview_surfaces.read().await.clone();
                let visible_surfaces = if !recorded.is_empty() {
                    recorded
                } else {
                    let mut fallback = Vec::new();
                    if cfg.augments.enabled {
                        fallback.push("overlay-augments".to_string());
                    }
                    if cfg.death.enabled {
                        fallback.push("overlay-death".to_string());
                    }
                    if cfg.build.enabled {
                        fallback.push("overlay-build".to_string());
                    }
                    if cfg.players.enabled {
                        fallback.push("overlay-players".to_string());
                    }
                    fallback
                };
                let ev = OverlayStateEvent {
                    preview_active: true,
                    preview_remaining_sec: rem,
                    visible_surfaces,
                    phase: effective_snap.phase.clone(),
                    game_window_found,
                    side_overlays_visible: side_visible,
                    augments_active,
                };
                if last_overlay_event.as_ref() != Some(&ev) {
                    last_overlay_event = Some(ev.clone());
                    let _ = app.emit_to("main", "overlay:state", &ev);
                }
                continue;
            }

            if was_preview {
                was_preview = false;
                tracker.invalidate();
            }

            let mut visible_surfaces: Vec<String> = Vec::new();
            let mut augments_shown = false;

            if hard_disconnected || !state.frontend_booted.load(Ordering::Acquire) {
                tracker.hide_all(&app);
            } else {
                match effective_snap.phase {
                    GameflowPhase::InProgress => {
                        if let Some(rect) = game_rect {
                            tracker.sync_hide(&app, "overlay-draft");

                            let death_active = {
                                let lc = state.live_client.read().await;
                                lc.connected
                                    && ((lc.is_dead && lc.respawn_timer > 0.5)
                                        || lc.economy_hint.is_some())
                            };
                            // Hide death bar while augment picker is active so the raised augment overlay
                            // sits cleanly above native cards with zero overlap during death-round picks.
                            if death_active && !augments_active {
                                if tracker.sync_show(
                                    &app,
                                    "overlay-death",
                                    rect,
                                    &cfg.death,
                                    layout_ver,
                                ) {
                                    visible_surfaces.push("overlay-death".to_string());
                                }
                            } else {
                                tracker.sync_hide(&app, "overlay-death");
                            }

                            if augments_active {
                                let mut aug_box = cfg.augments.clone();
                                let is_four_cards = state
                                    .last_ocr_result
                                    .read()
                                    .await
                                    .as_ref()
                                    .map(|r| r.card_count == 4 || r.slots.len() == 4)
                                    .unwrap_or(false);
                                if is_four_cards {
                                    aug_box.x = 0.115;
                                    aug_box.w = 0.77;
                                }
                                if tracker.sync_show(
                                    &app,
                                    "overlay-augments",
                                    rect,
                                    &aug_box,
                                    layout_ver,
                                ) {
                                    visible_surfaces.push("overlay-augments".to_string());
                                    augments_shown = true;
                                }
                            } else {
                                tracker.sync_hide(&app, "overlay-augments");

                                // Smart-windowed silent KIWI auto-detect (0% CPU during normal combat!)
                                if cfg.auto_detect_augments
                                    && cfg.augments.enabled
                                    && !ocr::is_scoreboard_tab_held()
                                {
                                    let due = last_auto_probe_at
                                        .map(|t| now.duration_since(t) >= Duration::from_millis(300))
                                        .unwrap_or(true);
                                    if due {
                                        // Copy scalar fields and drop live_client read lock BEFORE locking auto_detect
                                        let (is_kiwi, lc_connected, lc_game_time, lc_is_dead, level) = {
                                            let lc = state.live_client.read().await;
                                            let kiwi = matches!(
                                                effective_snap.queue_id,
                                                Some(2400) | Some(3270)
                                            ) || lc.game_mode.eq_ignore_ascii_case("KIWI");
                                            (kiwi, lc.connected, lc.game_time, lc.is_dead, lc.active_level)
                                        };
                                        let should_probe = {
                                            let mut ad = state.auto_detect.write().await;
                                            if is_kiwi && lc_connected {
                                                ad.observe_level(now, level);
                                            }
                                            ad.should_probe_now(
                                                now,
                                                is_kiwi,
                                                lc_connected,
                                                lc_game_time,
                                                lc_is_dead,
                                            )
                                        };
                                        in_game_probe_window_open = should_probe;
                                        if should_probe
                                            && auto_probe_inflight
                                                .compare_exchange(
                                                    false,
                                                    true,
                                                    Ordering::AcqRel,
                                                    Ordering::Acquire,
                                                )
                                                .is_ok()
                                        {
                                            last_auto_probe_at = Some(now);
                                            spawn_silent_augment_auto_probe(
                                                app.clone(),
                                                Arc::clone(&state),
                                                rect,
                                                Arc::clone(&auto_probe_inflight),
                                                Arc::clone(&auto_probe_last_fp),
                                            );
                                        }
                                    }
                                } else if !cfg.auto_detect_augments || !cfg.augments.enabled {
                                    in_game_probe_window_open = false;
                                }
                            }

                            if side_visible {
                                if tracker.sync_show(
                                    &app,
                                    "overlay-build",
                                    rect,
                                    &cfg.build,
                                    layout_ver,
                                ) {
                                    visible_surfaces.push("overlay-build".to_string());
                                }
                                if tracker.sync_show(
                                    &app,
                                    "overlay-players",
                                    rect,
                                    &cfg.players,
                                    layout_ver,
                                ) {
                                    visible_surfaces.push("overlay-players".to_string());
                                }
                            } else {
                                tracker.sync_hide(&app, "overlay-build");
                                tracker.sync_hide(&app, "overlay-players");
                            }
                        } else {
                            tracker.hide_all(&app);
                        }
                    }
                    GameflowPhase::ChampSelect => {
                        tracker.sync_hide(&app, "overlay-augments");
                        tracker.sync_hide(&app, "overlay-death");
                        tracker.sync_hide(&app, "overlay-build");
                        tracker.sync_hide(&app, "overlay-players");

                        let lobby_anchor = overlay::find_riot_lobby_client_rect();

                        // Pre-pick ARAM/KIWI Champion Cards: fast LCU poll + PaddleOCR directly on
                        // RCLIENT «选择你的英雄» cards while local_champion_id == 0 (0% CPU after picking!).
                        let is_aram_or_kiwi = matches!(
                            effective_snap.queue_id,
                            Some(2400) | Some(3270) | Some(450)
                        );
                        if is_aram_or_kiwi {
                            let (need_fast_poll, need_card_ocr, watching_third_card) = {
                                let lg = state.live_game.read().await;
                                let unpicked = lg.phase != GameflowPhase::ChampSelect || lg.local_champion_id == 0;
                                // Keep retrying OCR while unpicked whenever fewer than 2 valid cards are found
                                // OR any slot in a 2/3-card layout is still unrecognized (0) — heals card flip-in misses!
                                let valid_offered = lg.offered_champion_ids.iter().filter(|&&id| id > 0).count();
                                let has_missing_slot = lg.offered_champion_ids.iter().any(|&id| id <= 0);
                                let base_need = unpicked && (valid_offered < 2 || has_missing_slot);
                                // Delayed 3rd-card watch: when 2 complete cards are shown and player has not picked yet,
                                // keep a bounded 15s low-frequency (750ms) pixel-hash-gated 3-card probe so delayed
                                // 3rd-card reveals upgrade smoothly with near-0% CPU when the screen is static.
                                let two_card_complete =
                                    unpicked && lg.offered_champion_ids.len() == 2 && valid_offered == 2;
                                let watch_third = if two_card_complete {
                                    let started = *two_card_watch_started_at.get_or_insert(now);
                                    now.duration_since(started) < Duration::from_secs(15)
                                } else {
                                    two_card_watch_started_at = None;
                                    if let Ok(mut g) = two_card_last_fp.lock() {
                                        *g = None;
                                    }
                                    false
                                };
                                (unpicked, base_need || watch_third, watch_third && !base_need)
                            };
                            if need_fast_poll {
                                // WS already pushes ChampSelectUpdated live; keep HTTP fallback gentle (2s)
                                // so Phase 2 teammate enrichment is not repeatedly cancelled mid-flight.
                                let due = last_champ_select_refresh_at
                                    .map(|t| t.elapsed() >= Duration::from_millis(2000))
                                    .unwrap_or(true);
                                if due {
                                    last_champ_select_refresh_at = Some(Instant::now());
                                    spawn_live_roster_refresh(
                                        app.clone(),
                                        Arc::clone(&state),
                                        GameflowPhase::ChampSelect,
                                        effective_snap.queue_id,
                                        false,
                                    );
                                }
                            }
                            if need_card_ocr {
                                if let Some(anchor) = lobby_anchor {
                                    let ocr_interval = if watching_third_card {
                                        Duration::from_millis(750)
                                    } else {
                                        Duration::from_millis(550)
                                    };
                                    let ocr_due = last_draft_ocr_at
                                        .map(|t| t.elapsed() >= ocr_interval)
                                        .unwrap_or(true);
                                    if ocr_due
                                        && draft_ocr_inflight
                                            .compare_exchange(
                                                false,
                                                true,
                                                Ordering::AcqRel,
                                                Ordering::Acquire,
                                            )
                                            .is_ok()
                                    {
                                        last_draft_ocr_at = Some(now);
                                        let app_c = app.clone();
                                        let st_c = Arc::clone(&state);
                                        let flag_c = Arc::clone(&draft_ocr_inflight);
                                        let fp_c = Arc::clone(&two_card_last_fp);
                                        let prev_fp = fp_c.lock().ok().and_then(|g| *g);
                                        // Guard against match-exit stale writes with session_gen (NOT live_sync_gen),
                                        // so concurrent ChampSelect WS/HTTP roster refreshes never drop valid card OCR!
                                        let sgen_c = state.session_gen.load(Ordering::SeqCst);
                                        tauri::async_runtime::spawn(async move {
                                            let dd = Arc::clone(&*st_c.ddragon.read().await);
                                            let existing_cards = st_c
                                                .live_game
                                                .read()
                                                .await
                                                .offered_champion_ids
                                                .clone();
                                            let dd_ocr = Arc::clone(&dd);
                                            let res = tokio::task::spawn_blocking(move || {
                                                ocr::run_champ_select_cards_ocr_with_fp(
                                                    anchor,
                                                    &dd_ocr,
                                                    &existing_cards,
                                                    prev_fp,
                                                )
                                            })
                                            .await;
                                            if let Ok((ids, next_fp)) = res {
                                                if let Ok(mut g) = fp_c.lock() {
                                                    *g = next_fp;
                                                }
                                                let has_any_valid = ids.iter().any(|&id| id > 0);
                                                if has_any_valid
                                                    && st_c.session_gen.load(Ordering::SeqCst) == sgen_c
                                                    && st_c.connection.read().await.phase
                                                        == GameflowPhase::ChampSelect
                                                {
                                                    let updated = {
                                                        let mut lg = st_c.live_game.write().await;
                                                        let merged = ocr::merge_champ_select_cards(
                                                            &lg.offered_champion_ids,
                                                            &ids,
                                                        );
                                                        let merged_valid = merged
                                                            .iter()
                                                            .filter(|&&id| id > 0)
                                                            .count();
                                                        if lg.local_champion_id == 0
                                                            && merged_valid >= 2
                                                            && lg.offered_champion_ids != merged
                                                        {
                                                            lg.offered_champion_ids = merged;
                                                            lg.updated_at_ms = lcu::now_ms();
                                                            Some(lg.clone())
                                                        } else {
                                                            None
                                                        }
                                                    };
                                                    if let Some(mut snap) = updated {
                                                        let st_mem = Arc::clone(&st_c.storage);
                                                        let dd_mem = Arc::clone(&dd);
                                                        if let Ok(enriched) =
                                                            tokio::task::spawn_blocking(move || {
                                                                let _prio = ocr::BgThreadPriorityGuard::enter();
                                                                live::refresh_personal_memory_for_snapshot(
                                                                    &mut snap,
                                                                    &st_mem,
                                                                    &dd_mem,
                                                                );
                                                                snap
                                                            })
                                                            .await
                                                        {
                                                            let final_snap = {
                                                                let mut lg = st_c.live_game.write().await;
                                                                for (cid, mem) in enriched.personal_champion_stats {
                                                                    lg.personal_champion_stats.insert(cid, mem);
                                                                }
                                                                if lg.phase == GameflowPhase::ChampSelect {
                                                                    Some(lg.clone())
                                                                } else {
                                                                    None
                                                                }
                                                            };
                                                            if let Some(to_emit) = final_snap {
                                                                emit_live_snapshot_targeted(&app_c, &to_emit);
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                            flag_c.store(false, Ordering::Release);
                                        });
                                    }
                                }
                            }
                        }

                        // Hide draft overlay when Riot lobby client is minimized/absent or overlays are hidden
                        if side_visible {
                            if let Some(anchor) = lobby_anchor {
                                if tracker.sync_show(
                                    &app,
                                    "overlay-draft",
                                    anchor,
                                    &cfg.draft,
                                    layout_ver,
                                ) {
                                    visible_surfaces.push("overlay-draft".to_string());
                                }
                            } else {
                                tracker.sync_hide(&app, "overlay-draft");
                            }
                        } else {
                            tracker.sync_hide(&app, "overlay-draft");
                        }
                    }
                    _ => {
                        tracker.hide_all(&app);
                    }
                }
            }

            // Release DXGI Desktop Duplication after 30s outside any active capture/probe window so DWM
            // can drop forced desktop-duplication composition during normal live combat without
            // cold-recreating D3D11/DXGI on every death or reroll window.
            if effective_snap.phase != GameflowPhase::InProgress {
                in_game_probe_window_open = false;
            }
            let dxgi_needed = augments_active
                || auto_probe_inflight.load(Ordering::Acquire)
                || draft_ocr_inflight.load(Ordering::Acquire)
                || (effective_snap.phase == GameflowPhase::InProgress && in_game_probe_window_open)
                || (effective_snap.phase == GameflowPhase::ChampSelect
                    && state.live_game.read().await.local_champion_id == 0);
            if dxgi_needed || !ocr::dxgi_capture::has_active_session() {
                dxgi_idle_since = None;
            } else {
                let since = *dxgi_idle_since.get_or_insert(now);
                if now.duration_since(since) >= Duration::from_secs(30)
                    && dxgi_release_inflight
                        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                        .is_ok()
                {
                    dxgi_idle_since = None;
                    let rel_flag = Arc::clone(&dxgi_release_inflight);
                    tauri::async_runtime::spawn(async move {
                        let _ = tokio::task::spawn_blocking(|| {
                            let _prio = ocr::BgThreadPriorityGuard::enter();
                            ocr::dxgi_capture::release_session();
                        })
                        .await;
                        rel_flag.store(false, Ordering::Release);
                    });
                }
            }

            // Catch-up push for newly visible overlays so hidden-window IPC gating never shows stale data
            for surf in &visible_surfaces {
                if !prev_visible_surfaces.iter().any(|p| p == surf) {
                    match surf.as_str() {
                        "overlay-build" => {
                            let lc = state.live_client.read().await.clone();
                            let _ = app.emit_to("overlay-build", "live:client", &lc);
                            let lg = state.live_game.read().await.clone();
                            let _ = app.emit_to("overlay-build", "live:snapshot", &lg);
                            let cid = if lc.active_champion_id > 0 {
                                lc.active_champion_id
                            } else {
                                lg.local_champion_id
                            };
                            if cid > 0 {
                                if let Some(b) = state.hero_builds.get(cid) {
                                    let _ = app.emit_to("overlay-build", "live:hero-build", &*b);
                                }
                            }
                        }
                        "overlay-death" => {
                            let lc = state.live_client.read().await.clone();
                            let _ = app.emit_to("overlay-death", "live:client", &lc);
                        }
                        "overlay-players" => {
                            let lg = state.live_game.read().await.clone();
                            let _ = app.emit_to("overlay-players", "live:snapshot", &lg);
                        }
                        "overlay-draft" => {
                            let lg = state.live_game.read().await.clone();
                            let _ = app.emit_to("overlay-draft", "live:snapshot", &lg);
                        }
                        _ => {}
                    }
                }
            }
            prev_visible_surfaces = visible_surfaces.clone();

            // Catch-up push to `main` when returning from tray-hide (ChampSelect) or
            // single-monitor game occlusion (InProgress).
            // Dual-monitor side-by-side keeps `is_main_occluded_by_game == false` and stays live!
            match effective_snap.phase {
                GameflowPhase::InProgress => {
                    if is_main_occluded_by_game_with_rect(&app, Some(game_rect)) {
                        main_paused_for_game = true;
                    } else if main_paused_for_game {
                        main_paused_for_game = false;
                        let lg = state.live_game.read().await.clone();
                        let _ = app.emit_to("main", "live:snapshot", &lg);
                    }
                }
                GameflowPhase::ChampSelect => {
                    if is_main_occluded_by_game_with_rect(&app, Some(game_rect)) {
                        main_paused_for_game = true;
                    } else if main_paused_for_game {
                        main_paused_for_game = false;
                        let lg = state.live_game.read().await.clone();
                        let _ = app.emit_to("main", "live:snapshot", &lg);
                    }
                }
                _ => {
                    main_paused_for_game = false;
                }
            }

            // Sample read-only cursor coordinates at <= 150ms ONLY for visible hover-enabled overlays
            // (and skip `overlay-augments` completely when none of the current slots have a patch note!)
            let cursor_due = last_cursor_sample_at
                .map(|t| now.duration_since(t) >= Duration::from_millis(150))
                .unwrap_or(true);
            if cursor_due {
                last_cursor_sample_at = Some(now);
                let aug_has_patch_tip = if visible_surfaces.iter().any(|s| s == "overlay-augments") {
                    let pn = Arc::clone(&*state.patch_notes.read().await);
                    if pn.augments.is_empty() {
                        false
                    } else {
                        let ocr_guard = state.last_ocr_result.read().await;
                        ocr_guard
                            .as_ref()
                            .map(|ev| {
                                ev.slots.iter().any(|s| {
                                    s.augment_id
                                        .map(|id| pn.augments.contains_key(&id))
                                        .unwrap_or(false)
                                })
                            })
                            .unwrap_or(false)
                    }
                } else {
                    false
                };

                for hover_label in ["overlay-draft", "overlay-augments"] {
                    let active = visible_surfaces.iter().any(|s| s == hover_label)
                        && (hover_label != "overlay-augments" || aug_has_patch_tip);
                    if active {
                        if let Some(cur) = overlay::sample_cursor_in_overlay(&app, hover_label) {
                            if last_cursor_by_surface.get(hover_label) != Some(&cur) {
                                last_cursor_by_surface.insert(hover_label, cur);
                                let _ = app.emit_to(hover_label, "overlay:cursor", cur);
                            }
                        }
                    } else if last_cursor_by_surface.remove(hover_label).is_some() {
                        let _ = app.emit_to(
                            hover_label,
                            "overlay:cursor",
                            overlay::OverlayCursorEvent {
                                inside: false,
                                nx: -1.0,
                                ny: -1.0,
                            },
                        );
                    }
                }
            }

            let ev = OverlayStateEvent {
                preview_active: false,
                preview_remaining_sec: 0,
                visible_surfaces,
                phase: effective_snap.phase.clone(),
                game_window_found,
                side_overlays_visible: side_visible,
                augments_active: augments_shown,
            };
            if last_overlay_event.as_ref() != Some(&ev) {
                last_overlay_event = Some(ev.clone());
                let _ = app.emit_to("main", "overlay:state", &ev);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_refresh_cannot_restore_an_older_sample_at_the_same_timestamp() {
        let current = LiveClientSnapshot {
            connected: true,
            is_dead: true,
            updated_at_ms: 123,
            live_sequence: 42,
            augment_revision: 8,
            ..Default::default()
        };
        let mut stale = LiveClientSnapshot {
            is_dead: false,
            live_sequence: 41,
            ..current.clone()
        };
        assert!(!prepare_live_commit(&current, &mut stale, 8, true));
    }

    #[test]
    fn only_committed_polls_count_a_death_once() {
        let mut current = LiveClientSnapshot {
            connected: true,
            augment_revision: 7,
            ..Default::default()
        };
        let mut dead = LiveClientSnapshot {
            is_dead: true,
            ..current.clone()
        };
        // A correction overtakes the first poll on the grey screen.
        assert!(!prepare_live_commit(&current, &mut dead, 8, false));
        assert_eq!(dead.death_audit_count, 0);
        let mut corrected = LiveClientSnapshot {
            augment_revision: 8,
            ..current.clone()
        };
        assert!(prepare_live_commit(&current, &mut corrected, 8, true));
        assert_eq!(corrected.death_audit_count, 0);
        current = corrected;

        dead.augment_revision = 8;
        for _ in 0..2 {
            let mut next = dead.clone();
            assert!(prepare_live_commit(&current, &mut next, 8, false));
            assert_eq!(next.death_audit_count, 1);
            current = next;
        }
        let mut refreshed = current.clone();
        assert!(prepare_live_commit(&current, &mut refreshed, 8, true));
        assert_eq!(refreshed.death_audit_count, 1);
        let mut alive = LiveClientSnapshot {
            is_dead: false,
            ..dead.clone()
        };
        assert!(prepare_live_commit(&current, &mut alive, 8, false));
        assert!(prepare_live_commit(&alive, &mut dead, 8, false));
        assert_eq!(dead.death_audit_count, 2);
    }

    #[test]
    fn same_port_account_change_does_not_sync_previous_players_match() {
        let mut tracker = PostGameSyncTracker::default();
        tracker.observe(&GameflowPhase::InProgress, Some("first"), Some(2400), None, 1000);
        assert_eq!(
            tracker.observe(&GameflowPhase::Lobby, Some("second"), Some(2400), None, 2000),
            PostGameSyncAction::None
        );
    }

    #[test]
    fn champion_change_immediately_updates_live_build_target() {
        let prev = LiveClientSnapshot {
            connected: true,
            active_champion_id: 1,
            ..Default::default()
        };
        let next = LiveClientSnapshot {
            active_champion_id: 2,
            ..prev.clone()
        };
        assert!(live_client_should_emit(&prev, &next));
    }

    #[test]
    fn post_game_tracker_triggers_once_per_completed_match() {
        let mut tracker = PostGameSyncTracker::default();

        // Lobby / ChampSelect without entering InProgress never triggers
        assert_eq!(
            tracker.observe(&GameflowPhase::Lobby, Some("me"), Some(2400), None, 1000),
            PostGameSyncAction::None
        );
        assert_eq!(
            tracker.observe(&GameflowPhase::ChampSelect, Some("me"), Some(2400), None, 2000),
            PostGameSyncAction::None
        );
        assert_eq!(
            tracker.observe(&GameflowPhase::Lobby, Some("me"), Some(2400), None, 3000),
            PostGameSyncAction::None
        );

        // Entering InProgress cancels any stale pending sync; subsequent InProgress ticks enrich context
        assert_eq!(
            tracker.observe(&GameflowPhase::InProgress, None, None, None, 10_000),
            PostGameSyncAction::CancelPending
        );
        assert_eq!(
            tracker.observe(&GameflowPhase::InProgress, Some("me"), Some(2400), Some(123), 15_000),
            PostGameSyncAction::None
        );
        // Transient None queue_id during InProgress must not wipe known queue_id
        assert_eq!(
            tracker.observe(&GameflowPhase::InProgress, Some("me"), None, None, 20_000),
            PostGameSyncAction::None
        );

        // Leaving InProgress into WaitingForStats triggers exactly once
        assert_eq!(
            tracker.observe(&GameflowPhase::WaitingForStats, Some("me"), None, None, 25_000),
            PostGameSyncAction::TriggerSync(ActiveMatchContext {
                puuid: Some("me".to_string()),
                queue_id: Some(2400),
                game_id: Some(123),
                first_seen_in_progress_ms: 10_000,
                last_seen_in_progress_ms: 20_000,
            })
        );
        // Subsequent EndOfGame -> Lobby -> Matchmaking must NOT re-trigger
        assert_eq!(
            tracker.observe(&GameflowPhase::EndOfGame, Some("me"), Some(2400), None, 28_000),
            PostGameSyncAction::None
        );
        assert_eq!(
            tracker.observe(&GameflowPhase::Lobby, Some("me"), Some(2400), None, 32_000),
            PostGameSyncAction::None
        );
        assert_eq!(
            tracker.observe(&GameflowPhase::Matchmaking, Some("me"), Some(2400), None, 35_000),
            PostGameSyncAction::None
        );
    }

    #[test]
    fn post_game_tracker_survives_disconnect_and_respects_expiry() {
        let mut tracker = PostGameSyncTracker::default();
        assert_eq!(
            tracker.observe(&GameflowPhase::InProgress, Some("me"), Some(450), None, 1000),
            PostGameSyncAction::CancelPending
        );

        // Disconnecting mid-game must NOT trigger sync and preserves context
        assert_eq!(
            tracker.observe(&GameflowPhase::Disconnected, None, None, None, 5000),
            PostGameSyncAction::None
        );
        // Reconnecting directly into EndOfGame still triggers once
        assert_eq!(
            tracker.observe(&GameflowPhase::EndOfGame, Some("me"), None, None, 12_000),
            PostGameSyncAction::TriggerSync(ActiveMatchContext {
                puuid: Some("me".to_string()),
                queue_id: Some(450),
                game_id: None,
                first_seen_in_progress_ms: 1000,
                last_seen_in_progress_ms: 1000,
            })
        );

        // Expired context (> 3h) is silently dropped
        assert_eq!(
            tracker.observe(&GameflowPhase::InProgress, Some("me"), Some(420), None, 1000),
            PostGameSyncAction::CancelPending
        );
        assert_eq!(
            tracker.observe(
                &GameflowPhase::Lobby,
                Some("me"),
                Some(420),
                None,
                1000 + POST_GAME_CONTEXT_MAX_AGE_MS + 1,
            ),
            PostGameSyncAction::None
        );
    }

    #[test]
    fn preserve_champ_select_ocr_cards_retains_personal_stats_and_prevents_3card_regression() {
        use crate::lcu::analytics::PersonalChampionMemory;

        let mut prev = LiveGameSnapshot {
            phase: GameflowPhase::ChampSelect,
            local_champion_id: 0,
            offered_champion_ids: vec![147, 43],
            ..Default::default()
        };
        prev.personal_champion_stats.insert(
            147,
            PersonalChampionMemory {
                champion_id: 147,
                games: 12,
                wins: 8,
                win_rate: 8.0 / 12.0,
                avg_score: Some(8.4),
                status: "ace".into(),
            },
        );

        // Phase 1 / Phase 2 refresh returns empty offered_champion_ids -> must keep both cards AND personal stats
        let mut fresh = LiveGameSnapshot {
            phase: GameflowPhase::ChampSelect,
            local_champion_id: 0,
            offered_champion_ids: vec![],
            ..Default::default()
        };
        assert!(preserve_champ_select_ocr_cards(&mut fresh, &prev));
        assert_eq!(fresh.offered_champion_ids, vec![147, 43]);
        assert_eq!(
            fresh.personal_champion_stats.get(&147).map(|m| m.games),
            Some(12)
        );

        // Stale 2-card Phase 2 snapshot must NOT regress a 3-card upgrade that arrived mid-flight
        prev.offered_champion_ids = vec![147, 43, 99];
        prev.personal_champion_stats.insert(
            99,
            PersonalChampionMemory {
                champion_id: 99,
                games: 6,
                wins: 2,
                win_rate: 2.0 / 6.0,
                avg_score: Some(5.2),
                status: "trap".into(),
            },
        );
        assert!(preserve_champ_select_ocr_cards(&mut fresh, &prev));
        assert_eq!(fresh.offered_champion_ids, vec![147, 43, 99]);
        assert_eq!(
            fresh.personal_champion_stats.get(&99).map(|m| m.status.as_str()),
            Some("trap")
        );

        // Once player picks a champion (local_champion_id > 0), offered cards are NOT restored
        let mut picked = LiveGameSnapshot {
            phase: GameflowPhase::ChampSelect,
            local_champion_id: 147,
            offered_champion_ids: vec![],
            ..Default::default()
        };
        assert!(!preserve_champ_select_ocr_cards(&mut picked, &prev));
        assert!(picked.offered_champion_ids.is_empty());
    }

    #[test]
    fn live_client_should_emit_suppresses_alive_passive_gold_and_other_respawn_jitter() {
        let base = LiveClientSnapshot {
            connected: true,
            game_time: 100.0,
            current_gold: 1200.0,
            is_dead: false,
            respawn_timer: 0.0,
            next_item_goal: Some(live::NextItemGoal {
                item_id: 3089,
                item_name: "灭世者的死亡之帽".into(),
                icon_url: String::new(),
                total_cost: 3600,
                gold_deficit: 400,
            }),
            players: vec![live::LiveClientPlayerState {
                riot_id: "Enemy#1".into(),
                champion_name: "Lux".into(),
                team: "CHAOS".into(),
                is_dead: true,
                respawn_timer: 14.0,
                item_ids: vec![3020],
            }],
            ..Default::default()
        };

        // A pending transmute changes the HUD even before we know the granted IDs.
        let mut transmute = base.clone();
        transmute.augment_revision += 1;
        transmute.pending_transmutes.push(1238);
        assert!(live_client_should_emit(&base, &transmute));

        let mut tick1 = base.clone();
        tick1.game_time = 101.0;
        tick1.current_gold = 1206.5;
        tick1.players[0].respawn_timer = 13.0;
        tick1.players[0].item_ids.push(2003);
        tick1.next_item_goal.as_mut().unwrap().gold_deficit = 393;
        assert!(!live_client_should_emit(&base, &tick1));

        // Structural player hash ignores death/respawn jitter and only tracks items/roster
        let mut same_items = base.players.clone();
        same_items[0].is_dead = false;
        same_items[0].respawn_timer = 0.0;
        assert_eq!(
            hash_players_structural(&base.players),
            hash_players_structural(&same_items)
        );
        let mut diff_items = same_items.clone();
        diff_items[0].item_ids.push(3089);
        assert_ne!(
            hash_players_structural(&base.players),
            hash_players_structural(&diff_items)
        );

        let mut affordable = tick1.clone();
        affordable.next_item_goal.as_mut().unwrap().gold_deficit = 0;
        assert!(live_client_should_emit(&base, &affordable));

        let mut burst = tick1.clone();
        burst.current_gold = 1355.0;
        assert!(live_client_should_emit(&base, &burst));

        let mut dead_prev = base.clone();
        dead_prev.is_dead = true;
        dead_prev.respawn_timer = 12.0;
        let mut dead_next = dead_prev.clone();
        dead_next.respawn_timer = 11.0;
        assert!(live_client_should_emit(&dead_prev, &dead_next));
    }

    #[test]
    fn dual_monitor_overlap_ratio_distinguishes_side_by_side_from_single_screen_occlusion() {
        let game_primary = ScreenRect {
            x: 0,
            y: 0,
            width: 2560,
            height: 1440,
        };
        // Dual monitor: LeagueKit main window sits cleanly on Monitor 2 (x=2560..4060)
        let main_monitor2 = ScreenRect {
            x: 2660,
            y: 120,
            width: 1500,
            height: 900,
        };
        assert_eq!(rect_overlap_ratio(main_monitor2, game_primary), 0.0);

        // Single monitor: borderless LoL completely covers LeagueKit main window
        let main_same_monitor = ScreenRect {
            x: 200,
            y: 120,
            width: 1500,
            height: 900,
        };
        assert!((rect_overlap_ratio(main_same_monitor, game_primary) - 1.0).abs() < 1e-6);

        // Edge overlap (<50%) across monitor bezel: still considered visible side-by-side
        let main_straddling = ScreenRect {
            x: 2300,
            y: 120,
            width: 1500,
            height: 900,
        };
        assert!(rect_overlap_ratio(main_straddling, game_primary) < 0.50);
    }

    #[test]
    fn compute_http_poll_interval_handles_cold_start_hydration_and_ws_states() {
        assert_eq!(
            compute_http_poll_interval(false, false, false, 0, false, 0),
            Duration::from_millis(1200)
        );
        assert_eq!(
            compute_http_poll_interval(false, true, true, 50, true, 50),
            Duration::from_millis(1200)
        );

        assert_eq!(
            compute_http_poll_interval(true, false, true, 0, true, 0),
            Duration::from_millis(1200)
        );
        assert_eq!(
            compute_http_poll_interval(true, false, true, 19, false, 0),
            Duration::from_millis(1200)
        );
        assert_eq!(
            compute_http_poll_interval(true, false, true, 20, true, 0),
            Duration::from_secs(5)
        );
        assert_eq!(
            compute_http_poll_interval(true, true, true, 100, false, 0),
            Duration::from_secs(5)
        );

        assert_eq!(
            compute_http_poll_interval(true, false, false, 0, true, 0),
            Duration::from_millis(1500)
        );
        assert_eq!(
            compute_http_poll_interval(true, true, false, 0, true, 9),
            Duration::from_millis(1500)
        );
        assert_eq!(
            compute_http_poll_interval(true, true, false, 0, true, 10),
            Duration::from_secs(25)
        );
        assert_eq!(
            compute_http_poll_interval(true, false, false, 0, true, 10),
            Duration::from_secs(30)
        );

        assert_eq!(
            compute_http_poll_interval(true, true, false, 0, false, 0),
            Duration::from_secs(25)
        );
        assert_eq!(
            compute_http_poll_interval(true, false, false, 0, false, 0),
            Duration::from_secs(30)
        );
    }
}
