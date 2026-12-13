import { defineStore } from "pinia";
import { ref } from "vue";
import pkg from "../../package.json";
import localChangelog from "@/data/changelog.json";
import { isTauriRuntime, safeInvoke, safeListen } from "@/lib/tauri";
import type {
  ChangelogEntry,
  ConnectionSnapshot,
  HotkeyBindStatus,
  HotkeyProbeItem,
  OcrEngineStatus,
  OverlayLayoutConfig,
  OverlayStateEvent,
  UpdateCheckResult,
  UpdateProgressEvent,
  WindowModeCheck,
} from "@/types/ipc";

export type MainTab = "match-history" | "ongoing-game" | "hex-data" | "settings";

export const DEFAULT_LAYOUT: OverlayLayoutConfig = {
  layoutSchemaVersion: 5,
  opacity: 0.94,
  ocrHotkey: "F8",
  toggleSideHotkey: "F6",
  autoDetectAugments: true,
  draftRatingSource: "highElo",
  specialBuildRules: [
    {
      id: "armor_crash_chain_vest",
      enabled: true,
      title: "装甲冲击 → 多锁子甲开局",
      augmentKeywords: ["装甲冲击"],
      tooltipAllKeywords: [],
      recommendedItemIds: [1031],
      advice: "抓到「装甲冲击」先连买 2~3 件锁子甲 (800G) 拉满护甲收益，再转反甲/日炎/兰顿",
      priorityBeforeCore: true,
    },
    {
      id: "onhit_magic_terminus",
      enabled: true,
      title: "攻击附带法伤 / 飞弹 → 推荐界弓",
      augmentKeywords: ["暴击飞弹", "点亮他们", "注魔", "嗡嗡怪兽", "鼓声暴起", "深红钴蓝闪光", "将他们放倒"],
      tooltipAllKeywords: ["攻击", "魔法伤害"],
      recommendedItemIds: [3302],
      advice: "拥有攻击附带法伤/飞弹类强化，推荐出「界弓」(3000G) 吃满攻速与双穿",
      priorityBeforeCore: false,
    },
  ],
  augments: { x: 0.205, y: 0.048, w: 0.59, h: 0.134, enabled: true },
  death: { x: 0.369, y: 0.032, w: 0.262, h: 0.048, enabled: true },
  build: { x: 0.796, y: 0.145, w: 0.194, h: 0.425, enabled: true },
  players: { x: 0.012, y: 0.045, w: 0.195, h: 0.275, enabled: false },
  draft: { x: 0.0, y: 0.0, w: 1.0, h: 1.0, enabled: true },
};

export const useAppStore = defineStore("app", () => {
  const inTauri = ref(isTauriRuntime());
  const appVersion = pkg.version;
  const activeTab = ref<MainTab>("match-history");
  const sidebarCollapsed = ref(false);

  const connection = ref<ConnectionSnapshot>({
    connected: false,
    source: "none",
    transport: "none",
    port: null,
    phase: "Disconnected",
    queueId: null,
    sgpReady: false,
    sgpRegion: null,
    summoner: null,
    lastError: null,
    updatedAtMs: 0,
  });

  const hotkeys = ref<HotkeyProbeItem[]>([]);
  const hotkeysLoading = ref(false);
  const hotkeyStatus = ref<HotkeyBindStatus | null>(null);
  const ocrEngineStatus = ref<OcrEngineStatus | null>(null);
  const updateInfo = ref<UpdateCheckResult | null>(null);
  const updateChecking = ref(false);
  const updateInstalling = ref(false);
  const updateProgress = ref<UpdateProgressEvent | null>(null);
  const updateModalOpen = ref(false);
  const changelog = ref<ChangelogEntry[]>(localChangelog as ChangelogEntry[]);
  const windowMode = ref<WindowModeCheck | null>(null);
  const layout = ref<OverlayLayoutConfig>(structuredClone(DEFAULT_LAYOUT));
  const savedLayoutJson = ref<string>(JSON.stringify(DEFAULT_LAYOUT));
  const overlayState = ref<OverlayStateEvent>({
    previewActive: false,
    previewRemainingSec: 0,
    visibleSurfaces: [],
    phase: "Disconnected",
    gameWindowFound: false,
    sideOverlaysVisible: true,
    augmentsActive: false,
  });
  const saveNotice = ref<string | null>(null);

  let initialized = false;

  async function refreshConnection() {
    const snap = await safeInvoke<ConnectionSnapshot>("get_connection_snapshot");
    if (snap) connection.value = snap;
  }

  async function probeHotkeys() {
    hotkeysLoading.value = true;
    try {
      const [list, status] = await Promise.all([
        safeInvoke<HotkeyProbeItem[]>("probe_hotkey_conflicts"),
        safeInvoke<HotkeyBindStatus>("get_hotkey_status"),
      ]);
      if (list) hotkeys.value = list;
      if (status) hotkeyStatus.value = status;
    } finally {
      hotkeysLoading.value = false;
    }
  }

  async function checkWindowMode() {
    const res = await safeInvoke<WindowModeCheck>("check_game_window_mode");
    if (res) windowMode.value = res;
  }

  async function refreshOcrEngineStatus() {
    const res = await safeInvoke<OcrEngineStatus>("get_ocr_engine_status");
    if (res) ocrEngineStatus.value = res;
  }

  async function loadLayout() {
    const cfg = await safeInvoke<OverlayLayoutConfig>("get_overlay_layout");
    if (cfg) {
      layout.value = cfg;
      savedLayoutJson.value = JSON.stringify(cfg);
    }
  }

  let noticeTimer: ReturnType<typeof setTimeout> | null = null;
  function flashNotice(msg: string, ms = 2600) {
    saveNotice.value = msg;
    if (noticeTimer) clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => {
      saveNotice.value = null;
      noticeTimer = null;
    }, ms);
  }

  function revertUnsavedLayout() {
    if (!savedLayoutJson.value) return;
    try {
      layout.value = JSON.parse(savedLayoutJson.value) as OverlayLayoutConfig;
    } catch {
      /* ignore */
    }
  }

  async function saveLayout(): Promise<boolean> {
    try {
      const saved = await safeInvoke<OverlayLayoutConfig>("save_overlay_layout", {
        config: layout.value,
      });
      if (saved) {
        layout.value = saved;
        savedLayoutJson.value = JSON.stringify(saved);
        void probeHotkeys();
        flashNotice("布局与热键配置已保存并立即生效");
        return true;
      }
      flashNotice("保存失败：未能写入本地配置", 3500);
      return false;
    } catch (e) {
      flashNotice(`保存失败：${String(e)}`, 4000);
      return false;
    }
  }

  async function resetLayout(): Promise<boolean> {
    layout.value = structuredClone(DEFAULT_LAYOUT);
    return saveLayout();
  }

  async function triggerOverlayPreview(seconds = 8) {
    await safeInvoke("preview_overlays", { seconds, config: layout.value });
  }

  async function hideOverlaysNow() {
    await safeInvoke("hide_all_overlays");
  }

  async function relaunchAsAdmin(): Promise<boolean> {
    try {
      await safeInvoke("relaunch_as_admin");
      return true;
    } catch (e) {
      flashNotice(`提权重启失败：${String(e)}`, 4000);
      return false;
    }
  }

  async function checkForUpdates(silent = false): Promise<UpdateCheckResult | null> {
    if (updateChecking.value) return updateInfo.value;
    updateChecking.value = true;
    try {
      const res = await safeInvoke<UpdateCheckResult>("check_app_update");
      if (res) {
        updateInfo.value = res;
        if (!silent) {
          if (res.error && !res.updateAvailable) {
            flashNotice(`检查更新失败：${res.error}`, 4000);
          } else if (res.updateAvailable) {
            flashNotice(`发现新版本 v${res.latestVersion}`, 3500);
          } else {
            flashNotice(`当前 v${res.currentVersion} 已是最新版本`, 2600);
          }
        }
        return res;
      }
      return null;
    } finally {
      updateChecking.value = false;
    }
  }

  async function installUpdate(): Promise<boolean> {
    if (updateInstalling.value) return false;
    updateInstalling.value = true;
    updateProgress.value = {
      stage: "downloading",
      downloadedBytes: 0,
      totalBytes: updateInfo.value?.setupSizeBytes ?? 0,
      percent: 0,
      message: "正在准备下载更新包…",
    };
    try {
      await safeInvoke("install_app_update", { info: updateInfo.value });
      return true;
    } catch (e) {
      const msg = String(e);
      updateProgress.value = {
        stage: "error",
        downloadedBytes: 0,
        totalBytes: 0,
        percent: 0,
        message: msg,
      };
      flashNotice(`更新失败：${msg}`, 5000);
      return false;
    } finally {
      updateInstalling.value = false;
    }
  }

  async function openUpdateModal() {
    updateModalOpen.value = true;
    const remote = await safeInvoke<ChangelogEntry[] | null>("get_remote_changelog");
    if (remote && remote.length > 0) {
      changelog.value = remote;
    }
  }

  async function bootstrap() {
    if (initialized) return;
    initialized = true;

    await Promise.all([
      safeListen<ConnectionSnapshot>("lcu:state", (payload) => {
        connection.value = payload;
      }),
      safeListen<OverlayStateEvent>("overlay:state", (payload) => {
        overlayState.value = payload;
      }),
      safeListen<HotkeyBindStatus>("hotkeys:status", (payload) => {
        hotkeyStatus.value = payload;
      }),
      safeListen<OcrEngineStatus>("ocr:engine-status", (payload) => {
        ocrEngineStatus.value = payload;
      }),
      safeListen<UpdateCheckResult>("updater:available", (payload) => {
        updateInfo.value = payload;
        void safeInvoke<ChangelogEntry[] | null>("get_remote_changelog").then((remote) => {
          if (remote && remote.length > 0) {
            changelog.value = remote;
          }
        });
      }),
      safeListen<UpdateProgressEvent>("updater:progress", (payload) => {
        updateProgress.value = payload;
      }),
      safeListen<WindowModeCheck>("window-mode:update", (payload) => {
        windowMode.value = payload;
      }),
    ]);

    await Promise.all([
      refreshConnection(),
      loadLayout(),
      probeHotkeys(),
      checkWindowMode(),
      refreshOcrEngineStatus(),
    ]);

    await safeInvoke("frontend_ready");
  }

  return {
    inTauri,
    appVersion,
    activeTab,
    sidebarCollapsed,
    connection,
    hotkeys,
    hotkeysLoading,
    hotkeyStatus,
    ocrEngineStatus,
    updateInfo,
    updateChecking,
    updateInstalling,
    updateProgress,
    updateModalOpen,
    changelog,
    windowMode,
    layout,
    savedLayoutJson,
    overlayState,
    saveNotice,
    bootstrap,
    refreshConnection,
    probeHotkeys,
    checkWindowMode,
    checkForUpdates,
    openUpdateModal,
    installUpdate,
    saveLayout,
    revertUnsavedLayout,
    resetLayout,
    triggerOverlayPreview,
    hideOverlaysNow,
    relaunchAsAdmin,
  };
});
