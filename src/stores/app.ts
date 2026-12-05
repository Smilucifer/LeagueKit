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
  opacity: 0.86,
  ocrHotkey: "F8",
  toggleSideHotkey: "F6",
  augments: { x: 0.215, y: 0.165, w: 0.57, h: 0.096, enabled: true },
  death: { x: 0.369, y: 0.032, w: 0.262, h: 0.048, enabled: true },
  build: { x: 0.768, y: 0.18, w: 0.216, h: 0.42, enabled: true },
  players: { x: 0.768, y: 0.62, w: 0.216, h: 0.253, enabled: true },
  draft: { x: 0.04, y: 0.1, w: 0.92, h: 0.8, enabled: true },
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
    if (cfg) layout.value = cfg;
  }

  async function saveLayout() {
    const saved = await safeInvoke<OverlayLayoutConfig>("save_overlay_layout", {
      config: layout.value,
    });
    if (saved) {
      layout.value = saved;
      void probeHotkeys();
      saveNotice.value = "布局与热键配置已保存并立即生效";
      setTimeout(() => {
        saveNotice.value = null;
      }, 2600);
    }
  }

  async function resetLayout() {
    layout.value = structuredClone(DEFAULT_LAYOUT);
    await saveLayout();
  }

  async function triggerOverlayPreview(seconds = 8) {
    await safeInvoke("preview_overlays", { seconds, config: layout.value });
  }

  async function hideOverlaysNow() {
    await safeInvoke("hide_all_overlays");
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
    overlayState,
    saveNotice,
    bootstrap,
    refreshConnection,
    probeHotkeys,
    checkWindowMode,
    saveLayout,
    resetLayout,
    triggerOverlayPreview,
    hideOverlaysNow,
  };
});
