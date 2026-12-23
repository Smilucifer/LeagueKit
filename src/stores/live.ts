import { defineStore } from "pinia";
import { computed, markRaw, ref, shallowRef } from "vue";
import { safeInvoke, safeListen } from "@/lib/tauri";
import { cachedIconUrl } from "@/lib/iconCache";
import type {
  EntityPatchNote,
  HexHeroBuildDetail,
  LiveClientSnapshot,
  LiveGameSnapshot,
  OcrAugmentResultEvent,
  PatchNotesSnapshot,
  SurfaceName,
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

  function rewriteClientIcons(snap: LiveClientSnapshot): LiveClientSnapshot {
    if (snap.nextItemGoal?.iconUrl) {
      snap.nextItemGoal.iconUrl = cachedIconUrl(snap.nextItemGoal.iconUrl);
    }
    return snap;
  }

  function rewriteOcrIcons(ev: OcrAugmentResultEvent): OcrAugmentResultEvent {
    for (const slot of ev.slots) {
      if (slot.iconUrl) {
        slot.iconUrl = cachedIconUrl(slot.iconUrl);
      }
    }
    return ev;
  }

  async function bootstrap(surface: SurfaceName = "main") {
    if (initialized) return;
    initialized = true;

    // Surface-scoped IPC subscriptions: each WebView2 binds ONLY the events & catalogs it renders
    const needGame =
      surface === "main" ||
      surface === "overlay-draft" ||
      surface === "overlay-players" ||
      surface === "overlay-build";
    const needClient =
      surface === "main" ||
      surface === "overlay-build" ||
      surface === "overlay-death" ||
      surface === "overlay-augments";
    const needBuild =
      surface === "main" || surface === "overlay-build" || surface === "overlay-draft";
    const needOcr = surface === "main" || surface === "overlay-augments";
    const needPatchNotes =
      surface === "main" || surface === "overlay-draft" || surface === "overlay-augments";

    try {
      const listenTasks: Array<Promise<(() => void) | undefined>> = [];
      if (needGame) {
        listenTasks.push(
          safeListen<LiveGameSnapshot>("live:snapshot", (snap) => {
            game.value = markRaw(snap);
            if (needBuild) {
              syncHeroBuildWithSnapshot(snap);
            }
          })
        );
      }
      if (needClient) {
        listenTasks.push(
          safeListen<LiveClientSnapshot>("live:client", (snap) => {
            if (snap.updatedAtMs === 0 || snap.updatedAtMs >= client.value.updatedAtMs) {
              client.value = markRaw(rewriteClientIcons(snap));
            }
          })
        );
      }
      if (needBuild) {
        listenTasks.push(
          safeListen<HexHeroBuildDetail | null>("live:hero-build", (detail) => {
            heroBuild.value = detail ? markRaw(detail) : null;
          })
        );
      }
      if (needOcr) {
        listenTasks.push(
          safeListen<OcrAugmentResultEvent>("ocr:augment-result", (ev) => {
            ocrResult.value = markRaw(rewriteOcrIcons(ev));
          }),
          safeListen<boolean>("ocr:augment-clear", () => {
            ocrClearedAtMs = Date.now();
            ocrResult.value = null;
          })
        );
      }
      if (needPatchNotes) {
        listenTasks.push(
          safeListen<PatchNotesSnapshot>("patchnotes:ready", (snap) => {
            if (snap && snap.patchVersion) {
              patchNotes.value = markRaw(snap);
            }
          })
        );
      }

      const fns = await Promise.all(listenTasks);
      unlisteners = fns.filter((fn): fn is () => void => typeof fn === "function");

      const [g, c, ocr, pn] = await Promise.all([
        needGame ? safeInvoke<LiveGameSnapshot>("get_live_game_snapshot") : Promise.resolve(null),
        needClient
          ? safeInvoke<LiveClientSnapshot>("get_live_client_snapshot")
          : Promise.resolve(null),
        needOcr
          ? safeInvoke<OcrAugmentResultEvent | null>("get_last_ocr_result")
          : Promise.resolve(null),
        needPatchNotes
          ? safeInvoke<PatchNotesSnapshot>("get_patch_notes", { forceRefresh: false })
          : Promise.resolve(null),
      ]);
      if (pn && pn.patchVersion) {
        patchNotes.value = markRaw(pn);
      }
      if (g && g.updatedAtMs >= game.value.updatedAtMs) {
        game.value = markRaw(g);
        if (needBuild) {
          syncHeroBuildWithSnapshot(g);
        }
      }
      if (c && c.updatedAtMs >= client.value.updatedAtMs) {
        client.value = markRaw(rewriteClientIcons(c));
      }
      if (
        ocr &&
        ocrClearedAtMs === 0 &&
        (!ocrResult.value || ocr.timestampMs >= ocrResult.value.timestampMs)
      ) {
        ocrResult.value = markRaw(rewriteOcrIcons(ocr));
      }
      // Fetch hero build asynchronously WITHOUT blocking initial client/ocr paint
      if (needBuild) {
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
