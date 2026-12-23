import { defineStore } from "pinia";
import { computed, markRaw, ref, shallowRef } from "vue";
import { safeInvoke, safeListen } from "@/lib/tauri";
import type {
  EntityPatchNote,
  HexHeroBuildDetail,
  LiveClientSnapshot,
  LiveGameSnapshot,
  OcrAugmentResultEvent,
  PatchNotesSnapshot,
} from "@/types/ipc";

const EMPTY_PATCH_NOTES: PatchNotesSnapshot = {
  patchVersion: "",
  patchTitle: "",
  publishedAt: "",
  sourceUrl: "",
  fetchedAtMs: 0,
  champions: {},
  augments: {},
};

const EMPTY_LIVE_GAME: LiveGameSnapshot = {
  phase: "None",
  queueId: null,
  queueFilter: "kiwi",
  modeLabel: "等待对局",
  myTeamId: 0,
  localPuuid: null,
  localChampionId: 0,
  offeredChampionIds: [],
  benchChampionIds: [],
  myBans: [],
  theirBans: [],
  blueTeam: [],
  redTeam: [],
  loadingPlayers: false,
  updatedAtMs: 0,
};

const EMPTY_LIVE_CLIENT: LiveClientSnapshot = {
  connected: false,
  gameTime: 0,
  gameMode: "",
  activeRiotId: "",
  activeChampionName: "",
  activeChampionId: 0,
  activeLevel: 0,
  currentGold: 0,
  isDead: false,
  respawnTimer: 0,
  ownedItemIds: [],
  nextItemGoal: null,
  activeArchetypeKey: null,
  archetypeSwitchNotice: null,
  tactics: null,
  buildAdvisories: [],
  pickedAugments: [],
  currentRound: 1,
  players: [],
  updatedAtMs: 0,
};

export const useLiveStore = defineStore("live", () => {
  const game = shallowRef<LiveGameSnapshot>(markRaw({ ...EMPTY_LIVE_GAME }));
  const client = shallowRef<LiveClientSnapshot>(markRaw({ ...EMPTY_LIVE_CLIENT }));
  const heroBuild = shallowRef<HexHeroBuildDetail | null>(null);
  const ocrResult = shallowRef<OcrAugmentResultEvent | null>(null);
  const patchNotes = shallowRef<PatchNotesSnapshot>(markRaw({ ...EMPTY_PATCH_NOTES }));
  const refreshing = ref(false);

  /** Unified myTeam / enemyTeam getters (handles myTeamId === 0 fallback cleanly). */
  const isMyRed = computed(() => {
    if (game.value.myTeamId === 200) return true;
    if (game.value.myTeamId === 100) return false;
    return game.value.blueTeam.length === 0 && game.value.redTeam.length > 0;
  });
  const myTeam = computed(() => (isMyRed.value ? game.value.redTeam : game.value.blueTeam));
  const enemyTeam = computed(() => (isMyRed.value ? game.value.blueTeam : game.value.redTeam));

  let initialized = false;
  let unlisteners: Array<() => void> = [];
  let ocrClearedAtMs = 0;

  function syncHeroBuildWithSnapshot(snap: LiveGameSnapshot) {
    const inMatch = snap.phase === "ChampSelect" || snap.phase === "InProgress";
    if (!inMatch || snap.localChampionId <= 0) {
      heroBuild.value = null;
      return;
    }
    if (heroBuild.value && heroBuild.value.championId !== snap.localChampionId) {
      heroBuild.value = null;
    }
  }

  async function bootstrap() {
    if (initialized) return;
    initialized = true;
    try {
      const fns = await Promise.all([
        safeListen<LiveGameSnapshot>("live:snapshot", (snap) => {
          game.value = markRaw(snap);
          syncHeroBuildWithSnapshot(snap);
        }),
        safeListen<LiveClientSnapshot>("live:client", (snap) => {
          if (snap.updatedAtMs === 0 || snap.updatedAtMs >= client.value.updatedAtMs) {
            client.value = markRaw(snap);
          }
        }),
        safeListen<HexHeroBuildDetail | null>("live:hero-build", (detail) => {
          heroBuild.value = detail ? markRaw(detail) : null;
        }),
        safeListen<OcrAugmentResultEvent>("ocr:augment-result", (ev) => {
          ocrResult.value = markRaw(ev);
        }),
        safeListen<boolean>("ocr:augment-clear", () => {
          ocrClearedAtMs = Date.now();
          ocrResult.value = null;
        }),
        safeListen<PatchNotesSnapshot>("patchnotes:ready", (snap) => {
          if (snap && snap.patchVersion) {
            patchNotes.value = markRaw(snap);
          }
        }),
      ]);
      unlisteners = fns.filter((fn): fn is () => void => typeof fn === "function");

      const [g, c, ocr, pn] = await Promise.all([
        safeInvoke<LiveGameSnapshot>("get_live_game_snapshot"),
        safeInvoke<LiveClientSnapshot>("get_live_client_snapshot"),
        safeInvoke<OcrAugmentResultEvent | null>("get_last_ocr_result"),
        safeInvoke<PatchNotesSnapshot>("get_patch_notes", { forceRefresh: false }),
      ]);
      if (pn && pn.patchVersion) {
        patchNotes.value = markRaw(pn);
      }
      if (g && g.updatedAtMs >= game.value.updatedAtMs) {
        game.value = markRaw(g);
        syncHeroBuildWithSnapshot(g);
      }
      if (c && c.updatedAtMs >= client.value.updatedAtMs) {
        client.value = markRaw(c);
      }
      if (
        ocr &&
        ocrClearedAtMs === 0 &&
        (!ocrResult.value || ocr.timestampMs >= ocrResult.value.timestampMs)
      ) {
        ocrResult.value = markRaw(ocr);
      }
      // Fetch hero build asynchronously WITHOUT blocking initial client/ocr paint
      const targetChamp = game.value.localChampionId || client.value.activeChampionId;
      if (
        targetChamp > 0 &&
        (game.value.phase === "ChampSelect" || game.value.phase === "InProgress")
      ) {
        void safeInvoke<HexHeroBuildDetail>("get_hero_build_detail", {
          championId: targetChamp,
          forceRefresh: false,
        }).then((b) => {
          const curChamp = game.value.localChampionId || client.value.activeChampionId;
          if (b && b.championId === curChamp) {
            heroBuild.value = markRaw(b);
          }
        });
      }
    } catch {
      initialized = false;
    }
  }

  function dispose() {
    for (const fn of unlisteners) {
      fn();
    }
    unlisteners = [];
    initialized = false;
  }

  async function refreshNow(forceNetwork = true) {
    refreshing.value = true;
    try {
      await safeInvoke("refresh_live_game", { forceNetwork });
    } finally {
      setTimeout(() => {
        refreshing.value = false;
      }, 600);
    }
  }

  async function triggerOcrNow() {
    await safeInvoke("trigger_augment_ocr");
  }

  async function togglePickedAugment(augmentId: number) {
    await safeInvoke<number[]>("toggle_picked_augment", { augmentId });
  }

  async function setAugmentRound(round: number | null) {
    await safeInvoke<number>("set_augment_round", { round });
  }

  function championPatchNote(championId: number): EntityPatchNote | null {
    if (!championId || championId <= 0) return null;
    return patchNotes.value.champions[String(championId)] ?? null;
  }

  function augmentPatchNote(augmentId: number | null | undefined): EntityPatchNote | null {
    if (!augmentId || augmentId <= 0) return null;
    return patchNotes.value.augments[String(augmentId)] ?? null;
  }

  return {
    game,
    client,
    heroBuild,
    ocrResult,
    patchNotes,
    refreshing,
    isMyRed,
    myTeam,
    enemyTeam,
    championPatchNote,
    augmentPatchNote,
    bootstrap,
    dispose,
    refreshNow,
    triggerOcrNow,
    togglePickedAugment,
    setAugmentRound,
  };
});
