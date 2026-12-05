import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { safeInvoke, safeListen } from "@/lib/tauri";
import type {
  ChampionMeta,
  DDragonCatalog,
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

  const tabs = ref<PlayerTab[]>([]);
  const activePuuid = ref<string | null>(null);
  const queueFilter = ref<QueueFilter>("kiwi");

  const overviews = ref<Record<string, PlayerMatchOverview>>({});
  const loadingKeys = ref<Record<string, boolean>>({});
  const errorKeys = ref<Record<string, string | null>>({});

  const searchLoading = ref(false);
  const searchError = ref<string | null>(null);

  let ddragonListenerBound = false;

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

  function championMeta(id: number): ChampionMeta | null {
    return ddragon.value.champions[String(id)] ?? null;
  }

  function itemMeta(id: number): ItemMeta | null {
    if (!id) return null;
    return ddragon.value.items[String(id)] ?? null;
  }

  function profileIconUrl(iconId: number): string {
    const ver = ddragon.value.version || "16.23.1";
    return "https://ddragon.leagueoflegends.com/cdn/" + ver + "/img/profileicon/" + iconId + ".png";
  }

  function ensureSelfTab(summoner: SummonerBrief) {
    if (!summoner.puuid) return;
    const existing = tabs.value.find((t) => t.puuid === summoner.puuid);
    if (existing) {
      existing.gameName = summoner.gameName;
      existing.tagLine = summoner.tagLine;
      existing.summonerLevel = summoner.summonerLevel;
      existing.profileIconId = summoner.profileIconId;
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
        gameName: player.gameName,
        tagLine: player.tagLine,
        summonerLevel: player.summonerLevel ?? 0,
        profileIconId: player.profileIconId ?? 0,
        isSelf: false,
      });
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
      await ensureDDragon();
      const res = await safeInvoke<PlayerMatchOverview>("sync_player_matches", {
        puuid,
        queueFilter: queue,
        forceRefresh,
      });
      if (res) {
        overviews.value[key] = res;
      }
    } catch (err) {
      errorKeys.value[key] = err instanceof Error ? err.message : String(err);
    } finally {
      loadingKeys.value[key] = false;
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
    tabs,
    activePuuid,
    activeTab,
    queueFilter,
    currentOverview,
    isCurrentLoading,
    currentError,
    searchLoading,
    searchError,
    ensureDDragon,
    championMeta,
    itemMeta,
    profileIconUrl,
    ensureSelfTab,
    openPlayerTab,
    closePlayerTab,
    selectPlayerTab,
    setQueueFilter,
    syncPlayer,
    refreshCurrent,
    searchAndOpen,
    savePlayerNote,
  };
});
