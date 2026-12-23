use crate::lcu::live::{self, LiveClientSnapshot, LiveGameSnapshot};
use crate::lcu::matches::SgpTagCursor;
use crate::lcu::ws::{self, LcuWsEvent};
use crate::lcu::{self, ConnectionSnapshot, GameflowPhase, LcuCredentials};
use crate::ocr::{self, OcrAugmentResultEvent};
use crate::overlay::hotkeys::{HotkeyAction, HotkeyManager};
use crate::overlay::{self, OverlayBox, OverlayLayoutConfig, ScreenRect};
use crate::sources::aramkit::BigDataStageSnapshot;
use crate::sources::ddragon::DDragonCatalog;
use crate::sources::hex101::{self, HexDataSnapshot, HexHeroBuildDetail};
use crate::sources::patch_notes::PatchNotesSnapshot;
use crate::storage::MatchStorage;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, RwLock};
use tokio::task::JoinHandle;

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

pub struct AppRuntimeState {
    pub connection: RwLock<ConnectionSnapshot>,
    pub lcu_creds: RwLock<Option<LcuCredentials>>,
    pub layout: RwLock<OverlayLayoutConfig>,
    pub preview_until: RwLock<Option<Instant>>,
    pub augments_active: AtomicBool,
    pub augments_watch_gen: AtomicU64,
    pub side_overlays_visible: AtomicBool,
    pub frontend_booted: AtomicBool,
    pub layout_version: AtomicU64,
    pub hotkeys: Arc<HotkeyManager>,
    pub storage: Arc<MatchStorage>,
    pub ddragon: RwLock<Arc<DDragonCatalog>>,
    pub hex_data: RwLock<Arc<HexDataSnapshot>>,
    pub patch_notes: RwLock<Arc<PatchNotesSnapshot>>,
    pub hero_builds: RwLock<HashMap<i64, HexHeroBuildDetail>>,
    pub live_game: RwLock<LiveGameSnapshot>,
    pub live_client: RwLock<LiveClientSnapshot>,
    pub last_ocr_result: RwLock<Option<OcrAugmentResultEvent>>,
    pub picked_augments: RwLock<Vec<u32>>,
    pub manual_round: RwLock<Option<u8>>,
    pub big_data_stages: RwLock<Arc<BigDataStageSnapshot>>,
    pub big_data_retry_inflight: AtomicBool,
    pub auto_detect: RwLock<ocr::AutoDetectWindowController>,
    pub death_audit_count: AtomicU32,
    pub last_death_audit_bits: AtomicU64,
    pub live_sync_gen: AtomicU64,
    pub session_gen: AtomicU64,
    pub post_game_sync_gen: AtomicU64,
    pub lcu_http: Client,
    pub sgp_http: Client,
    pub live_http: Client,
    pub hex_http: Client,
    pub sgp_cursors: RwLock<HashMap<(String, String), SgpTagCursor>>,
}

impl AppRuntimeState {
    pub fn new(hotkey_tx: mpsc::UnboundedSender<HotkeyAction>) -> Self {
        let layout = overlay::load_layout_config();
        let hotkeys = Arc::new(HotkeyManager::start(
            layout.ocr_hotkey.clone(),
            layout.toggle_side_hotkey.clone(),
            hotkey_tx,
        ));
        let storage = MatchStorage::open_default().unwrap_or_else(|e| {
            tracing::warn!("Falling back to in-memory SQLite storage: {e}");
            MatchStorage::open_in_memory().expect("in-memory sqlite")
        });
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
            lcu_creds: RwLock::new(None),
            layout: RwLock::new(layout),
            preview_until: RwLock::new(None),
            augments_active: AtomicBool::new(false),
            augments_watch_gen: AtomicU64::new(0),
            side_overlays_visible: AtomicBool::new(true),
            frontend_booted: AtomicBool::new(false),
            layout_version: AtomicU64::new(1),
            hotkeys,
            storage: Arc::new(storage),
            ddragon: RwLock::new(Arc::new(DDragonCatalog::default())),
            hex_data: RwLock::new(Arc::new(HexDataSnapshot::default())),
            patch_notes: RwLock::new(Arc::new(PatchNotesSnapshot::default())),
            hero_builds: RwLock::new(HashMap::new()),
            live_game: RwLock::new(LiveGameSnapshot::default()),
            live_client: RwLock::new(LiveClientSnapshot::default()),
            last_ocr_result: RwLock::new(None),
            picked_augments: RwLock::new(Vec::new()),
            manual_round: RwLock::new(None),
            big_data_stages: RwLock::new(Arc::new(BigDataStageSnapshot::default())),
            big_data_retry_inflight: AtomicBool::new(false),
            auto_detect: RwLock::new(ocr::AutoDetectWindowController::default()),
            death_audit_count: AtomicU32::new(0),
            last_death_audit_bits: AtomicU64::new(0),
            live_sync_gen: AtomicU64::new(0),
            session_gen: AtomicU64::new(0),
            post_game_sync_gen: AtomicU64::new(0),
            lcu_http,
            sgp_http,
            live_http,
            hex_http,
            sgp_cursors: RwLock::new(HashMap::new()),
        }
    }

    pub fn bump_layout_version(&self) {
        self.layout_version.fetch_add(1, Ordering::Relaxed);
    }

    pub fn dismiss_augments_watch(&self) {
        self.augments_watch_gen.fetch_add(1, Ordering::SeqCst);
        self.augments_active.store(false, Ordering::SeqCst);
    }

    pub async fn resolve_lcu_creds(&self) -> Option<LcuCredentials> {
        let existing = self.lcu_creds.read().await.clone();
        existing.or_else(lcu::discover_credentials)
    }

    pub async fn ensure_hero_build(
        &self,
        app: &AppHandle,
        champion_id: i64,
        force_refresh: bool,
    ) -> HexHeroBuildDetail {
        if champion_id <= 0 {
            return HexHeroBuildDetail::default();
        }
        let has_payload = |b: &HexHeroBuildDetail| {
            !b.augments.is_empty()
                || !b.core.is_empty()
                || !b.starter.is_empty()
                || !b.boots.is_empty()
                || !b.situational.is_empty()
                || (!b.skills.is_empty() && b.notice.is_none())
        };
        if !force_refresh {
            if let Some(cached) = self.hero_builds.read().await.get(&champion_id).cloned() {
                if has_payload(&cached) {
                    let _ = app.emit("live:hero-build", &cached);
                    return cached;
                }
            }
        }
        let (mut fetched, high_elo) = tokio::join!(
            hex101::load_or_fetch_hero_build(&self.hex_http, champion_id, force_refresh),
            crate::sources::aramkit::load_or_fetch_hero_high_elo(
                &self.hex_http,
                champion_id,
                force_refresh
            )
        );
        crate::sources::kiwi_guides::enrich_hero_build(&mut fetched, high_elo.as_ref());
        // Only cache non-empty hero build responses so transient failures retry cleanly
        if has_payload(&fetched) {
            {
                let mut guard = self.hero_builds.write().await;
                guard.insert(champion_id, fetched.clone());
            }
            let _ = app.emit("live:hero-build", &fetched);
        }
        fetched
    }

    pub async fn current_augment_round(&self) -> u8 {
        let manual = *self.manual_round.read().await;
        let completed = self.auto_detect.read().await.rounds_completed;
        let lc = self.live_client.read().await;
        ocr::tactics::infer_current_round(completed, lc.active_level, lc.game_time, manual)
    }

    /// Single source of truth for enriching a `LiveClientSnapshot` with tactics, build advisories,
    /// recipe-aware next item goal, picked augments, and current augment round.
    pub async fn enrich_live_client_derived(
        &self,
        lc: &mut LiveClientSnapshot,
        hero_id: i64,
        hero_build: Option<&HexHeroBuildDetail>,
    ) {
        let ddragon = Arc::clone(&*self.ddragon.read().await);
        let hex_data = Arc::clone(&*self.hex_data.read().await);
        let rules = self.layout.read().await.special_build_rules.clone();
        let picked = self.picked_augments.read().await.clone();
        let manual = *self.manual_round.read().await;
        let completed = self.auto_detect.read().await.rounds_completed;

        let mut tactics = ocr::tactics::analyze_live_team_tactics(
            &lc.players,
            &lc.active_riot_id,
            hero_id,
            &lc.active_champion_name,
            &lc.owned_item_ids,
            &ddragon,
        );
        let effective_build = hero_build.filter(|b| b.champion_id == hero_id);
        let archetype_decision = effective_build.and_then(|b| {
            crate::sources::kiwi_guides::resolve_active_archetype(
                b,
                &lc.owned_item_ids,
                &picked,
                &ddragon,
            )
        });
        if let Some(ref mut t) = tactics {
            if let Some(ref dec) = archetype_decision {
                if dec.switched {
                    let core_items: &[u32] = effective_build
                        .and_then(|b| b.build_archetypes.iter().find(|a| a.key == dec.key))
                        .and_then(|a| a.core.first())
                        .map(|r| r.item_ids.as_slice())
                        .unwrap_or(&[]);
                    ocr::tactics::apply_pivoted_archetype_to_tactics(
                        t,
                        &dec.key,
                        Some(&dec.label),
                        core_items,
                        &ddragon,
                    );
                }
            }
            ocr::tactics::apply_stat_conversion_augments_to_tactics(t, &picked);
        }
        let advisories = ocr::tactics::compute_build_advisories_with_audit(
            tactics.as_ref(),
            &lc.owned_item_ids,
            &picked,
            &rules,
            &hex_data,
            &ddragon,
            lc.game_time,
            lc.is_dead,
        );
        let active_archetype_key = archetype_decision.as_ref().map(|d| d.key.clone());
        let archetype_switch_notice = archetype_decision.and_then(|d| d.notice);
        lc.next_item_goal = live::compute_next_item_goal(
            lc.current_gold,
            &lc.owned_item_ids,
            effective_build,
            active_archetype_key.as_deref(),
            &advisories,
            &ddragon,
        );
        lc.active_archetype_key = active_archetype_key;
        lc.archetype_switch_notice = archetype_switch_notice;
        lc.tactics = tactics;
        lc.build_advisories = advisories;
        lc.picked_augments = picked;
        lc.death_audit_count = self.death_audit_count.load(Ordering::Relaxed);
        lc.last_death_audit_time = f64::from_bits(self.last_death_audit_bits.load(Ordering::Relaxed));
        lc.current_round = ocr::tactics::infer_current_round(
            completed,
            lc.active_level,
            lc.game_time,
            manual,
        );
        lc.economy_hint = live::compute_live_economy_hint(lc);
        lc.stat_warnings = live::compute_live_stat_warnings(lc, lc.tactics.as_ref(), &ddragon);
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
            self.hero_builds.read().await.get(&hero_id).cloned()
        } else {
            None
        };
        self.enrich_live_client_derived(&mut lc, hero_id, hero_build.as_ref())
            .await;
        if self.session_gen.load(Ordering::SeqCst) != my_session_gen {
            return;
        }
        {
            let mut guard = self.live_client.write().await;
            *guard = lc.clone();
        }
        let _ = app.emit("live:client", &lc);
    }

    /// Capture lightweight O(1)-Arc OCR context without blocking on network hero-build fetches.
    pub async fn capture_ocr_context(&self, app: &AppHandle) -> OcrContext {
        let hex_data = Arc::clone(&*self.hex_data.read().await);
        let ddragon = Arc::clone(&*self.ddragon.read().await);
        let big_data = Arc::clone(&*self.big_data_stages.read().await);
        let live_client = self.live_client.read().await.clone();
        let live_game_champ = self.live_game.read().await.local_champion_id;
        let special_rules = self.layout.read().await.special_build_rules.clone();
        let picked_augments = self.picked_augments.read().await.clone();
        let current_round = self.current_augment_round().await;

        let hero_id = if live_client.active_champion_id > 0 {
            live_client.active_champion_id
        } else {
            live_game_champ
        };
        let hero_build = if hero_id > 0 {
            self.hero_builds.read().await.get(&hero_id).cloned()
        } else {
            None
        };
        let owned_items = live_client.owned_item_ids;
        let tactics = live_client.tactics.or_else(|| {
            ocr::tactics::analyze_live_team_tactics(
                &live_client.players,
                &live_client.active_riot_id,
                hero_id,
                &live_client.active_champion_name,
                &owned_items,
                &ddragon,
            )
        });
        let local_puuid = self
            .connection
            .read()
            .await
            .summoner
            .as_ref()
            .map(|s| s.puuid.clone())
            .unwrap_or_default();
        let personal_aug_map = if !local_puuid.is_empty() {
            let st_ref = Arc::clone(&self.storage);
            let p_ref = local_puuid.clone();
            tokio::task::spawn_blocking(move || {
                crate::lcu::analytics::compute_personal_augment_map(&st_ref, &p_ref)
            })
            .await
            .unwrap_or_default()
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

pub struct OcrContext {
    pub hex_data: Arc<HexDataSnapshot>,
    pub ddragon: Arc<DDragonCatalog>,
    pub big_data: Arc<BigDataStageSnapshot>,
    pub hero_id: i64,
    pub hero_build: Option<HexHeroBuildDetail>,
    pub owned_items: Vec<u32>,
    pub tactics: Option<ocr::tactics::LiveTeamTactics>,
    pub special_rules: Vec<overlay::SpecialBuildRule>,
    pub picked_augments: Vec<u32>,
    pub current_round: u8,
    pub personal_aug_map: HashMap<u32, (u32, u32)>,
}

pub async fn clear_live_state(app: &AppHandle, state: &AppRuntimeState) {
    state.live_sync_gen.fetch_add(1, Ordering::SeqCst);
    state.session_gen.fetch_add(1, Ordering::SeqCst);
    state.dismiss_augments_watch();
    state.side_overlays_visible.store(true, Ordering::Relaxed);
    let empty_game = LiveGameSnapshot::default();
    let empty_client = LiveClientSnapshot::default();
    {
        let mut g = state.live_game.write().await;
        *g = empty_game.clone();
    }
    {
        let mut c = state.live_client.write().await;
        *c = empty_client.clone();
    }
    {
        let mut o = state.last_ocr_result.write().await;
        *o = None;
    }
    {
        let mut p = state.picked_augments.write().await;
        p.clear();
    }
    {
        let mut m = state.manual_round.write().await;
        *m = None;
    }
    {
        let mut ad = state.auto_detect.write().await;
        ad.reset();
    }
    state.death_audit_count.store(0, Ordering::Relaxed);
    state.last_death_audit_bits.store(0, Ordering::Relaxed);
    let _ = app.emit("live:snapshot", &empty_game);
    let _ = app.emit("live:client", &empty_client);
    let _ = app.emit("live:hero-build", Option::<HexHeroBuildDetail>::None);
    let _ = app.emit("ocr:augment-clear", true);
}

pub fn spawn_live_roster_refresh(
    app: AppHandle,
    state: Arc<AppRuntimeState>,
    phase: GameflowPhase,
    queue_id: Option<i64>,
    force_network: bool,
) {
    let my_gen = state.live_sync_gen.fetch_add(1, Ordering::SeqCst) + 1;
    tauri::async_runtime::spawn(async move {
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

        let Some(mut snap) = live::fetch_live_roster(
            &state.lcu_http,
            &creds,
            &phase,
            queue_id,
            local_puuid.as_deref(),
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

        // Phase 1: 0ms instant paint from local SQLite cache
        live::hydrate_snapshot_from_cache(&mut snap, &state.storage, &catalog, &hex_data);
        // Preserve OCR-detected pre-pick Champion Cards while local_champion_id == 0
        if snap.phase == GameflowPhase::ChampSelect
            && snap.local_champion_id == 0
            && snap.offered_champion_ids.is_empty()
        {
            let prev = state.live_game.read().await;
            if prev.phase == GameflowPhase::ChampSelect && !prev.offered_champion_ids.is_empty() {
                snap.offered_champion_ids = prev.offered_champion_ids.clone();
            }
        }
        {
            let mut guard = state.live_game.write().await;
            *guard = snap.clone();
        }
        let _ = app.emit("live:snapshot", &snap);

        // Pre-fetch active champion's 101 build & hero-specific augment ranks
        if snap.local_champion_id > 0 {
            let app_b = app.clone();
            let state_b = Arc::clone(&state);
            let cid = snap.local_champion_id;
            tauri::async_runtime::spawn(async move {
                state_b.ensure_hero_build(&app_b, cid, false).await;
            });
        }

        // Phase 2: Throttled 1-page SGP/LCU network sync (concurrency 3, zero MMR fan-out)
        if snap.loading_players || force_network {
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
            )
            .await;

            if state.live_sync_gen.load(Ordering::SeqCst) != my_gen {
                return;
            }
            {
                let mut guard = state.live_game.write().await;
                *guard = snap.clone();
            }
            let _ = app.emit("live:snapshot", &snap);
        }
    });
}

/// Launch OCR scan + presence watcher for the 3-choice augment overlay:
/// - Runs an immediate native WinRT OCR scan on the 3 augment title boxes (or consumes a precomputed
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
        if ctx.big_data.by_augment.is_empty()
            && state
                .big_data_retry_inflight
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            let st_bd = Arc::clone(&state);
            tauri::async_runtime::spawn(async move {
                let bd = crate::sources::aramkit::load_or_fetch_bigdata_stages(&st_bd.hex_http, false).await;
                if !bd.by_augment.is_empty() {
                    let mut guard = st_bd.big_data_stages.write().await;
                    *guard = Arc::new(bd);
                }
                st_bd.big_data_retry_inflight.store(false, Ordering::Release);
            });
        }

        let OcrContext {
            hex_data,
            ddragon,
            big_data,
            hero_id,
            hero_build,
            owned_items,
            tactics,
            special_rules,
            picked_augments: _,
            current_round,
            personal_aug_map,
        } = ctx;

        let run_once = |rect: Option<ScreenRect>, build_for_scan: Option<HexHeroBuildDetail>| {
            let hex_c = Arc::clone(&hex_data);
            let dd_c = Arc::clone(&ddragon);
            let bd_c = Arc::clone(&big_data);
            let items_c = owned_items.clone();
            let tactics_c = tactics.clone();
            let rules_c = special_rules.clone();
            tokio::task::spawn_blocking(move || {
                ocr::run_native_augment_ocr(
                    rect,
                    &hex_c,
                    hero_id,
                    build_for_scan.as_ref(),
                    &items_c,
                    tactics_c.as_ref(),
                    &rules_c,
                    current_round,
                    &bd_c,
                    &dd_c,
                )
            })
        };

        ocr::reset_mouse_click_latch();
        let mut watch_tracker = ocr::AugmentWatchTracker::default();
        let mut last_emitted_event: Option<OcrAugmentResultEvent> = None;
        let mut scan_idx: usize = 0;
        let mut current_card_count: usize = 3;
        let mut last_hovered_slot: Option<usize> = None;
        let mut last_card_click: Option<(Instant, Option<usize>)> = None;
        let mut dismissed_by_tracker = false;

        fn record_click(
            last_click: &mut Option<(Instant, Option<usize>)>,
            detail: Option<(usize, bool)>,
        ) {
            if let Some((slot, is_realtime_down)) = detail {
                // Only attribute concrete slot on realtime press (`0x8000`); latched-only (`0x0001`)
                // preserves any recent realtime slot (or None) so moved cursors don't poison picked_augments.
                let slot_opt = if is_realtime_down {
                    Some(slot)
                } else {
                    last_click
                        .filter(|(t, _)| t.elapsed() <= Duration::from_secs(2))
                        .and_then(|(_, s)| s)
                };
                *last_click = Some((Instant::now(), slot_opt));
            }
        }

        // Helper: sleep while sampling card-body clicks at 50ms resolution so quick clicks are never missed
        async fn sleep_sampling_clicks(
            total_ms: u64,
            rect: Option<ScreenRect>,
            card_count: usize,
            last_click: &mut Option<(Instant, Option<usize>)>,
        ) {
            let steps = (total_ms / 50).max(1);
            for _ in 0..steps {
                if let Some(r) = rect {
                    record_click(last_click, ocr::detect_card_body_click_detail(r, card_count));
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }

        if let Some(first_ev) = precomputed_first {
            if state.augments_watch_gen.load(Ordering::SeqCst) != my_gen {
                return;
            }
            current_card_count = (first_ev.card_count as usize).clamp(3, 4);
            watch_tracker.step_with_context(&first_ev.slots, false, false);
            if first_ev.slots.iter().filter(|s| s.matched).count() >= 2 {
                if let Some(rect) = initial_game_rect.or_else(overlay::find_riot_game_client_rect) {
                    if let Some(slot) = ocr::detect_cursor_card_slot_n(rect, current_card_count) {
                        last_hovered_slot = Some(slot);
                    }
                }
            }
            last_emitted_event = Some(first_ev.clone());
            {
                let mut guard = state.last_ocr_result.write().await;
                *guard = Some(first_ev.clone());
            }
            let _ = app.emit("ocr:augment-result", &first_ev);
            scan_idx = 1;
            sleep_sampling_clicks(400, initial_game_rect, current_card_count, &mut last_card_click).await;
        }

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
            if let Some(r) = rect {
                record_click(
                    &mut last_card_click,
                    ocr::detect_card_body_click_detail(r, current_card_count),
                );
            }
            let cursor_slot_before_scan =
                rect.and_then(|r| ocr::detect_cursor_card_slot_n(r, current_card_count));
            let tab_held = ocr::is_scoreboard_tab_held();

            // Re-read latest hero_build if background fetch completed after watcher started
            let latest_build = if hero_id > 0 {
                state
                    .hero_builds
                    .read()
                    .await
                    .get(&hero_id)
                    .cloned()
                    .or_else(|| hero_build.clone())
            } else {
                hero_build.clone()
            };

            let Ok(mut event) = run_once(rect, latest_build.clone()).await else {
                break;
            };
            if state.augments_watch_gen.load(Ordering::SeqCst) != my_gen {
                return;
            }
            if event.card_count == 3 || event.card_count == 4 {
                current_card_count = event.card_count as usize;
            }
            // Capture any click that happened during OCR inference via latched 0x8001 bit
            if let Some(r) = rect {
                record_click(
                    &mut last_card_click,
                    ocr::detect_card_body_click_detail(r, current_card_count),
                );
            }

            // Evaluate watch_tracker on RAW unhealed slots FIRST so a single post-pick background
            // false positive can NEVER be healed into a fake 3-card match that keeps the overlay stuck!
            let raw_matched_count = event.slots.iter().filter(|s| s.matched).count();
            if raw_matched_count >= 2 {
                if let Some(slot) = cursor_slot_before_scan {
                    last_hovered_slot = Some(slot);
                }
            }

            let clicked_card_recently = last_card_click
                .map(|(t, _)| t.elapsed() <= Duration::from_secs(4))
                .unwrap_or(false);
            let action = watch_tracker.step_with_context(&event.slots, tab_held, clicked_card_recently);

            // Multi-frame non-regressing slot healing ONLY when modal is confirmed still open
            if raw_matched_count >= 2 && action != ocr::AugmentWatchAction::DismissOverlay {
                ocr::heal_augment_event_with_prev(last_emitted_event.as_ref(), &mut event);
            }
            // Apply dual-augment combo boost AFTER healing with fresh picked_augments so healed combo
            // cards preserve `is_best_pick` and manual side-panel toggles take effect immediately!
            let latest_picked = state.picked_augments.read().await.clone();
            ocr::apply_dual_augment_combo_boost(
                &mut event.slots,
                &latest_picked,
                latest_build.as_ref(),
                &hex_data,
            );
            ocr::apply_personal_augment_memory(&mut event.slots, &personal_aug_map);

            if scan_idx == 0 {
                last_emitted_event = Some(event.clone());
                {
                    let mut guard = state.last_ocr_result.write().await;
                    *guard = Some(event.clone());
                }
                let _ = app.emit("ocr:augment-result", &event);

                if !watch_tracker.has_seen_modal {
                    sleep_sampling_clicks(650, rect, current_card_count, &mut last_card_click).await;
                    scan_idx += 1;
                    continue;
                }
            } else {
                match action {
                    ocr::AugmentWatchAction::EmitAndKeepWatching => {
                        last_emitted_event = Some(event.clone());
                        {
                            let mut guard = state.last_ocr_result.write().await;
                            *guard = Some(event.clone());
                        }
                        let _ = app.emit("ocr:augment-result", &event);
                    }
                    ocr::AugmentWatchAction::KeepWatchingSilent => {}
                    ocr::AugmentWatchAction::DismissOverlay => {
                        dismissed_by_tracker = true;
                        if !watch_tracker.has_seen_modal {
                            tokio::time::sleep(Duration::from_millis(1400)).await;
                        }
                        break;
                    }
                }
            }

            scan_idx += 1;
            sleep_sampling_clicks(400, rect, current_card_count, &mut last_card_click).await;
        }

        // Only clean up if this watcher generation is still the active one
        if state.augments_watch_gen.load(Ordering::SeqCst) == my_gen {
            state.augments_active.store(false, Ordering::SeqCst);
            if watch_tracker.has_seen_modal {
                let (is_dead_now, game_time_now) = {
                    let lc = state.live_client.read().await;
                    (lc.is_dead, lc.game_time)
                };
                if !dismissed_by_tracker {
                    // Abnormal exit (e.g. game minimized or capture error): never advance rounds or poison picked_augments
                    let mut ad = state.auto_detect.write().await;
                    ad.on_unconfirmed_dismiss(Instant::now(), is_dead_now);
                } else {
                    let confirmed_click = last_card_click
                        .map(|(t, _)| t.elapsed() <= Duration::from_secs(6))
                        .unwrap_or(false);
                    {
                        let mut ad = state.auto_detect.write().await;
                        if confirmed_click || game_time_now > 90.0 {
                            ad.on_round_dismissed(Instant::now(), is_dead_now);
                        } else {
                            // In opening fountain without a confirmed click (e.g. long Tab hold),
                            // don't permanently close Round 1 auto-detect.
                            ad.on_unconfirmed_dismiss(Instant::now(), is_dead_now);
                        }
                    }
                    // Advance manual_round too if user previously tweaked it so round awareness never freezes
                    let manual_advanced = if confirmed_click || game_time_now > 90.0 {
                        let mut mr = state.manual_round.write().await;
                        if let Some(r) = *mr {
                            *mr = Some((r.saturating_add(1)).clamp(1, 6));
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    // Record inferred picked augment ONLY on confirmed click or post-opening rounds (>90s)
                    // so unconfirmed opening-fountain alt-tab/hover never poisons picked_augments.
                    let mut added_pick = false;
                    if confirmed_click || game_time_now > 90.0 {
                        let chosen_slot = last_card_click
                            .filter(|(t, _)| t.elapsed() <= Duration::from_secs(6))
                            .and_then(|(_, s)| s)
                            .or(last_hovered_slot);
                        if let Some(slot_idx) = chosen_slot {
                            if let Some(aug_id) = watch_tracker.last_ids.get(slot_idx).copied().flatten() {
                                let mut picked = state.picked_augments.write().await;
                                if !picked.contains(&aug_id) {
                                    picked.push(aug_id);
                                    added_pick = true;
                                }
                            }
                        }
                    }
                    if added_pick || manual_advanced {
                        state.refresh_live_client_advisories(&app).await;
                    }
                }
            }
            {
                let mut guard = state.last_ocr_result.write().await;
                *guard = None;
            }
            overlay::hide_overlay(&app, "overlay-augments");
            let _ = app.emit("ocr:augment-clear", true);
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
) {
    let start_session_gen = state.session_gen.load(Ordering::SeqCst);
    let start_watch_gen = state.augments_watch_gen.load(Ordering::SeqCst);
    tauri::async_runtime::spawn(async move {
        let ctx = state.capture_ocr_context(&app).await;
        if ctx.hex_data.catalog.is_empty() {
            inflight.store(false, Ordering::Release);
            return;
        }

        let res = tokio::task::spawn_blocking(move || {
            let mut ev = ocr::run_native_augment_ocr(
                Some(game_rect),
                &ctx.hex_data,
                ctx.hero_id,
                ctx.hero_build.as_ref(),
                &ctx.owned_items,
                ctx.tactics.as_ref(),
                &ctx.special_rules,
                ctx.current_round,
                &ctx.big_data,
                &ctx.ddragon,
            );
            ocr::apply_dual_augment_combo_boost(
                &mut ev.slots,
                &ctx.picked_augments,
                ctx.hero_build.as_ref(),
                &ctx.hex_data,
            );
            ocr::apply_personal_augment_memory(&mut ev.slots, &ctx.personal_aug_map);
            ev
        })
        .await;

        if let Ok(event) = res {
            let matched_count = event.slots.iter().filter(|s| s.matched).count();
            let still_in_progress =
                state.connection.read().await.phase == GameflowPhase::InProgress;
            let same_session = state.session_gen.load(Ordering::SeqCst) == start_session_gen
                && state.augments_watch_gen.load(Ordering::SeqCst) == start_watch_gen;
            if matched_count >= 2
                && still_in_progress
                && same_session
                && !state.augments_active.load(Ordering::Acquire)
            {
                spawn_augment_ocr_watcher(app, Arc::clone(&state), Some(game_rect), Some(event));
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
    let saved_cfg = state.layout.read().await.clone();
    let _ = app.emit("overlay:layout", &saved_cfg);
    let _ = app.emit("ocr:augment-clear", true);
    let phase = state.connection.read().await.phase.clone();
    let _ = app.emit(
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

#[derive(Default)]
struct OverlaySyncTracker {
    applied: HashMap<&'static str, Option<(ScreenRect, u64)>>,
}

impl OverlaySyncTracker {
    fn sync_show(
        &mut self,
        app: &AppHandle,
        label: &'static str,
        anchor: ScreenRect,
        norm: &OverlayBox,
        layout_ver: u64,
    ) -> bool {
        if !norm.enabled {
            self.sync_hide(app, label);
            return false;
        }
        let target_rect = overlay::compute_overlay_rect(anchor, norm);
        let key = Some((target_rect, layout_ver));
        if self.applied.get(label) == Some(&key) {
            return true;
        }
        let shown = overlay::position_and_show_overlay(app, label, anchor, norm);
        self.applied.insert(label, if shown { key } else { None });
        shown
    }

    fn sync_hide(&mut self, app: &AppHandle, label: &'static str) {
        if self.applied.get(label).copied().flatten().is_some()
            || !self.applied.contains_key(label)
        {
            overlay::hide_overlay(app, label);
            self.applied.insert(label, None);
        }
    }

    fn hide_all(&mut self, app: &AppHandle) {
        for label in overlay::OVERLAY_LABELS {
            self.sync_hide(app, label);
        }
    }

    fn invalidate(&mut self) {
        self.applied.clear();
    }
}

fn update_tray_window_mode_advisory(app: &AppHandle, install_dir: Option<&std::path::PathBuf>) {
    let check = overlay::check_game_window_mode_with_install_dir(install_dir);
    let _ = app.emit("window-mode:update", &check);
    if let Some(tray) = app.tray_by_id("leaguekit-tray") {
        let tip = if check.found && !check.overlay_compatible {
            concat!(
                "LeagueKit v",
                env!("CARGO_PKG_VERSION"),
                " · 警告：游戏为全屏独占，请切无边框以显示悬浮窗"
            )
        } else {
            concat!("LeagueKit v", env!("CARGO_PKG_VERSION"))
        };
        let _ = tray.set_tooltip(Some(tip));
    }
}

const POST_GAME_CONTEXT_MAX_AGE_MS: u64 = 3 * 60 * 60 * 1000;
const POST_GAME_SYNC_DELAYS_SECS: [u64; 4] = [4, 6, 10, 15];

#[derive(Debug, Clone, PartialEq, Eq)]
struct ActiveMatchContext {
    puuid: Option<String>,
    queue_id: Option<i64>,
    last_seen_in_progress_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PostGameSyncAction {
    None,
    CancelPending,
    TriggerSync(ActiveMatchContext),
}

/// Pure phase tracker ensuring each completed `InProgress` match triggers at most one
/// post-game match-history sync even across `WaitingForStats -> EndOfGame -> Lobby` cascades.
#[derive(Debug, Default)]
struct PostGameSyncTracker {
    active_match: Option<ActiveMatchContext>,
}

impl PostGameSyncTracker {
    fn observe(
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

fn spawn_post_game_match_sync(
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

/// Background LCU WebSocket + 6-window FSM + global hotkey coordinator:
/// - LCU WAMP WebSocket drives instant phase/session transitions, with automatic HTTP fallback.
/// - Main window uses 3-second disconnect debounce to avoid UI flicker on WeGame restarts.
/// - Window presence watchdog ticks every 100ms so overlays hide to (-32000, -32000) within 100ms when game ends or RiotWindowClass disappears.
/// - Global hotkeys: F8 (configurable) triggers augment bar for 15s + arms Esc; F6 toggles side overlays; Esc dismisses augment bar.
pub fn spawn_fsm_loop(
    app: AppHandle,
    state: Arc<AppRuntimeState>,
    mut hotkey_rx: mpsc::UnboundedReceiver<HotkeyAction>,
) {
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
        let mut last_http_poll_at: Option<Instant> = None;
        let mut force_http_refresh = true;
        let mut last_ok_snap: Option<ConnectionSnapshot> = None;
        let mut tracker = OverlaySyncTracker::default();
        let mut post_game_tracker = PostGameSyncTracker::default();
        let mut was_preview = false;
        let mut last_live_phase = GameflowPhase::Disconnected;
        let mut last_champ_select_refresh_at: Option<Instant> = None;
        let mut last_live_client_poll_at: Option<Instant> = None;
        let live_client_inflight = Arc::new(AtomicBool::new(false));
        let mut last_auto_probe_at: Option<Instant> = None;
        let auto_probe_inflight = Arc::new(AtomicBool::new(false));
        let mut last_draft_ocr_at: Option<Instant> = None;
        let draft_ocr_inflight = Arc::new(AtomicBool::new(false));
        let mut last_cursor_by_surface: HashMap<&'static str, overlay::OverlayCursorEvent> =
            HashMap::new();

        let mut ticker = tokio::time::interval(Duration::from_millis(100));

        loop {
            tokio::select! {
                Some((ev_conn_id, ws_ev)) = ws_rx.recv() => {
                    if ev_conn_id != ws_conn_id {
                        continue;
                    }
                    match ws_ev {
                        LcuWsEvent::Connected => {
                            ws_connected = true;
                            ws_next_retry_at = None;
                            if let Some(ref mut snap) = last_ok_snap {
                                snap.transport = "websocket".to_string();
                            }
                            force_http_refresh = true;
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
                                    queue_id: None,
                                    sgp_ready: false,
                                    sgp_region: None,
                                    summoner: None,
                                    last_error: None,
                                    updated_at_ms: lcu::now_ms(),
                                });
                            }
                            if prev_phase.as_ref() != Some(&new_phase)
                                && matches!(new_phase, GameflowPhase::ChampSelect | GameflowPhase::InProgress)
                            {
                                update_tray_window_mode_advisory(
                                    &app,
                                    cached_creds.as_ref().and_then(|c| c.install_dir.as_ref()),
                                );
                            }
                            if !matches!(new_phase, GameflowPhase::InProgress) {
                                state.dismiss_augments_watch();
                            }
                            force_http_refresh = true;
                        }
                        LcuWsEvent::GameflowSessionChanged { queue_id } => {
                            if let Some(ref mut snap) = last_ok_snap {
                                snap.queue_id = queue_id;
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
                                // Trigger native WinRT OCR + presence watcher (auto-updates on reroll, stays open while thinking)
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

                _ = ticker.tick() => {}
            }

            let now = Instant::now();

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
                overlay::hide_all_overlays(&app);
                // Re-broadcast persisted layout so unsaved preview opacity/coords never stick
                let saved_cfg = state.layout.read().await.clone();
                let _ = app.emit("overlay:layout", &saved_cfg);
                tracker.invalidate();
            }

            // 2. Check OCR-driven augment overlay presence flag (auto-cleared when modal closes)
            let augments_active = state.augments_active.load(Ordering::Acquire);

            // 3. Throttled credential discovery, WS lifecycle, & HTTP snapshot reconciliation
            let poll_interval = if ws_connected {
                Duration::from_secs(6)
            } else {
                Duration::from_millis(1200)
            };
            let should_poll = force_http_refresh
                || last_http_poll_at
                    .map(|t| now.duration_since(t) >= poll_interval)
                    .unwrap_or(true);

            if should_poll {
                force_http_refresh = false;
                last_http_poll_at = Some(now);

                if cached_creds.is_none() {
                    let can_discover = last_discover_at
                        .map(|t| now.duration_since(t) >= Duration::from_millis(1500))
                        .unwrap_or(true);
                    if can_discover {
                        last_discover_at = Some(now);
                        cached_creds = lcu::discover_credentials();
                    }
                }

                if let Some(creds) = cached_creds.clone() {
                    match lcu::poll_snapshot(&http, &creds).await {
                        Ok(mut snap) => {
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
                                update_tray_window_mode_advisory(&app, creds.install_dir.as_ref());
                            }

                            // Ensure WS connection is running for these credentials
                            let key = (creds.port, creds.token.clone());
                            let can_retry_ws = ws_next_retry_at
                                .map(|t| now >= t)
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
                        Err(_) => {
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
                            disconnect_since.get_or_insert(now);
                            last_ok_snap = None;
                        }
                    }
                } else {
                    disconnect_since.get_or_insert(now);
                    last_ok_snap = None;
                }
            }

            let (effective_snap, hard_disconnected) = if let Some(ref snap) = last_ok_snap {
                (snap.clone(), false)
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

            let snap_changed = !effective_snap.semantically_eq(&last_emitted_snap);
            if snap_changed {
                {
                    let mut guard = state.connection.write().await;
                    *guard = effective_snap.clone();
                }
                last_emitted_snap = effective_snap.clone();
                let _ = app.emit("lcu:state", &effective_snap);
            }

            // 3.5 Drive live roster sync & 1s Live Client Data polling on phase transitions
            let current_live_phase = if hard_disconnected {
                GameflowPhase::Disconnected
            } else {
                effective_snap.phase.clone()
            };
            match post_game_tracker.observe(
                &current_live_phase,
                effective_snap.summoner.as_ref().map(|s| s.puuid.as_str()),
                effective_snap.queue_id,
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
            if current_live_phase != last_live_phase {
                last_live_phase = current_live_phase.clone();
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
                    _ => {
                        clear_live_state(&app, &state).await;
                    }
                }
            }

            if current_live_phase == GameflowPhase::InProgress {
                let should_poll_live = last_live_client_poll_at
                    .map(|t| now.duration_since(t) >= Duration::from_secs(1))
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
                            None,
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
                            let cached_build = if hero_id > 0 {
                                state_lc.hero_builds.read().await.get(&hero_id).cloned()
                            } else {
                                None
                            };
                            let effective_build = if hero_id > 0 && cached_build.is_none() {
                                let fetched = state_lc.ensure_hero_build(&app_lc, hero_id, false).await;
                                if fetched.champion_id == hero_id {
                                    Some(fetched)
                                } else {
                                    None
                                }
                            } else {
                                cached_build
                            };

                            if state_lc.session_gen.load(Ordering::SeqCst) != my_session_gen {
                                flag.store(false, Ordering::Release);
                                return;
                            }

                            // Detect death transition (false -> true) to increment death-audit counter
                            // so every trip to the grey screen triggers a fresh enemy-equipment audit!
                            let just_died = {
                                let prev = state_lc.live_client.read().await;
                                prev.connected && !prev.is_dead && next_lc.is_dead
                            };
                            if just_died {
                                state_lc.death_audit_count.fetch_add(1, Ordering::Relaxed);
                                state_lc
                                    .last_death_audit_bits
                                    .store(next_lc.game_time.to_bits(), Ordering::Relaxed);
                            }

                            // Read picked_augments/special_rules/manual_round AFTER all network awaits
                            // so manual clicks or OCR picks during the poll are never overwritten
                            state_lc
                                .enrich_live_client_derived(
                                    &mut next_lc,
                                    hero_id,
                                    effective_build.as_ref(),
                                )
                                .await;

                            let changed = {
                                let prev = state_lc.live_client.read().await;
                                prev.connected != next_lc.connected
                                    || prev.is_dead != next_lc.is_dead
                                    || (prev.respawn_timer - next_lc.respawn_timer).abs() >= 0.4
                                    || (prev.current_gold - next_lc.current_gold).abs() >= 5.0
                                    || prev.owned_item_ids != next_lc.owned_item_ids
                                    || prev.active_level != next_lc.active_level
                                    || prev.players != next_lc.players
                                    || prev.tactics != next_lc.tactics
                                    || prev.build_advisories != next_lc.build_advisories
                                    || prev.picked_augments != next_lc.picked_augments
                                    || prev.active_archetype_key != next_lc.active_archetype_key
                                    || prev.archetype_switch_notice != next_lc.archetype_switch_notice
                                    || prev.next_item_goal != next_lc.next_item_goal
                                    || prev.death_audit_count != next_lc.death_audit_count
                                    || prev.current_round != next_lc.current_round
                                    || prev.economy_hint != next_lc.economy_hint
                                    || prev.stat_warnings != next_lc.stat_warnings
                                    || (next_lc.game_time - prev.game_time).abs() >= 2.0
                            };
                            if changed && state_lc.session_gen.load(Ordering::SeqCst) == my_session_gen {
                                {
                                    let mut guard = state_lc.live_client.write().await;
                                    *guard = next_lc.clone();
                                }
                                let _ = app_lc.emit("live:client", &next_lc);
                            }
                        }
                        flag.store(false, Ordering::Release);
                    });
                }
            }

            // 4. Drive overlays unless desktop preview is currently active
            let game_rect = overlay::find_riot_game_client_rect();
            let game_window_found = game_rect.is_some();
            let side_visible = state.side_overlays_visible.load(Ordering::Relaxed);

            if let Some(rem) = preview_rem {
                was_preview = true;
                let cfg = state.layout.read().await.clone();
                let mut visible_surfaces = Vec::new();
                if cfg.augments.enabled {
                    visible_surfaces.push("overlay-augments".to_string());
                }
                if cfg.death.enabled {
                    visible_surfaces.push("overlay-death".to_string());
                }
                if cfg.build.enabled {
                    visible_surfaces.push("overlay-build".to_string());
                }
                if cfg.players.enabled {
                    visible_surfaces.push("overlay-players".to_string());
                }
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
                    let _ = app.emit("overlay:state", &ev);
                }
                continue;
            }

            if was_preview {
                was_preview = false;
                tracker.invalidate();
            }

            let layout_ver = state.layout_version.load(Ordering::Relaxed);
            let mut visible_surfaces: Vec<String> = Vec::new();
            let mut augments_shown = false;

            if hard_disconnected || !state.frontend_booted.load(Ordering::Acquire) {
                tracker.hide_all(&app);
            } else {
                match effective_snap.phase {
                    GameflowPhase::InProgress => {
                        if let Some(rect) = game_rect {
                            let cfg = state.layout.read().await.clone();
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
                                if cfg.auto_detect_augments && cfg.augments.enabled {
                                    let due = last_auto_probe_at
                                        .map(|t| now.duration_since(t) >= Duration::from_millis(900))
                                        .unwrap_or(true);
                                    if due {
                                        // Copy scalar fields and drop live_client read lock BEFORE locking auto_detect
                                        let (is_kiwi, lc_connected, lc_game_time, lc_is_dead) = {
                                            let lc = state.live_client.read().await;
                                            let kiwi = matches!(
                                                effective_snap.queue_id,
                                                Some(2400) | Some(3270)
                                            ) || lc.game_mode.eq_ignore_ascii_case("KIWI");
                                            (kiwi, lc.connected, lc.game_time, lc.is_dead)
                                        };
                                        let should_probe = {
                                            let mut ad = state.auto_detect.write().await;
                                            ad.should_probe_now(
                                                now,
                                                is_kiwi,
                                                lc_connected,
                                                lc_game_time,
                                                lc_is_dead,
                                            )
                                        };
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
                                            );
                                        }
                                    }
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
                        let cfg = state.layout.read().await.clone();
                        tracker.sync_hide(&app, "overlay-augments");
                        tracker.sync_hide(&app, "overlay-death");
                        tracker.sync_hide(&app, "overlay-build");
                        tracker.sync_hide(&app, "overlay-players");

                        let lobby_anchor = overlay::find_riot_lobby_client_rect();

                        // Pre-pick ARAM/KIWI Champion Cards: fast LCU poll + native WinRT OCR directly on
                        // RCLIENT «选择你的英雄» cards while local_champion_id == 0 (0% CPU after picking!).
                        let is_aram_or_kiwi = matches!(
                            effective_snap.queue_id,
                            Some(2400) | Some(3270) | Some(450)
                        );
                        if is_aram_or_kiwi {
                            let (need_fast_poll, need_card_ocr) = {
                                let lg = state.live_game.read().await;
                                let unpicked = lg.phase != GameflowPhase::ChampSelect || lg.local_champion_id == 0;
                                // Keep retrying OCR while unpicked whenever fewer than 2 valid cards are found
                                // OR any slot in a 2/3-card layout is still unrecognized (0) — heals card flip-in misses!
                                let valid_offered = lg.offered_champion_ids.iter().filter(|&&id| id > 0).count();
                                let has_missing_slot = lg.offered_champion_ids.iter().any(|&id| id <= 0);
                                (unpicked, unpicked && (valid_offered < 2 || has_missing_slot))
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
                                    let ocr_due = last_draft_ocr_at
                                        .map(|t| t.elapsed() >= Duration::from_millis(550))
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
                                                ocr::run_champ_select_cards_ocr_with_hint(
                                                    anchor,
                                                    &dd_ocr,
                                                    &existing_cards,
                                                )
                                            })
                                            .await;
                                            if let Ok(ids) = res {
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
                                                                live::refresh_personal_memory_for_snapshot(
                                                                    &mut snap,
                                                                    &st_mem,
                                                                    &dd_mem,
                                                                );
                                                                snap
                                                            })
                                                            .await
                                                        {
                                                            {
                                                                let mut lg = st_c.live_game.write().await;
                                                                lg.personal_champion_stats =
                                                                    enriched.personal_champion_stats.clone();
                                                            }
                                                            let _ = app_c.emit("live:snapshot", &enriched);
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

            // Sample read-only cursor coordinates ONLY for visible hover-enabled click-through overlays
            for hover_label in ["overlay-draft", "overlay-augments"] {
                if visible_surfaces.iter().any(|s| s == hover_label) {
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
                let _ = app.emit("overlay:state", &ev);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn post_game_tracker_triggers_once_per_completed_match() {
        let mut tracker = PostGameSyncTracker::default();

        // Lobby / ChampSelect without entering InProgress never triggers
        assert_eq!(
            tracker.observe(&GameflowPhase::Lobby, Some("me"), Some(2400), 1000),
            PostGameSyncAction::None
        );
        assert_eq!(
            tracker.observe(&GameflowPhase::ChampSelect, Some("me"), Some(2400), 2000),
            PostGameSyncAction::None
        );
        assert_eq!(
            tracker.observe(&GameflowPhase::Lobby, Some("me"), Some(2400), 3000),
            PostGameSyncAction::None
        );

        // Entering InProgress cancels any stale pending sync; subsequent InProgress ticks enrich context
        assert_eq!(
            tracker.observe(&GameflowPhase::InProgress, None, None, 10_000),
            PostGameSyncAction::CancelPending
        );
        assert_eq!(
            tracker.observe(&GameflowPhase::InProgress, Some("me"), Some(2400), 15_000),
            PostGameSyncAction::None
        );
        // Transient None queue_id during InProgress must not wipe known queue_id
        assert_eq!(
            tracker.observe(&GameflowPhase::InProgress, Some("me"), None, 20_000),
            PostGameSyncAction::None
        );

        // Leaving InProgress into WaitingForStats triggers exactly once
        assert_eq!(
            tracker.observe(&GameflowPhase::WaitingForStats, Some("me"), None, 25_000),
            PostGameSyncAction::TriggerSync(ActiveMatchContext {
                puuid: Some("me".to_string()),
                queue_id: Some(2400),
                last_seen_in_progress_ms: 20_000,
            })
        );
        // Subsequent EndOfGame -> Lobby -> Matchmaking must NOT re-trigger
        assert_eq!(
            tracker.observe(&GameflowPhase::EndOfGame, Some("me"), Some(2400), 28_000),
            PostGameSyncAction::None
        );
        assert_eq!(
            tracker.observe(&GameflowPhase::Lobby, Some("me"), Some(2400), 32_000),
            PostGameSyncAction::None
        );
        assert_eq!(
            tracker.observe(&GameflowPhase::Matchmaking, Some("me"), Some(2400), 35_000),
            PostGameSyncAction::None
        );
    }

    #[test]
    fn post_game_tracker_survives_disconnect_and_respects_expiry() {
        let mut tracker = PostGameSyncTracker::default();
        assert_eq!(
            tracker.observe(&GameflowPhase::InProgress, Some("me"), Some(450), 1000),
            PostGameSyncAction::CancelPending
        );

        // Disconnecting mid-game must NOT trigger sync and preserves context
        assert_eq!(
            tracker.observe(&GameflowPhase::Disconnected, None, None, 5000),
            PostGameSyncAction::None
        );
        // Reconnecting directly into EndOfGame still triggers once
        assert_eq!(
            tracker.observe(&GameflowPhase::EndOfGame, Some("me"), None, 12_000),
            PostGameSyncAction::TriggerSync(ActiveMatchContext {
                puuid: Some("me".to_string()),
                queue_id: Some(450),
                last_seen_in_progress_ms: 1000,
            })
        );

        // Expired context (> 3h) is silently dropped
        assert_eq!(
            tracker.observe(&GameflowPhase::InProgress, Some("me"), Some(420), 1000),
            PostGameSyncAction::CancelPending
        );
        assert_eq!(
            tracker.observe(
                &GameflowPhase::Lobby,
                Some("me"),
                Some(420),
                1000 + POST_GAME_CONTEXT_MAX_AGE_MS + 1,
            ),
            PostGameSyncAction::None
        );
    }
}
