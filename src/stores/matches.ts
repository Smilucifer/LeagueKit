import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { safeInvoke, safeListen } from "@/lib/tauri";
import type {
  AugmentCatalogItem,
  ChampionMeta,
  DDragonCatalog,
  HexDataSnapshot,
  ItemMeta,
  PlayerMatchOverview,
  PlayerTab,
  QueueFilter,
  SummonerBrief,
} from "@/types/ipc";

export const useMatchesStore = defineStore("matches", () => {
  const ddragon = ref<DDragonCatalog>({
    version: "16.23.1",
    champions: {},
    items: {},
  });
  const ddragonLoaded = ref(false);

  const hexData = ref<HexDataSnapshot>({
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

  const overviews = ref<Record<string, PlayerMatchOverview>>({});
  const displayLimits = ref<Record<string, number>>({});
  const loadingKeys = ref<Record<string, boolean>>({});
  const loadingMoreKeys = ref<Record<string, boolean>>({});
  const errorKeys = ref<Record<string, string | null>>({});

  const searchLoading = ref(false);
  const searchError = ref<string | null>(null);

  let ddragonListenerBound = false;
  let hexListenerBound = false;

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

  async function ensureDDragon() {
    if (!ddragonListenerBound) {
      ddragonListenerBound = true;
      await safeListen<string>("ddragon:ready", () => {
        void loadDDragonMeta();
      });
    }
    if (!ddragonLoaded.value) {
      await loadDDragonMeta();
    }
  }

  async function loadDDragonMeta() {
    const meta = await safeInvoke<DDragonCatalog>("get_ddragon_meta");
    if (meta && Object.keys(meta.champions).length > 0) {
      ddragon.value = meta;
      ddragonLoaded.value = true;
    }
  }

  async function ensureHexData(forceRefresh = false) {
    if (!hexListenerBound) {
      hexListenerBound = true;
      await safeListen<string>("hexdata:ready", () => {
        void fetchHexData(false);
      });
    }
    if (forceRefresh || !hexLoaded.value) {
      await fetchHexData(forceRefresh);
    }
  }

  async function fetchHexData(forceRefresh: boolean) {
    if (hexLoading.value) return;
    hexLoading.value = true;
    try {
      await ensureDDragon();
      const snap = await safeInvoke<HexDataSnapshot>("get_hex_data", { forceRefresh });
      if (snap) {
        hexData.value = snap;
        if (snap.augments.length > 0 || Object.keys(snap.catalog).length > 0) {
          hexLoaded.value = true;
        }
      }
    } finally {
      hexLoading.value = false;
    }
  }

  function championMeta(id: number): ChampionMeta | null {
    return ddragon.value.champions[String(id)] ?? null;
  }

  function itemMeta(id: number): ItemMeta | null {
    if (!id) return null;
    return ddragon.value.items[String(id)] ?? null;
  }

  function augmentMeta(id: number): AugmentCatalogItem | null {
    if (!id) return null;
    return hexData.value.catalog[String(id)] ?? null;
  }

  function profileIconUrl(iconId: number): string {
    const ver = ddragon.value.version || "16.23.1";
    return "https://ddragon.leagueoflegends.com/cdn/" + ver + "/img/profileicon/" + iconId + ".png";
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
    const existing = tabs.value.find((t) => t.puuid === summoner.puuid);
    if (existing) {
      patchTabFromBrief(summoner.puuid, summoner);
      existing.isSelf = true;
      if (!activePuuid.value) {
        activePuuid.value = summoner.puuid;
        void syncPlayer(summoner.puuid, queueFilter.value, false);
      }
      return;
    }

    tabs.value.unshift({
      puuid: summoner.puuid,
      gameName: summoner.gameName,
      tagLine: summoner.tagLine,
      summonerLevel: summoner.summonerLevel,
      profileIconId: summoner.profileIconId,
      isSelf: true,
    });
    if (!activePuuid.value) {
      activePuuid.value = summoner.puuid;
      void syncPlayer(summoner.puuid, queueFilter.value, false);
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
    const key = player.puuid + ":" + queueFilter.value;
    if (!overviews.value[key]) {
      void syncPlayer(player.puuid, queueFilter.value, false);
    }
  }

  function closePlayerTab(puuid: string) {
    const idx = tabs.value.findIndex((t) => t.puuid === puuid);
    if (idx === -1 || tabs.value[idx].isSelf) return;
    tabs.value.splice(idx, 1);
    if (activePuuid.value === puuid) {
      const next = tabs.value[Math.max(0, idx - 1)] ?? tabs.value[0] ?? null;
      activePuuid.value = next ? next.puuid : null;
    }
  }

  function selectPlayerTab(puuid: string) {
    activePuuid.value = puuid;
    const target = tabs.value.find((t) => t.puuid === puuid);
    if (target && (!target.gameName || target.profileIconId === 0)) {
      void hydrateTabBrief(puuid);
    }
    const key = puuid + ":" + queueFilter.value;
    if (!overviews.value[key]) {
      void syncPlayer(puuid, queueFilter.value, false);
    }
  }

  function setQueueFilter(next: QueueFilter) {
    queueFilter.value = next;
    if (activePuuid.value) {
      const key = activePuuid.value + ":" + next;
      if (!overviews.value[key]) {
        void syncPlayer(activePuuid.value, next, false);
      }
    }
  }

  async function syncPlayer(puuid: string, queue: QueueFilter, forceRefresh: boolean) {
    const key = puuid + ":" + queue;
    if (loadingKeys.value[key]) return;
    loadingKeys.value[key] = true;
    errorKeys.value[key] = null;
    try {
      await Promise.all([ensureDDragon(), ensureHexData(false)]);
      const limit = displayLimits.value[key] ?? 40;
      const res = await safeInvoke<PlayerMatchOverview>("sync_player_matches", {
        puuid,
        queueFilter: queue,
        forceRefresh,
        displayLimit: limit,
      });
      if (res) {
        overviews.value[key] = res;
        const firstMe = res.matches[0]?.me;
        const tab = tabs.value.find((t) => t.puuid === puuid);
        if (tab && firstMe) {
          if (!tab.gameName && firstMe.gameName) tab.gameName = firstMe.gameName;
          if (!tab.tagLine && firstMe.tagLine) tab.tagLine = firstMe.tagLine;
        }
      }
    } catch (err) {
      errorKeys.value[key] = err instanceof Error ? err.message : String(err);
    } finally {
      loadingKeys.value[key] = false;
    }
  }

  async function loadMoreMatches() {
    if (!activePuuid.value) return;
    const puuid = activePuuid.value;
    const queue = queueFilter.value;
    const key = puuid + ":" + queue;
    if (loadingMoreKeys.value[key] || loadingKeys.value[key]) return;
    const cur = overviews.value[key];
    const currentLoaded = cur ? Math.max(cur.matches.length, cur.totalStoredInQueue) : 0;
    const nextLimit = Math.max((displayLimits.value[key] ?? 40) + 40, currentLoaded + 40);
    loadingMoreKeys.value[key] = true;
    try {
      const res = await safeInvoke<PlayerMatchOverview>("sync_player_matches", {
        puuid,
        queueFilter: queue,
        forceRefresh: true,
        startIndex: cur ? cur.matches.length : 0,
        pages: 2,
        displayLimit: nextLimit,
      });
      if (res) {
        displayLimits.value[key] = nextLimit;
        overviews.value[key] = res;
      }
    } catch (err) {
      errorKeys.value[key] = err instanceof Error ? err.message : String(err);
    } finally {
      loadingMoreKeys.value[key] = false;
    }
  }

  async function refreshCurrent(forceRefresh = true) {
    if (!activePuuid.value) return;
    await syncPlayer(activePuuid.value, queueFilter.value, forceRefresh);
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
    for (const key of Object.keys(overviews.value)) {
      if (key.startsWith(puuid + ":")) {
        overviews.value[key] = {
          ...overviews.value[key],
          playerNote: note.trim() ? note.trim() : null,
        };
      }
    }
  }

  return {
    ddragon,
    ddragonLoaded,
    hexData,
    hexLoaded,
    hexLoading,
    tabs,
    activePuuid,
    activeTab,
    queueFilter,
    currentOverview,
    isCurrentLoading,
    isCurrentLoadingMore,
    currentError,
    searchLoading,
    searchError,
    ensureDDragon,
    ensureHexData,
    championMeta,
    itemMeta,
    augmentMeta,
    profileIconUrl,
    ensureSelfTab,
    openPlayerTab,
    closePlayerTab,
    selectPlayerTab,
    setQueueFilter,
    syncPlayer,
    loadMoreMatches,
    refreshCurrent,
    searchAndOpen,
    savePlayerNote,
  };
});
