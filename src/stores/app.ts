import { defineStore } from "pinia";
import { ref } from "vue";
import { isTauriRuntime, safeInvoke, safeListen } from "@/lib/tauri";
import type {
  ConnectionSnapshot,
  HotkeyBindStatus,
  HotkeyProbeItem,
  OverlayLayoutConfig,
  OverlayStateEvent,
  WindowModeCheck,
} from "@/types/ipc";

export type MainTab = "match-history" | "ongoing-game" | "hex-data" | "settings";

export const DEFAULT_LAYOUT: OverlayLayoutConfig = {
  layoutSchemaVersion: 5,
  opacity: 0.94,
  ocrHotkey: "F8",
  toggleSideHotkey: "F6",
  autoDetectAugments: true,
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
      safeListen<WindowModeCheck>("window-mode:update", (payload) => {
        windowMode.value = payload;
      }),
    ]);

    await Promise.all([
      refreshConnection(),
      loadLayout(),
      probeHotkeys(),
      checkWindowMode(),
    ]);

    await safeInvoke("frontend_ready");
  }

  return {
    inTauri,
    activeTab,
    sidebarCollapsed,
    connection,
    hotkeys,
    hotkeysLoading,
    hotkeyStatus,
    windowMode,
    layout,
    savedLayoutJson,
    overlayState,
    saveNotice,
    bootstrap,
    refreshConnection,
    probeHotkeys,
    checkWindowMode,
    saveLayout,
    revertUnsavedLayout,
    resetLayout,
    triggerOverlayPreview,
    hideOverlaysNow,
    relaunchAsAdmin,
  };
});
