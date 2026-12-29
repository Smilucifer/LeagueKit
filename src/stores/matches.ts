import { defineStore } from "pinia";
import { computed, markRaw, nextTick, ref, shallowRef, triggerRef } from "vue";
import { safeInvoke, safeListen } from "@/lib/tauri";
import { cachedIconUrl } from "@/lib/iconCache";
import type {
  AugmentCatalogItem,
  ChampionMeta,
  DDragonCatalog,
  HexDataSnapshot,
  ItemMeta,
  MatchesAutoSyncedEvent,
  MatchTimelinePayload,
  PlayerMatchOverview,
  PlayerTab,
  QueueFilter,
  SummonerBrief,
} from "@/types/ipc";

export type DetailSubTab = "overview" | "table" | "events" | "builds" | "timeline";

export interface TabUiSnapshot {
  scrollTop: number;
  expandedGameId: number | null;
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

  const timelines = shallowRef<Record<number, MatchTimelinePayload>>({});
  const timelineLoading = ref<Record<number, boolean>>({});
  const timelineErrors = ref<Record<number, string | null>>({});

  const searchLoading = ref(false);
  const searchError = ref<string | null>(null);

  let ddragonListenerBound = false;
  let ddragonInflight: Promise<void> | null = null;
  let ddragonPendingReload = false;
  let hexListenerBound = false;
  let hexPendingReload = false;
  let autoSyncListenerBound = false;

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

  function setExpandedGame(gameId: number | null) {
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
    if (!ddragonListenerBound) {
      ddragonListenerBound = true;
      await safeListen<string>("ddragon:ready", () => {
        void loadDDragonMeta(true);
      });
    }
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
    if (!hexListenerBound) {
      hexListenerBound = true;
      await safeListen<boolean>("hexdata:ready", () => {
        void fetchHexData(false, true);
      });
    }
    if (forceRefresh || !hexLoaded.value) {
      await fetchHexData(forceRefresh);
    }
  }

  async function fetchHexData(forceRefresh: boolean, fromReadyEvent = false) {
    if (hexLoading.value) {
      if (fromReadyEvent) hexPendingReload = true;
      return;
    }
    hexLoading.value = true;
    try {
      let currentForce = forceRefresh;
      do {
        hexPendingReload = false;
        await ensureDDragon();
        const snap = await safeInvoke<HexDataSnapshot>("get_hex_data", {
          forceRefresh: currentForce,
        });
        currentForce = false;
        if (snap) {
          for (const aug of Object.values(snap.catalog)) {
            if (aug.iconUrl) aug.iconUrl = cachedIconUrl(aug.iconUrl);
            if (aug.smallIconUrl) aug.smallIconUrl = cachedIconUrl(aug.smallIconUrl);
          }
          for (const aug of snap.augments) {
            if (aug.iconUrl) aug.iconUrl = cachedIconUrl(aug.iconUrl);
          }
          hexData.value = markRaw(snap);
          if (snap.augments.length > 0 || Object.keys(snap.catalog).length > 0) {
            hexLoaded.value = true;
          }
        }
      } while (hexPendingReload);
    } catch (e) {
      console.warn("[matches] fetchHexData failed:", e);
    } finally {
      hexLoading.value = false;
    }
  }

  async function loadMatchTimeline(gameId: number, platformMatchId?: string) {
    if (timelines.value[gameId] || timelineLoading.value[gameId]) return;
    timelineLoading.value[gameId] = true;
    timelineErrors.value[gameId] = null;
    try {
      const res = await safeInvoke<MatchTimelinePayload>("get_match_timeline", {
        gameId,
        platformMatchId: platformMatchId || null,
      });
      if (res) {
        const keys = Object.keys(timelines.value);
        if (keys.length >= 30) {
          delete timelines.value[Number(keys[0])];
        }
        timelines.value[gameId] = markRaw(res);
        triggerRef(timelines);
      }
    } catch (err) {
      timelineErrors.value[gameId] = err instanceof Error ? err.message : String(err);
    } finally {
      timelineLoading.value[gameId] = false;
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
    delete detailSubTabs.value[puuid];
    const prefix = puuid + ":";
    for (const k of Object.keys(overviews.value)) {
      if (k.startsWith(prefix)) delete overviews.value[k];
    }
    triggerRef(overviews);
    for (const k of Object.keys(displayLimits.value)) {
      if (k.startsWith(prefix)) delete displayLimits.value[k];
    }
    for (const k of Object.keys(errorKeys.value)) {
      if (k.startsWith(prefix)) delete errorKeys.value[k];
    }
    for (const k of Object.keys(loadingKeys.value)) {
      if (k.startsWith(prefix)) {
        delete loadingKeys.value[k];
        reqSeq[k] = (reqSeq[k] ?? 0) + 1;
      }
    }
    for (const k of Object.keys(loadingMoreKeys.value)) {
      if (k.startsWith(prefix)) {
        delete loadingMoreKeys.value[k];
        reqSeq[k] = (reqSeq[k] ?? 0) + 1;
      }
    }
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

  async function syncPlayer(puuid: string, queue: QueueFilter, forceRefresh: boolean) {
    const key = puuid + ":" + queue;
    if (loadingKeys.value[key] || loadingMoreKeys.value[key]) return;
    const seq = (reqSeq[key] = (reqSeq[key] ?? 0) + 1);
    loadingKeys.value[key] = true;
    errorKeys.value[key] = null;
    try {
      await Promise.all([ensureDDragon(), ensureHexData(false)]);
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
        overviews.value[key] = markRaw(res);
        triggerRef(overviews);
        const firstMe = res.matches[0]?.me;
        const tab = tabs.value.find((t) => t.puuid === puuid);
        if (tab && firstMe) {
          if (!tab.gameName && firstMe.gameName) tab.gameName = firstMe.gameName;
          if (!tab.tagLine && firstMe.tagLine) tab.tagLine = firstMe.tagLine;
        }
      }
    } catch (err) {
      if (seq === reqSeq[key]) {
        errorKeys.value[key] = err instanceof Error ? err.message : String(err);
      }
    } finally {
      if (seq === reqSeq[key]) {
        loadingKeys.value[key] = false;
      }
    }
  }

  async function collectMoreMatches(pages = 5) {
    if (!activePuuid.value) return;
    const puuid = activePuuid.value;
    const queue = queueFilter.value;
    const key = puuid + ":" + queue;
    if (loadingMoreKeys.value[key] || loadingKeys.value[key]) return;
    const seq = (reqSeq[key] = (reqSeq[key] ?? 0) + 1);
    const cur = overviews.value[key];
    const batchSize = pages * 40;
    const currentStored = cur ? cur.totalStoredInQueue : 0;
    const nextLimit = Math.min(1000, Math.max((displayLimits.value[key] ?? 200) + batchSize, currentStored + batchSize));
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
        overviews.value[key] = markRaw(res);
        triggerRef(overviews);
      }
    } catch (err) {
      if (seq === reqSeq[key]) {
        errorKeys.value[key] = err instanceof Error ? err.message : String(err);
      }
    } finally {
      if (seq === reqSeq[key]) {
        loadingMoreKeys.value[key] = false;
      }
    }
  }

  async function refreshCurrent(forceRefresh = true) {
    if (!activePuuid.value) return;
    await syncPlayer(activePuuid.value, queueFilter.value, forceRefresh);
  }

  async function reloadCachedOverview(
    puuid: string,
    queue: QueueFilter,
    channelHint?: string
  ) {
    const key = puuid + ":" + queue;
    if (loadingKeys.value[key] || loadingMoreKeys.value[key]) return;
    const seq = (reqSeq[key] = (reqSeq[key] ?? 0) + 1);
    try {
      await Promise.all([ensureDDragon(), ensureHexData(false)]);
      const limit = displayLimits.value[key] ?? 200;
      const res = await safeInvoke<PlayerMatchOverview>("sync_player_matches", {
        puuid,
        queueFilter: queue,
        forceRefresh: false,
        cacheOnly: true,
        channelHint: channelHint || null,
        displayLimit: limit,
      });
      if (seq !== reqSeq[key]) return;
      if (!tabs.value.some((t) => t.puuid === puuid)) return;
      if (res) {
        overviews.value[key] = markRaw(res);
        triggerRef(overviews);
        const firstMe = res.matches[0]?.me;
        const tab = tabs.value.find((t) => t.puuid === puuid);
        if (tab && firstMe) {
          if (!tab.gameName && firstMe.gameName) tab.gameName = firstMe.gameName;
          if (!tab.tagLine && firstMe.tagLine) tab.tagLine = firstMe.tagLine;
        }
      }
    } catch {
      // Pure silent auto-refresh: preserve existing overview without surfacing transient errors
    }
  }

  function handleAutoSynced(ev: MatchesAutoSyncedEvent) {
    if (!ev || !ev.puuid || ev.syncedNewMatches <= 0) return;
    const hasTab = tabs.value.some((t) => t.puuid === ev.puuid);
    if (!hasTab && activePuuid.value !== ev.puuid) return;

    const queuesToReload = new Set<QueueFilter>();
    if (ev.queueFilter === "all") {
      for (const q of ALL_QUEUE_FILTERS) {
        if (overviews.value[ev.puuid + ":" + q]) {
          queuesToReload.add(q);
        }
      }
      if (activePuuid.value === ev.puuid) {
        queuesToReload.add(queueFilter.value);
      }
    } else if (
      ev.queueFilter === "kiwi" ||
      ev.queueFilter === "ranked" ||
      ev.queueFilter === "aram"
    ) {
      if (
        overviews.value[ev.puuid + ":" + ev.queueFilter] ||
        (activePuuid.value === ev.puuid && queueFilter.value === ev.queueFilter)
      ) {
        queuesToReload.add(ev.queueFilter);
      }
    }

    for (const q of queuesToReload) {
      void reloadCachedOverview(ev.puuid, q, ev.channelUsed);
    }
  }

  async function ensureAutoSyncListener() {
    if (autoSyncListenerBound) return;
    autoSyncListenerBound = true;
    await safeListen<MatchesAutoSyncedEvent>("matches:auto-synced", (ev) => {
      handleAutoSynced(ev);
    });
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

  async function savePlayerNote(puuid: string, note: string) {
    await safeInvoke("save_player_note", { puuid, note });
    let touched = false;
    for (const key of Object.keys(overviews.value)) {
      if (key.startsWith(puuid + ":")) {
        overviews.value[key] = markRaw({
          ...overviews.value[key],
          playerNote: note.trim() ? note.trim() : null,
        });
        touched = true;
      }
    }
    if (touched) triggerRef(overviews);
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
    savePlayerNote,
  };
});
