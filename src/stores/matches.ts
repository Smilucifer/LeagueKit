import { defineStore } from "pinia";
import { computed, markRaw, nextTick, onScopeDispose, ref, shallowReactive, shallowRef, triggerRef } from "vue";
import { safeInvoke, safeListen } from "@/lib/tauri";
import { cachedIconUrl } from "@/lib/iconCache";
import type {
  AugmentCatalogItem,
  ChampionMeta,
  DDragonCatalog,
  HexDataSnapshot,
  ItemMeta,
  LobbyInvalidatedEvent,
  MatchesAutoSyncedEvent,
  RanksReadyEvent,
  MatchTimelinePayload,
  PlayerMatchOverview,
  PlayerTab,
  QueueFilter,
  SummonerBrief,
} from "@/types/ipc";

export type DetailSubTab = "overview" | "table" | "events" | "builds" | "timeline";
export const MAX_DISPLAY_MATCHES = 1000;

// The Rust estimator includes both ends of its seven-day interval.
export function scheduleLobbyExpiry(oldest: number, refresh: () => void) {
  const deadline = oldest + 7 * 86_400_000 + 1;
  const timer = setTimeout(refresh, Math.max(0, deadline - Date.now()));
  return () => clearTimeout(timer);
}

export function matchKey(match: { gameId: number; platformMatchId?: string; gameCreationMs?: number }): string {
  const platformId = match.platformMatchId?.trim();
  if (platformId) return platformId.toUpperCase();
  return match.gameCreationMs
    ? `unknown:${match.gameId}:${match.gameCreationMs}`
    : String(match.gameId);
}

export interface TabUiSnapshot {
  scrollTop: number;
  expandedGameId: string | null;
  queueFilter: QueueFilter;
  page: number;
  pageSize: number;
}

const SPELL_ID_MAP: Record<number, string> = {
  1: "SummonerBoost",
  3: "SummonerExhaust",
  4: "SummonerFlash",
  6: "SummonerHaste",
  7: "SummonerHeal",
  11: "SummonerSmite",
  12: "SummonerTeleport",
  13: "SummonerMana",
  14: "SummonerDot",
  21: "SummonerBarrier",
  32: "SummonerSnowball",
  39: "SummonerSnowURFSnowball_Mark",
  2201: "SummonerCherryHold",
  2202: "SummonerCherryFlash",
};

export const useMatchesStore = defineStore("matches", () => {
  // shallowRef avoids deep Proxy overhead on large static catalogs & 300+ match lists
  const ddragon = shallowRef<DDragonCatalog>({
    version: "16.23.1",
    champions: {},
    items: {},
  });
  const ddragonLoaded = ref(false);

  const hexData = shallowRef<HexDataSnapshot>({
    dtstatdate: "",
    fetchedAtMs: 0,
    catalog: {},
    augments: [],
    heroes: [],
    notice: null,
  });
  const hexLoaded = ref(false);
  const hexLoading = ref(false);

  const tabs = ref<PlayerTab[]>([]);
  const activePuuid = ref<string | null>(null);
  const queueFilter = ref<QueueFilter>("kiwi");

  // Per-tab UI state (scrollTop, expandedGameId, queueFilter, pagination)
  const tabUiState = ref<Record<string, TabUiSnapshot>>({});
  // Isolated detail sub-tab state so switching overview/table/events/builds/timeline NEVER re-renders MatchHistoryView!
  const detailSubTabs = ref<Record<string, DetailSubTab>>({});

  const overviews = shallowRef<Record<string, PlayerMatchOverview>>({});
  const displayLimits = ref<Record<string, number>>({});
  const loadingKeys = ref<Record<string, boolean>>({});
  const loadingMoreKeys = ref<Record<string, boolean>>({});
  const errorKeys = ref<Record<string, string | null>>({});

  // Notes belong to a player across modes and survive a history view remount.
  type NoteDraft = { text: string; status: "editing" | "saving" | "error" };
  const noteDrafts = shallowReactive(new Map<string, NoteDraft>());
  const savedNotes = shallowReactive(new Map<string, string>());
  const noteWrites = new Map<string, Promise<void>>();
  const currentNote = computed(() => {
    const puuid = activePuuid.value;
    const draft = puuid ? noteDrafts.get(puuid) : undefined;
    return {
      text: draft?.text ?? (puuid && savedNotes.get(puuid)) ?? "",
      error: draft?.status === "error",
    };
  });

  const timelines = shallowRef<Record<string, MatchTimelinePayload>>({});
  const timelineLoading = ref<Record<string, boolean>>({});
  const timelineErrors = ref<Record<string, string | null>>({});

  const searchLoading = ref(false);
  const searchError = ref<string | null>(null);

  let ddragonInflight: Promise<void> | null = null;
  let ddragonPendingReload = false;
  let hexGeneration = -1;
  let hexRequest = 0;
  let hexApplied = 0;

  const listeners = new Map<string, Promise<void>>();
  const unlisten: Array<() => void> = [];
  let disposed = false;
  onScopeDispose(() => {
    disposed = true;
    for (const stop of unlisten) stop();
    for (const state of summaries.values()) clearExpiry(state);
  });

  function listenOnce<T>(event: string, handle: (payload: T) => void) {
    const existing = listeners.get(event);
    if (existing) return existing;
    const task = safeListen(event, handle).then((stop) => {
      if (disposed) stop();
      else unlisten.push(stop);
    }).catch((error) => {
      listeners.delete(event);
      console.warn(`[matches] ${event} subscription failed:`, error);
    });
    listeners.set(event, task);
    return task;
  }

  const ALL_QUEUE_FILTERS: QueueFilter[] = ["kiwi", "ranked", "aram"];

  const activeTab = computed<PlayerTab | null>(() => {
    if (!activePuuid.value) return null;
    return tabs.value.find((t) => t.puuid === activePuuid.value) ?? null;
  });

  const currentKey = computed(() =>
    activePuuid.value ? activePuuid.value + ":" + queueFilter.value : null
  );

  const currentOverview = computed<PlayerMatchOverview | null>(() => {
    if (!currentKey.value) return null;
    return overviews.value[currentKey.value] ?? null;
  });

  const isCurrentLoading = computed(() => {
    if (!currentKey.value) return false;
    return Boolean(loadingKeys.value[currentKey.value]);
  });

  const isCurrentLoadingMore = computed(() => {
    if (!currentKey.value) return false;
    return Boolean(loadingMoreKeys.value[currentKey.value]);
  });

  const currentError = computed(() => {
    if (!currentKey.value) return null;
    return errorKeys.value[currentKey.value] ?? null;
  });

  function ensureUiState(puuid: string): TabUiSnapshot {
    if (!tabUiState.value[puuid]) {
      tabUiState.value[puuid] = {
        scrollTop: 0,
        expandedGameId: null,
        queueFilter: queueFilter.value,
        page: 1,
        pageSize: 20,
      };
    }
    return tabUiState.value[puuid];
  }

  const currentUiState = computed<TabUiSnapshot>(() => {
    const p = activePuuid.value;
    if (!p) {
      return { scrollTop: 0, expandedGameId: null, queueFilter: queueFilter.value, page: 1, pageSize: 20 };
    }
    return ensureUiState(p);
  });

  function getDetailSubTab(puuid: string): DetailSubTab {
    return detailSubTabs.value[puuid] ?? "overview";
  }

  function setDetailSubTab(puuid: string, subTab: DetailSubTab) {
    detailSubTabs.value[puuid] = subTab;
  }

  function saveCurrentScroll() {
    const p = activePuuid.value;
    if (!p) return;
    const el = document.getElementById("main-scroll-canvas");
    const prev = ensureUiState(p);
    prev.scrollTop = el ? el.scrollTop : prev.scrollTop;
    prev.queueFilter = queueFilter.value;
  }

  function restoreTabScroll(puuid: string) {
    const saved = tabUiState.value[puuid];
    const targetTop = saved ? saved.scrollTop : 0;
    void nextTick(() => {
      const el = document.getElementById("main-scroll-canvas");
      if (el) {
        el.scrollTop = targetTop;
      }
    });
  }

  function setExpandedGame(gameId: string | null) {
    const p = activePuuid.value;
    if (!p) return;
    ensureUiState(p).expandedGameId = gameId;
  }

  function setPage(nextPage: number) {
    const p = activePuuid.value;
    if (!p) return;
    const st = ensureUiState(p);
    st.page = Math.max(1, nextPage);
    st.expandedGameId = null;
    const el = document.getElementById("main-scroll-canvas");
    if (el) el.scrollTop = 0;
  }

  function setPageSize(size: number) {
    const p = activePuuid.value;
    if (!p) return;
    const st = ensureUiState(p);
    st.pageSize = size;
    st.page = 1;
    st.expandedGameId = null;
  }

  async function ensureDDragon() {
    await listenOnce<string>("ddragon:ready", () => {
      void loadDDragonMeta(true);
    });
    if (!ddragonLoaded.value) {
      await loadDDragonMeta();
    }
  }

  async function loadDDragonMeta(fromReadyEvent = false) {
    if (ddragonInflight) {
      if (fromReadyEvent) ddragonPendingReload = true;
      await ddragonInflight;
      return;
    }
    ddragonInflight = (async () => {
      try {
        do {
          ddragonPendingReload = false;
          const meta = await safeInvoke<DDragonCatalog>("get_ddragon_meta");
          if (meta && Object.keys(meta.champions).length > 0) {
            for (const c of Object.values(meta.champions)) {
              if (c.iconUrl) c.iconUrl = cachedIconUrl(c.iconUrl);
            }
            for (const it of Object.values(meta.items)) {
              if (it.iconUrl) it.iconUrl = cachedIconUrl(it.iconUrl);
            }
            ddragon.value = markRaw(meta);
            ddragonLoaded.value = true;
          }
        } while (ddragonPendingReload);
      } catch (e) {
        console.warn("[matches] loadDDragonMeta failed:", e);
      } finally {
        ddragonInflight = null;
      }
    })();
    await ddragonInflight;
  }

  async function ensureHexData(forceRefresh = false) {
    void ensureDDragon();
    await listenOnce<number>("hexdata:ready", (generation) => {
      if (generation <= hexGeneration) return;
      hexGeneration = generation;
      // The loading command can itself emit this event, even for a partial catalog.
      void fetchHexData(true);
    });
    if (!hexLoading.value && (forceRefresh || !hexLoaded.value)) {
      hexLoading.value = true;
      try {
        await fetchHexData(false, forceRefresh);
      } finally {
        hexLoading.value = false;
      }
    }
  }

  async function fetchHexData(snapshotOnly: boolean, forceRefresh = false) {
    const request = ++hexRequest;
    try {
      const snap = snapshotOnly
        ? await safeInvoke<HexDataSnapshot>("read_hex_data_snapshot")
        : await safeInvoke<HexDataSnapshot>("get_hex_data", { forceRefresh });
      if (!snap || request < hexApplied) return;
      hexApplied = request;
      for (const aug of Object.values(snap.catalog)) {
        if (aug.iconUrl) aug.iconUrl = cachedIconUrl(aug.iconUrl);
        if (aug.smallIconUrl) aug.smallIconUrl = cachedIconUrl(aug.smallIconUrl);
      }
      for (const aug of snap.augments) {
        if (aug.iconUrl) aug.iconUrl = cachedIconUrl(aug.iconUrl);
      }
      hexData.value = markRaw(snap);
      hexLoaded.value = snap.augments.length > 0 || Object.keys(snap.catalog).length > 0;
    } catch (e) {
      console.warn("[matches] fetchHexData failed:", e);
    }
  }

  async function loadMatchTimeline(gameId: number, platformMatchId?: string, gameCreationMs?: number) {
    const key = matchKey({ gameId, platformMatchId, gameCreationMs });
    if (timelines.value[key] || timelineLoading.value[key]) return;
    timelineLoading.value[key] = true;
    timelineErrors.value[key] = null;
    try {
      const res = await safeInvoke<MatchTimelinePayload>("get_match_timeline", {
        gameId,
        platformMatchId: platformMatchId?.trim().toUpperCase() || null,
        gameCreationMs: gameCreationMs ?? null,
      });
      if (res) {
        const keys = Object.keys(timelines.value);
        if (keys.length >= 30) {
          delete timelines.value[keys[0]];
          delete timelineLoading.value[keys[0]];
          delete timelineErrors.value[keys[0]];
        }
        timelines.value[key] = markRaw(res);
        triggerRef(timelines);
      }
    } catch (err) {
      timelineErrors.value[key] = err instanceof Error ? err.message : String(err);
    } finally {
      timelineLoading.value[key] = false;
    }
  }

  function championMeta(id: number): ChampionMeta | null {
    return ddragon.value.champions[String(id)] ?? null;
  }

  function itemMeta(id: number): ItemMeta | null {
    if (!id) return null;
    const direct = ddragon.value.items[String(id)];
    if (direct) return direct;
    if (id >= 10000) {
      return ddragon.value.items[String(id % 10000)] ?? null;
    }
    return null;
  }

  function augmentMeta(id: number): AugmentCatalogItem | null {
    if (!id) return null;
    return hexData.value.catalog[String(id)] ?? null;
  }

  function profileIconUrl(iconId: number): string {
    const ver = ddragon.value.version || "16.23.1";
    return cachedIconUrl(
      "https://ddragon.leagueoflegends.com/cdn/" + ver + "/img/profileicon/" + iconId + ".png"
    );
  }

  function summonerSpellIconUrl(spellId: number): string | null {
    const key = SPELL_ID_MAP[spellId];
    if (!key) return null;
    const ver = ddragon.value.version || "16.23.1";
    return cachedIconUrl(
      "https://ddragon.leagueoflegends.com/cdn/" + ver + "/img/spell/" + key + ".png"
    );
  }

  function patchTabFromBrief(puuid: string, brief: Partial<SummonerBrief>) {
    const tab = tabs.value.find((t) => t.puuid === puuid);
    if (!tab) return;
    if (brief.gameName && brief.gameName.trim()) tab.gameName = brief.gameName;
    if (brief.tagLine && brief.tagLine.trim()) tab.tagLine = brief.tagLine;
    if (brief.summonerLevel && brief.summonerLevel > 0) tab.summonerLevel = brief.summonerLevel;
    if (brief.profileIconId && brief.profileIconId > 0) tab.profileIconId = brief.profileIconId;
  }

  async function hydrateTabBrief(puuid: string) {
    try {
      const brief = await safeInvoke<SummonerBrief>("lookup_summoner", { query: puuid });
      if (brief && brief.puuid === puuid) {
        patchTabFromBrief(puuid, brief);
      }
    } catch {
      // Silently keep existing fields if LCU is busy or disconnected
    }
  }

  function ensureSelfTab(summoner: SummonerBrief) {
    if (!summoner.puuid) return;
    const prevSelfPuuid = tabs.value.find((t) => t.isSelf)?.puuid ?? null;

    for (const t of tabs.value) {
      if (t.puuid !== summoner.puuid && t.isSelf) {
        t.isSelf = false;
      }
    }

    const existingIdx = tabs.value.findIndex((t) => t.puuid === summoner.puuid);
    if (existingIdx !== -1) {
      const existing = tabs.value[existingIdx];
      patchTabFromBrief(summoner.puuid, summoner);
      existing.isSelf = true;
      if (existingIdx !== 0) {
        tabs.value.splice(existingIdx, 1);
        tabs.value.unshift(existing);
      }
    } else {
      tabs.value.unshift({
        puuid: summoner.puuid,
        gameName: summoner.gameName,
        tagLine: summoner.tagLine,
        summonerLevel: summoner.summonerLevel,
        profileIconId: summoner.profileIconId,
        isSelf: true,
      });
    }

    const switchingFromPrevSelf = Boolean(
      prevSelfPuuid && prevSelfPuuid !== summoner.puuid && activePuuid.value === prevSelfPuuid
    );
    if (!activePuuid.value || switchingFromPrevSelf) {
      if (switchingFromPrevSelf) {
        saveCurrentScroll();
      }
      activePuuid.value = summoner.puuid;
      const uiState = ensureUiState(summoner.puuid);
      queueFilter.value = uiState.queueFilter;
      restoreTabScroll(summoner.puuid);
      const key = summoner.puuid + ":" + queueFilter.value;
      if (!overviews.value[key]) {
        void syncPlayer(summoner.puuid, queueFilter.value, false);
      }
    }
  }

  function openPlayerTab(player: {
    puuid: string;
    gameName: string;
    tagLine: string;
    summonerLevel?: number;
    profileIconId?: number;
  }) {
    if (!player.puuid) return;
    if (activePuuid.value && activePuuid.value !== player.puuid) {
      saveCurrentScroll();
    }
    const existing = tabs.value.find((t) => t.puuid === player.puuid);
    if (!existing) {
      tabs.value.push({
        puuid: player.puuid,
        gameName: player.gameName || "",
        tagLine: player.tagLine || "",
        summonerLevel: player.summonerLevel ?? 0,
        profileIconId: player.profileIconId ?? 0,
        isSelf: false,
      });
    } else {
      patchTabFromBrief(player.puuid, player);
    }
    const target = tabs.value.find((t) => t.puuid === player.puuid);
    if (target && (!target.gameName || target.profileIconId === 0 || target.summonerLevel === 0)) {
      void hydrateTabBrief(player.puuid);
    }
    activePuuid.value = player.puuid;
    const saved = tabUiState.value[player.puuid];
    if (saved) {
      queueFilter.value = saved.queueFilter;
    }
    const key = player.puuid + ":" + queueFilter.value;
    if (!overviews.value[key]) {
      void syncPlayer(player.puuid, queueFilter.value, false);
    }
    restoreTabScroll(player.puuid);
  }

  function closePlayerTab(puuid: string) {
    const idx = tabs.value.findIndex((t) => t.puuid === puuid);
    if (idx === -1 || tabs.value[idx].isSelf) return;
    tabs.value.splice(idx, 1);
    delete tabUiState.value[puuid];
    const summary = summaries.get(puuid);
    if (summary) clearExpiry(summary);
    summaries.delete(puuid);
    if (!noteDrafts.has(puuid)) savedNotes.delete(puuid);
    delete detailSubTabs.value[puuid];
    for (const queue of ALL_QUEUE_FILTERS) {
      const key = puuid + ":" + queue;
      delete overviews.value[key];
      delete displayLimits.value[key];
      delete errorKeys.value[key];
      delete loadingKeys.value[key];
      delete loadingMoreKeys.value[key];
      pendingReloads.delete(key);
      cacheReads.delete(key);
      reqSeq[key] = (reqSeq[key] ?? 0) + 1;
    }
    triggerRef(overviews);
    if (activePuuid.value === puuid) {
      const next = tabs.value[Math.max(0, idx - 1)] ?? tabs.value[0] ?? null;
      activePuuid.value = next ? next.puuid : null;
      if (next) {
        const saved = tabUiState.value[next.puuid];
        if (saved) queueFilter.value = saved.queueFilter;
        restoreTabScroll(next.puuid);
      }
    }
  }

  function selectPlayerTab(puuid: string) {
    if (activePuuid.value === puuid) return;
    saveCurrentScroll();
    activePuuid.value = puuid;
    const target = tabs.value.find((t) => t.puuid === puuid);
    if (target && (!target.gameName || target.profileIconId === 0)) {
      void hydrateTabBrief(puuid);
    }
    const saved = tabUiState.value[puuid];
    if (saved) {
      queueFilter.value = saved.queueFilter;
    }
    const key = puuid + ":" + queueFilter.value;
    if (!overviews.value[key]) {
      void syncPlayer(puuid, queueFilter.value, false);
    }
    restoreTabScroll(puuid);
  }

  function setQueueFilter(next: QueueFilter) {
    queueFilter.value = next;
    if (activePuuid.value) {
      const cur = ensureUiState(activePuuid.value);
      cur.queueFilter = next;
      cur.expandedGameId = null;
      cur.page = 1;
      const key = activePuuid.value + ":" + next;
      if (!overviews.value[key]) {
        void syncPlayer(activePuuid.value, next, false);
      }
    }
  }

  const reqSeq: Record<string, number> = {};
  type MatchChannel = PlayerMatchOverview["channelUsed"];
  type ReloadOptions = {
    channelHint?: MatchChannel;
    refreshSummary?: boolean;
    skip?: QueueFilter;
    directOnly?: boolean;
    lobbyRevision?: number;
  };
  const pendingReloads = new Map<string, ReloadOptions>();
  const cacheReads = new Map<string, { seq: number; options: ReloadOptions }>();

  // The KIWI window and personal LP each belong to a player, across all queues.
  type Lobby = PlayerMatchOverview["haidouMmr"];
  type SummaryStamp = { lobbyRevision: number; rankRevision: number; historyRevision: number; noteRevision: number };
  type PlayerSummary = SummaryStamp & {
    lobby?: Lobby;
    rank?: PlayerMatchOverview["rankedSummary"];
    rankInvalidated: boolean;
    queued: boolean;
    reading: boolean;
    oldestRankMs?: number | null;
    cancelLobbyExpiry?: () => void;
    rankExpiry?: ReturnType<typeof setTimeout>;
  };
  const summaries = new Map<string, PlayerSummary>();
  let nextHistory = 0;

  function summaryStamp(puuid: string, cacheOnly = false): SummaryStamp {
    let state = summaries.get(puuid);
    if (!state) {
      state = { lobbyRevision: 0, rankRevision: 0, historyRevision: 0, noteRevision: 0, rankInvalidated: false, queued: false, reading: false };
      summaries.set(puuid, state);
    }
    const { lobbyRevision, rankRevision, historyRevision, noteRevision } = state;
    // A cache read belongs to the latest *completed* history load. It must
    // never supersede a writer that was still in flight when the read began.
    return { lobbyRevision, rankRevision, noteRevision, historyRevision: cacheOnly ? historyRevision : ++nextHistory };
  }

  function clearExpiry(state: PlayerSummary) {
    state.cancelLobbyExpiry?.();
    clearTimeout(state.rankExpiry);
  }

  function publishSummary(puuid: string, state: PlayerSummary) {
    const oldest = state.lobby?.oldestRankMs;
    if (oldest !== state.oldestRankMs) {
      state.cancelLobbyExpiry?.();
      state.oldestRankMs = oldest;
      state.cancelLobbyExpiry = oldest == null ? undefined
        : scheduleLobbyExpiry(oldest, () => requestLobby(puuid));
    }
    for (const queue of ALL_QUEUE_FILTERS) {
      const key = puuid + ":" + queue;
      const current = overviews.value[key];
      if (!current) continue;
      const haidouMmr = state.lobby === undefined ? current.haidouMmr : state.lobby;
      const rankedSummary = state.rank === undefined ? current.rankedSummary : state.rank;
      if (current.haidouMmr !== haidouMmr || current.rankedSummary !== rankedSummary) {
        overviews.value[key] = markRaw({ ...current, haidouMmr, rankedSummary });
      }
    }
    triggerRef(overviews);
  }

  function publishOverview(
    puuid: string, key: string, stamp: SummaryStamp, res: PlayerMatchOverview,
    { cacheOnly = false, refreshSummary = false } = {},
  ) {
    const state = summaries.get(puuid);
    if (!state || disposed) return;
    const currentHistory = stamp.historyRevision >= state.historyRevision;
    if (stamp.lobbyRevision !== state.lobbyRevision) {
      // The sync may have written *after* an overlapping read took its snapshot.
      // Same-source corrections do not count towards syncedNewMatches.
      if (!cacheOnly) requestLobby(puuid);
    } else if (currentHistory) {
      state.lobby = res.haidouMmr;
    }
    if (currentHistory) state.historyRevision = stamp.historyRevision;
    // Pagination can supersede the event's cache-only request. Any overview
    // started after the invalidation can confirm the new rank, including null.
    const confirmRank = refreshSummary || state.rankInvalidated;
    if (stamp.rankRevision === state.rankRevision
        && (confirmRank || (currentHistory && (!cacheOnly || res.rankedSummary != null)))) {
      clearTimeout(state.rankExpiry);
      const remaining = (res.rankedSummary?.expiresAtMs ?? Infinity) - Date.now();
      state.rank = remaining <= 0 ? null : res.rankedSummary;
      if (remaining > 0 && Number.isFinite(remaining)) {
        state.rankExpiry = setTimeout(() => {
          if (disposed || summaries.get(puuid) !== state) return;
          state.rank = null;
          publishSummary(puuid, state);
        }, remaining);
      }
      if (confirmRank) {
        state.rankInvalidated = false;
        state.rankRevision++;
      }
    }
    // A sync started before a successful note write may still return the old note.
    if (stamp.noteRevision === state.noteRevision) savedNotes.set(puuid, res.playerNote ?? "");
    else res.playerNote = savedNotes.get(puuid) || null;
    overviews.value[key] = markRaw(res);
    publishSummary(puuid, state);
  }

  function requestLobby(puuid: string) {
    const state = summaries.get(puuid);
    if (!state || disposed) return;
    // Invalidate immediately, even if an earlier read is still in flight.
    state.lobbyRevision++;
    state.queued = true;
    if (state.reading) return;
    state.reading = true;
    queueMicrotask(async () => {
      while (state.queued && !disposed && summaries.get(puuid) === state) {
        state.queued = false;
        const { lobbyRevision, historyRevision } = state;
        try {
          const estimate = await safeInvoke<Lobby>("read_player_lobby", { puuid });
          if (disposed || summaries.get(puuid) !== state || lobbyRevision !== state.lobbyRevision
              || historyRevision !== state.historyRevision) continue;
          state.lobbyRevision++;
          state.lobby = estimate; // null clears the last game after a roster correction.
          publishSummary(puuid, state);
        } catch {
          // Keep the last successful estimate when a local read fails.
        }
      }
      state.reading = false;
    });
  }

  function recordHistoryError(
    puuid: string, key: string, stamp: SummaryStamp, err: unknown, interrupted?: ReloadOptions,
  ) {
    errorKeys.value[key] = err instanceof Error ? err.message : String(err);
    // A failed request cannot replace an interrupted match or rank read.
    // Restore a single local read, preferring a newer queued channel hint.
    const state = summaries.get(puuid);
    const needsRank = state?.rankInvalidated && state.rankRevision === stamp.rankRevision;
    if (interrupted || needsRank) {
      const newer = pendingReloads.get(key);
      pendingReloads.set(key, {
        channelHint: newer?.channelHint ?? interrupted?.channelHint,
        refreshSummary: needsRank || newer?.refreshSummary || interrupted?.refreshSummary,
        lobbyRevision: newer?.lobbyRevision ?? interrupted?.lobbyRevision,
      });
    }
  }

  async function syncPlayer(puuid: string, queue: QueueFilter, forceRefresh: boolean) {
    const key = puuid + ":" + queue;
    if (loadingKeys.value[key] || loadingMoreKeys.value[key]) return;
    const interrupted = cacheReads.get(key)?.options;
    const seq = (reqSeq[key] = (reqSeq[key] ?? 0) + 1);
    const stamp = summaryStamp(puuid);
    loadingKeys.value[key] = true;
    errorKeys.value[key] = null;
    try {
      void ensureHexData();
      const limit = displayLimits.value[key] ?? 200;
      const res = await safeInvoke<PlayerMatchOverview>("sync_player_matches", {
        puuid,
        queueFilter: queue,
        forceRefresh,
        pages: 3,
        displayLimit: limit,
      });
      if (seq !== reqSeq[key]) return;
      if (res) {
        publishOverview(puuid, key, stamp, res, { refreshSummary: forceRefresh });
        if (queue === "kiwi" && res.syncedNewMatches > 0) requestReload(puuid, "kiwi", { skip: queue });
        const firstMe = res.matches[0]?.me;
        const tab = tabs.value.find((t) => t.puuid === puuid);
        if (tab && firstMe) {
          if (!tab.gameName && firstMe.gameName) tab.gameName = firstMe.gameName;
          if (!tab.tagLine && firstMe.tagLine) tab.tagLine = firstMe.tagLine;
        }
      }
    } catch (err) {
      if (seq === reqSeq[key]) recordHistoryError(puuid, key, stamp, err, interrupted);
    } finally {
      if (seq === reqSeq[key]) {
        loadingKeys.value[key] = false;
        void reloadCachedOverview(puuid, queue);
      }
    }
  }

  async function collectMoreMatches(pages = 5) {
    if (!activePuuid.value) return;
    const puuid = activePuuid.value;
    const queue = queueFilter.value;
    const key = puuid + ":" + queue;
    if (loadingMoreKeys.value[key] || loadingKeys.value[key]) return;
    const interrupted = cacheReads.get(key)?.options;
    const seq = (reqSeq[key] = (reqSeq[key] ?? 0) + 1);
    const stamp = summaryStamp(puuid);
    const cur = overviews.value[key];
    const batchSize = pages * 40;
    const currentStored = cur ? cur.totalStoredInQueue : 0;
    const nextLimit = Math.min(MAX_DISPLAY_MATCHES, Math.max((displayLimits.value[key] ?? 200) + batchSize, currentStored + batchSize));
    loadingMoreKeys.value[key] = true;
    errorKeys.value[key] = null;
    try {
      const res = await safeInvoke<PlayerMatchOverview>("sync_player_matches", {
        puuid,
        queueFilter: queue,
        forceRefresh: true,
        startIndex: Math.max(1, currentStored),
        pages,
        displayLimit: nextLimit,
      });
      if (seq !== reqSeq[key]) return;
      if (res) {
        displayLimits.value[key] = nextLimit;
        publishOverview(puuid, key, stamp, res);
        if (queue === "kiwi" && res.syncedNewMatches > 0) requestReload(puuid, "kiwi", { skip: queue });
      }
    } catch (err) {
      if (seq === reqSeq[key]) recordHistoryError(puuid, key, stamp, err, interrupted);
    } finally {
      if (seq === reqSeq[key]) {
        loadingMoreKeys.value[key] = false;
        void reloadCachedOverview(puuid, queue);
      }
    }
  }

  async function refreshCurrent(forceRefresh = true) {
    if (!activePuuid.value) return;
    await syncPlayer(activePuuid.value, queueFilter.value, forceRefresh);
  }

  async function reloadCachedOverview(puuid: string, queue: QueueFilter) {
    const key = puuid + ":" + queue;
    const pending = pendingReloads.get(key);
    if (!pending || cacheReads.has(key)) return;
    if (loadingKeys.value[key] || loadingMoreKeys.value[key]) return;
    const { channelHint, refreshSummary } = pending;
    pendingReloads.delete(key);
    const seq = (reqSeq[key] = (reqSeq[key] ?? 0) + 1);
    const stamp = summaryStamp(puuid, true);
    // A lightweight read may have already applied the same event while the
    // queue was busy. The list must still refresh without rolling back its score.
    stamp.lobbyRevision = pending.lobbyRevision ?? stamp.lobbyRevision;
    cacheReads.set(key, { seq, options: pending });
    try {
      const limit = displayLimits.value[key] ?? 200;
      const previous = overviews.value[key];
      const res = await safeInvoke<PlayerMatchOverview>("sync_player_matches", {
        puuid,
        queueFilter: queue,
        forceRefresh: false,
        cacheOnly: true,
        channelHint: channelHint ?? previous?.channelUsed ?? null,
        displayLimit: limit,
      });
      if (seq !== reqSeq[key]) return;
      if (!tabs.value.some((t) => t.puuid === puuid)) return;
      if (res) {
        if (res.puuid === puuid && previous?.puuid === puuid) {
          if (!channelHint) res.channelNotice ??= previous.channelNotice;
        }
        publishOverview(puuid, key, stamp, res, { cacheOnly: true, refreshSummary });
        const firstMe = res.matches[0]?.me;
        const tab = tabs.value.find((t) => t.puuid === puuid);
        if (tab && firstMe) {
          if (!tab.gameName && firstMe.gameName) tab.gameName = firstMe.gameName;
          if (!tab.tagLine && firstMe.tagLine) tab.tagLine = firstMe.tagLine;
        }
      }
    } catch {
      // Pure silent auto-refresh: preserve existing overview without surfacing transient errors
    } finally {
      if (cacheReads.get(key)?.seq === seq) {
        cacheReads.delete(key);
        void reloadCachedOverview(puuid, queue);
      }
    }
  }

  function requestReload(puuid: string, filter: QueueFilter | "all", options: ReloadOptions = {}) {
    const { channelHint, refreshSummary, skip } = options;
    if (!tabs.value.some((t) => t.puuid === puuid)) return;
    for (const queue of ALL_QUEUE_FILTERS) {
      if (queue === skip) continue;
      // All queue pages share this player's KIWI summary. Keep each other queue's own channel.
      const direct = filter === "all" || filter === queue;
      if (!direct && (filter !== "kiwi" || options.directOnly)) continue;
      const key = puuid + ":" + queue;
      const active = activePuuid.value === puuid && queueFilter.value === queue;
      if (!active && !overviews.value[key] && !loadingKeys.value[key] && !loadingMoreKeys.value[key]) continue;
      // Merge bursts in the same turn. A busy queue drains this flag in its finally block.
      const pending = pendingReloads.get(key);
      if (!pending) queueMicrotask(() => { void reloadCachedOverview(puuid, queue); });
      pendingReloads.set(key, {
        channelHint: (direct ? channelHint : undefined) ?? pending?.channelHint,
        refreshSummary: refreshSummary || pending?.refreshSummary,
        lobbyRevision: summaries.get(puuid)?.lobbyRevision,
      });
    }
  }

  async function ensureAutoSyncListener() {
    await Promise.all([
      listenOnce<MatchesAutoSyncedEvent>("matches:auto-synced", (ev) => {
        // The completed match may already have been saved by a concurrent sync.
        if (ev?.puuid) requestReload(ev.puuid, ev.queueFilter, { channelHint: ev.channelUsed });
      }),
      listenOnce<LobbyInvalidatedEvent>("matches:lobby-invalidated", (players) => {
        for (const puuid of players) {
          if (!summaries.has(puuid)) continue;
          requestLobby(puuid);
          requestReload(puuid, "kiwi", { directOnly: true });
        }
      }),
      listenOnce<RanksReadyEvent>("matches:ranks-ready", (ev) => {
        if (!ev?.puuid) return;
        if (ev.shared) {
          for (const tab of tabs.value) requestLobby(tab.puuid);
        } else {
          const state = summaries.get(ev.puuid);
          if (state) {
            state.rankRevision++;
            state.rankInvalidated = true;
          }
          requestReload(ev.puuid, "all", { refreshSummary: true });
        }
      }),
    ]);
  }

  async function searchAndOpen(query: string): Promise<boolean> {
    const trimmed = query.trim();
    if (!trimmed) return false;
    searchLoading.value = true;
    searchError.value = null;
    try {
      const brief = await safeInvoke<SummonerBrief>("lookup_summoner", { query: trimmed });
      if (!brief) {
        searchError.value = "需在桌面端连接客户端后搜索";
        return false;
      }
      openPlayerTab(brief);
      return true;
    } catch (err) {
      searchError.value = err instanceof Error ? err.message : String(err);
      return false;
    } finally {
      searchLoading.value = false;
    }
  }

  function editPlayerNote(puuid: string, text: string) {
    noteDrafts.set(puuid, { text, status: "editing" });
  }

  async function savePlayerNote(puuid: string, text = noteDrafts.get(puuid)?.text) {
    if (text === undefined) return false;
    const draft = noteDrafts.get(puuid);
    if (draft?.status === "saving" && draft.text === text) return false;
    const note = text.trim();
    const previous = noteWrites.get(puuid);
    // Reverting to the saved value still needs a write behind a pending change.
    if (!previous && note === (savedNotes.get(puuid) ?? "")) {
      noteDrafts.delete(puuid);
      return false;
    }

    // Each edit replaces this object. Only this exact submission may clear it.
    const submitted: NoteDraft = { text, status: "saving" };
    noteDrafts.set(puuid, submitted);
    const write = async () => {
      await safeInvoke("save_player_note", { puuid, note });
      const summary = summaries.get(puuid);
      if (summary) summary.noteRevision++;
      savedNotes.set(puuid, note);
      for (const queue of ALL_QUEUE_FILTERS) {
        const key = puuid + ":" + queue;
        const current = overviews.value[key];
        if (current) overviews.value[key] = markRaw({ ...current, playerNote: note || null });
      }
      triggerRef(overviews);
    };
    const pending = previous ? previous.then(write, write) : write();
    noteWrites.set(puuid, pending);
    try {
      await pending;
      if (noteDrafts.get(puuid) !== submitted) return false;
      noteDrafts.delete(puuid);
      if (!summaries.has(puuid)) savedNotes.delete(puuid);
      return true;
    } catch {
      if (noteDrafts.get(puuid) === submitted) noteDrafts.set(puuid, { text, status: "error" });
      return false;
    } finally {
      if (noteWrites.get(puuid) === pending) noteWrites.delete(puuid);
    }
  }

  return {
    ddragon,
    hexData,
    hexLoading,
    tabs,
    activePuuid,
    activeTab,
    queueFilter,
    currentOverview,
    currentUiState,
    isCurrentLoading,
    isCurrentLoadingMore,
    currentError,
    timelines,
    timelineLoading,
    timelineErrors,
    searchLoading,
    searchError,
    ensureDDragon,
    ensureHexData,
    ensureAutoSyncListener,
    loadMatchTimeline,
    championMeta,
    itemMeta,
    augmentMeta,
    profileIconUrl,
    summonerSpellIconUrl,
    ensureSelfTab,
    openPlayerTab,
    closePlayerTab,
    selectPlayerTab,
    setQueueFilter,
    setExpandedGame,
    setPage,
    setPageSize,
    getDetailSubTab,
    setDetailSubTab,
    syncPlayer,
    collectMoreMatches,
    refreshCurrent,
    searchAndOpen,
    currentNote,
    editPlayerNote,
    savePlayerNote,
  };
});
