import { defineStore } from "pinia";
import { computed, markRaw, onScopeDispose, ref, shallowRef, watch } from "vue";
import { safeInvoke, safeListen } from "@/lib/tauri";
import { cachedIconUrl } from "@/lib/iconCache";
import type {
  EntityPatchNote,
  HexHeroBuildDetail,
  LiveAugmentStatus,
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
  blueTeam: [],
  redTeam: [],
  loadingPlayers: false,
  updatedAtMs: 0,
};

const EMPTY_LIVE_CLIENT: LiveClientSnapshot = {
  connected: false,
  gameTime: 0,
  activeChampionId: 0,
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
  updatedAtMs: 0,
};

export const useLiveStore = defineStore("live", () => {
  const game = shallowRef<LiveGameSnapshot>(markRaw({ ...EMPTY_LIVE_GAME }));
  const client = shallowRef<LiveClientSnapshot>(markRaw({ ...EMPTY_LIVE_CLIENT }));
  const augmentStatus = shallowRef<LiveAugmentStatus | null>(null);
  const pendingAugmentLabel = computed(() => {
    const status = augmentStatus.value;
    if (!status?.canCorrectAugments || !status.hasPending) return "";
    return status.pendingAugmentCount ? `待补 ${status.pendingAugmentCount} 个` : "待补录";
  });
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

  let disposed = false;
  let ocrCleared = false;
  const tasks = new Map<string, Promise<void>>();
  const unlisten: Array<() => void> = [];
  const retryTimers = new Map<string, ReturnType<typeof setTimeout>>();
  onScopeDispose(() => {
    disposed = true;
    for (const timer of retryTimers.values()) clearTimeout(timer);
    for (const stop of unlisten) stop();
  });

  function forgetTask(name: string) {
    clearTimeout(retryTimers.get(name));
    retryTimers.delete(name);
    tasks.delete(name);
  }

  // Concurrent bootstraps share subscriptions and reads. Only failed steps may run again.
  function ensureTask(name: string, run: () => Promise<void>, retry = true): Promise<void> {
    if (disposed) return Promise.resolve();
    const existing = tasks.get(name);
    if (existing) return existing;
    forgetTask(name);
    const task = run().catch((error) => {
      if (tasks.get(name) !== task || disposed) return;
      tasks.delete(name);
      console.warn(`[live] ${name} failed:`, error);
      if (retry) {
        retryTimers.set(name, setTimeout(() => { void ensureTask(name, run, false); }, 1000));
      }
    });
    tasks.set(name, task);
    return task;
  }

  function subscribe<T>(event: string, handler: (value: T) => void) {
    return ensureTask(event, async () => {
      const stop = await safeListen(event, handler);
      if (disposed) stop();
      else unlisten.push(stop);
    });
  }

  function readOnce<T>(command: string, apply: (value: T) => void, args?: Record<string, unknown>) {
    return ensureTask(command, async () => {
      const value = await safeInvoke<T>(command, args);
      if (!disposed && value != null) apply(value);
    });
  }

  const buildChampion = computed(() => {
    const { phase, localChampionId } = game.value;
    if (phase === "ChampSelect") return localChampionId;
    if (phase !== "InProgress") return 0;
    return (client.value.connected && client.value.activeChampionId) || localChampionId;
  });
  let buildGeneration = 0;
  watch([buildChampion, () => game.value.localPuuid, () => game.value.queueId], () => {
    buildGeneration++;
    forgetTask("get_hero_build_detail");
    heroBuild.value = null;
  }, { flush: "sync" });

  function applyBuild(detail: HexHeroBuildDetail | null) {
    if (!detail || buildChampion.value <= 0 || detail.championId !== buildChampion.value) return;
    if (heroBuild.value && detail.fetchedAtMs < heroBuild.value.fetchedAtMs) return;
    heroBuild.value = markRaw(detail);
  }

  function loadCurrentBuild() {
    const championId = buildChampion.value;
    if (championId <= 0 || heroBuild.value) return;
    const generation = buildGeneration;
    void readOnce<HexHeroBuildDetail>("get_hero_build_detail", (detail) => {
      if (generation === buildGeneration) applyBuild(detail);
    }, { championId, forceRefresh: false });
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

  function applyGame(snap: LiveGameSnapshot) {
    if (snap.updatedAtMs >= game.value.updatedAtMs) game.value = markRaw(snap);
  }

  function applyClient(snap: LiveClientSnapshot) {
    const previous = client.value;
    // A force refresh reuses the sample time, and a disconnect has time zero.
    // Use publication order for polls, forced updates, F6 replay and reset alike.
    if (previous.liveSequence != null || snap.liveSequence != null) {
      if ((snap.liveSequence ?? -1) <= (previous.liveSequence ?? -1)) return;
    } else if (snap.updatedAtMs !== 0) {
      if (snap.updatedAtMs < previous.updatedAtMs) return;
      if (snap.updatedAtMs === previous.updatedAtMs &&
          (snap.augmentRevision ?? 0) < (previous.augmentRevision ?? 0)) return;
    }
    client.value = markRaw(rewriteClientIcons(snap));
  }

  function applyAugmentStatus(next: LiveAugmentStatus) {
    if (!augmentStatus.value || next.liveSequence > augmentStatus.value.liveSequence) {
      augmentStatus.value = markRaw(next);
    }
  }

  function applyPatchNotes(snap: PatchNotesSnapshot) {
    if (snap.patchVersion && snap.fetchedAtMs >= patchNotes.value.fetchedAtMs) {
      patchNotes.value = markRaw(snap);
    }
  }

  async function bootstrap(surface: SurfaceName = "main") {
    const needBuild = surface === "overlay-build" || surface === "overlay-draft";
    const needGame = needBuild || surface === "main" || surface === "overlay-players";
    const needClient = surface === "overlay-build" || surface === "overlay-death";
    const needOcr = surface === "overlay-augments";
    const needPatchNotes = needOcr || surface === "overlay-draft";

    // Subscribe first so a live update cannot fall between the initial read and registration.
    const subscriptions: Promise<void>[] = [];
    if (surface === "main") subscriptions.push(subscribe("live:augment-status", applyAugmentStatus));
    if (needGame) subscriptions.push(subscribe("live:snapshot", applyGame));
    if (needClient) {
      subscriptions.push(subscribe<LiveClientSnapshot>("live:client", (snap) => {
        const previousChampion = buildChampion.value;
        applyClient(snap);
        if (needBuild && snap.connected && previousChampion !== buildChampion.value) {
          loadCurrentBuild();
        }
      }));
    }
    if (needBuild) subscriptions.push(subscribe("live:hero-build", applyBuild));
    if (needOcr) {
      subscriptions.push(
        subscribe<OcrAugmentResultEvent>("ocr:augment-result", (ev) => {
          ocrResult.value = markRaw(rewriteOcrIcons(ev));
        }),
        subscribe("ocr:augment-clear", () => {
          ocrCleared = true;
          ocrResult.value = null;
        })
      );
    }
    if (needPatchNotes) subscriptions.push(subscribe("patchnotes:ready", applyPatchNotes));
    await Promise.all(subscriptions);

    const snapshots: Promise<void>[] = [];
    if (surface === "main") snapshots.push(readOnce("get_live_augment_status", applyAugmentStatus));
    if (needGame) {
      snapshots.push(readOnce<LiveGameSnapshot>("get_live_game_snapshot", (snap) => {
        applyGame(snap);
        if (needBuild) loadCurrentBuild();
      }));
    }
    if (needClient) {
      const initialClient = client.value;
      snapshots.push(readOnce<LiveClientSnapshot>("get_live_client_snapshot", (snap) => {
        // A stream reset uses timestamp zero. It must still take precedence over a pending read.
        if (client.value === initialClient || snap.liveSequence != null) applyClient(snap);
        if (needBuild) loadCurrentBuild();
      }));
    }
    if (needOcr) {
      snapshots.push(readOnce<OcrAugmentResultEvent>("get_last_ocr_result", (ocr) => {
        if (!ocrCleared && (!ocrResult.value || ocr.timestampMs >= ocrResult.value.timestampMs)) {
          ocrResult.value = markRaw(rewriteOcrIcons(ocr));
        }
      }));
    }
    if (needPatchNotes) {
      snapshots.push(readOnce("get_patch_notes", applyPatchNotes, { forceRefresh: false }));
    }
    await Promise.all(snapshots);
  }

  async function refreshNow(forceNetwork = true) {
    refreshing.value = true;
    try {
      await safeInvoke("refresh_live_game", { forceNetwork });
    } catch (e) {
      console.warn("[live] refreshNow failed:", e);
    } finally {
      setTimeout(() => {
        refreshing.value = false;
      }, 600);
    }
  }

  async function triggerOcrNow() {
    try {
      await safeInvoke("trigger_augment_ocr");
    } catch (e) {
      console.warn("[live] triggerOcrNow failed:", e);
    }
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
    augmentStatus,
    pendingAugmentLabel,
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
    refreshNow,
    triggerOcrNow,
  };
});
