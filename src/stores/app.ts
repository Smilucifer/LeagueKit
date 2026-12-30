import { defineStore } from "pinia";
import { onScopeDispose, ref, watch } from "vue";
import pkg from "../../package.json";
import localChangelog from "@/data/changelog.json";
import { isTauriRuntime, safeInvoke, safeListen } from "@/lib/tauri";
import type {
  ChangelogEntry,
  ConnectionSnapshot,
  HotkeyBindStatus,
  OcrEngineStatus,
  OverlayLayoutConfig,
  OverlayLayoutSnapshot,
  OverlayStateEvent,
  TacticalRuleGroupMeta,
  UpdateCheckResult,
  UpdateProgressEvent,
  WindowModeCheck,
} from "@/types/ipc";

export type MainTab = "match-history" | "ongoing-game" | "hex-data" | "settings";

export const FALLBACK_TACTICAL_RULE_CATALOG: TacticalRuleGroupMeta[] = [
  {
    id: "destiny_weapon",
    category: "首件",
    title: "命运之武器 → 6定位首件必锁",
    detail: "首件传说装永久绑定不可售出，按当前定位/敌方护盾自动锁定最优首件并顶进买装目标",
    gateBadge: "6定位动态",
    ruleCount: 1,
  },
  {
    id: "mech_armor_crash",
    category: "机制",
    title: "装甲冲击 → 多锁子甲开局",
    detail: "1~2 轮早抓先连买 2~3 件锁子甲 (800G) 拉满护甲收益，第 3 轮后自动降级防后期陷阱",
    gateBadge: "1~2轮门控",
    ruleCount: 1,
  },
  {
    id: "mech_onhit_terminus",
    category: "机制",
    title: "攻击附法伤 / 飞弹 → 推荐界弓",
    detail: "抓到暴击飞弹/点亮他们/注魔/嗡嗡怪兽等强化时推荐界弓 (3000G)；已加定位门控，纯 AP 丢子/软辅/坦克不误推",
    gateBadge: "定位门控",
    ruleCount: 1,
  },
  {
    id: "upgrade_items",
    category: "升级",
    title: "升级必出 · 无尽 / 风暴狂涌 / 中娅 / 耀光等",
    detail: "覆盖风暴狂涌、无尽、死舞、收集者、中娅、耀光、献祭、贪欲、焚天、花晓之剑共 10 项升级强化，买齐前置顶提示",
    gateBadge: "进度追踪",
    ruleCount: 10,
  },
  {
    id: "quest_mechanics",
    category: "任务",
    title: "任务必合 · 沃格勒特帽 / 艾卡西亚 / 终极九头蛇 / 尊我为王等",
    detail: "按双件/三件齐备实时追踪合成进度（0/2→2/2），覆盖金铲铲留空位与尊我为王传送门机制",
    gateBadge: "多件追踪",
    ruleCount: 5,
  },
  {
    id: "stat_conversions",
    category: "反转",
    title: "属性反转 · 物理转魔法 / 魔法转物理 / 大腕 / 尤里卡等",
    detail: "锁定真实输出画像并反向推荐高倍率转化核心装（含攻速转急速/暴伤、法力转法强、生命转穿甲、攻击转攻速）",
    gateBadge: "画像锁定",
    ruleCount: 8,
  },
  {
    id: "augment_synergies",
    category: "联动",
    title: "通用协同 · 珠光暴击 / 歌利亚叠血 / 灼烧 / 双刀流 / 治盾 / 移速",
    detail: "自动识别强化词条家族，按当前输出画像匹配暴击、心之钢、灼烧、攻速特效、治盾或移速装",
    gateBadge: "自动联动",
    ruleCount: 6,
  },
  {
    id: "enemy_counters",
    category: "对抗",
    title: "实时对抗 · 敌方叠抗 / 高回复 / 多护盾 / 暴击与强控",
    detail: "根据敌方实时已出装备与阵容构成，自动提示百分比穿甲、重伤、巨蛇之牙、兰顿/魔抗/韧性装",
    gateBadge: "实时审计",
    ruleCount: 4,
  },
];

export const DEFAULT_LAYOUT: OverlayLayoutConfig = {
  layoutSchemaVersion: 6,
  opacity: 0.94,
  ocrHotkey: "",
  toggleSideHotkey: "F6",
  autoDetectAugments: true,
  draftRatingSource: "highElo",
  buildDock: "right",
  disabledTacticalRuleGroups: [],
  augments: { x: 0.205, y: 0.048, w: 0.59, h: 0.134, enabled: true },
  death: { x: 0.369, y: 0.032, w: 0.262, h: 0.048, enabled: true },
  build: { x: 0.796, y: 0.145, w: 0.194, h: 0.425, enabled: true },
  players: { x: 0.012, y: 0.045, w: 0.195, h: 0.275, enabled: false },
  draft: { x: 0.0, y: 0.0, w: 1.0, h: 1.0, enabled: true },
};

// A binding may arrive in a layout reply, a broadcast or a diagnostics query.
// Older runtimes omit the revision, so also invalidate in-flight reads locally.
export function useHotkeyStatus() {
  const hotkeyStatus = ref<HotkeyBindStatus | null>(null);
  let readVersion = 0;
  function accept(status: HotkeyBindStatus) {
    const current = hotkeyStatus.value?.revision;
    if (current != null && (status.revision == null || status.revision < current)) return;
    readVersion++;
    hotkeyStatus.value = status;
  }
  async function refresh(refreshPermissions = true) {
    const version = ++readVersion;
    const status = await safeInvoke<HotkeyBindStatus>("get_hotkey_status", { refreshPermissions });
    if (status && (status.revision != null || version === readVersion)) accept(status);
    return hotkeyStatus.value;
  }
  return { hotkeyStatus, accept, refresh };
}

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
  const refreshingConnection = ref(false);

  const { hotkeyStatus, accept: applyHotkeyStatus, refresh: queryHotkeyStatus } = useHotkeyStatus();
  const ocrEngineStatus = ref<OcrEngineStatus | null>(null);
  const tacticalRuleCatalog = ref<TacticalRuleGroupMeta[]>(FALLBACK_TACTICAL_RULE_CATALOG);
  const updateInfo = ref<UpdateCheckResult | null>(null);
  const updateChecking = ref(false);
  const updateInstalling = ref(false);
  const updateProgress = ref<UpdateProgressEvent | null>(null);
  const updateModalOpen = ref(false);
  const changelog = ref<ChangelogEntry[]>(localChangelog as ChangelogEntry[]);
  const windowMode = ref<WindowModeCheck | null>(null);
  function cloneLayout(src: OverlayLayoutConfig): OverlayLayoutConfig {
    return JSON.parse(JSON.stringify(src)) as OverlayLayoutConfig;
  }

  const layout = ref<OverlayLayoutConfig>(cloneLayout(DEFAULT_LAYOUT));
  let confirmedLayout = cloneLayout(DEFAULT_LAYOUT);
  let layoutRevision = 0;
  const savedLayoutRevision = ref(0);
  let pendingWrite: Promise<boolean> | null = null;
  // Include direct edits from the opacity slider, even before its debounce expires.
  watch(layout, () => { layoutRevision++; }, { deep: true, flush: "sync" });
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
  const saveNoticeKind = ref<"success" | "error">("success");

  let initialized = false;
  let bootstrapDone = false;
  let mainMounted = false;
  let frontendReadySent = false;

  // Only the main window watches the process lifecycle. LCU and overlay events
  // often arrive together, so coalesce them into one permission check.
  let permissionTimer: ReturnType<typeof setTimeout> | null = null;
  let permissionQuery: ReturnType<typeof queryHotkeyStatus> | null = null;
  let recheckPermissions = false;
  function refreshHotkeyStatus() {
    if (permissionQuery) return permissionQuery;
    if (permissionTimer !== null) clearTimeout(permissionTimer);
    permissionTimer = null;
    permissionQuery = queryHotkeyStatus().finally(() => {
      permissionQuery = null;
      if (recheckPermissions) {
        recheckPermissions = false;
        schedulePermissionCheck();
      }
    });
    return permissionQuery;
  }
  function schedulePermissionCheck() {
    if (!inTauri.value || permissionTimer !== null) return;
    if (permissionQuery) {
      recheckPermissions = true;
      return;
    }
    permissionTimer = setTimeout(() => {
      permissionTimer = null;
      void refreshHotkeyStatus().catch((e) => {
        console.warn("[app] Permission refresh failed", e);
      });
    }, 350);
  }
  onScopeDispose(() => {
    recheckPermissions = false;
    if (permissionTimer !== null) clearTimeout(permissionTimer);
  });

  function applyConnectionSnapshot(snap: ConnectionSnapshot | null | undefined, checkPermission = true): boolean {
    if (!snap) return false;
    if (snap.updatedAtMs < connection.value.updatedAtMs) return false;
    const previous = connection.value;
    if (checkPermission && (snap.connected !== previous.connected ||
        (snap.connected && snap.port !== previous.port) ||
        (snap.phase === "InProgress") !== (previous.phase === "InProgress"))) {
      schedulePermissionCheck();
    }
    connection.value = snap;
    return true;
  }

  async function maybeEmitFrontendReady() {
    if (frontendReadySent || !bootstrapDone || !mainMounted) return;
    frontendReadySent = true;
    try {
      await safeInvoke("frontend_ready");
    } catch (e) {
      console.warn("[app] frontend_ready invoke failed:", e);
    }
  }

  function markMainMounted() {
    mainMounted = true;
    void maybeEmitFrontendReady();
  }

  async function refreshConnection(force = false) {
    if (force) {
      if (!inTauri.value) {
        flashNotice("浏览器预览模式无法连接本地客户端", 2600, "error");
        return;
      }
      if (refreshingConnection.value) return;
      refreshingConnection.value = true;
      try {
        const snap = await safeInvoke<ConnectionSnapshot>("get_connection_snapshot", { force: true });
        applyConnectionSnapshot(snap);
        if (!snap) {
          flashNotice("刷新失败：未获取到连接快照", 3000, "error");
        } else {
          const current = connection.value;
          if (!current.connected) {
            flashNotice("未检测到运行中的英雄联盟客户端", 2600, "error");
          } else if (!current.summoner) {
            flashNotice("已连接客户端，等待召唤师资料就绪…", 2400, "success");
          } else {
            flashNotice("客户端状态已同步", 1800, "success");
          }
        }
      } catch (e) {
        flashNotice(`刷新客户端状态失败：${String(e)}`, 3500, "error");
      } finally {
        refreshingConnection.value = false;
      }
      return;
    }
    try {
      const snap = await safeInvoke<ConnectionSnapshot>("get_connection_snapshot", { force: false });
      // The initial snapshot and the startup permission check run together.
      applyConnectionSnapshot(snap, bootstrapDone);
    } catch (e) {
      console.warn("[app] refreshConnection failed:", e);
    }
  }

  async function checkWindowMode() {
    const res = await safeInvoke<WindowModeCheck>("check_game_window_mode");
    if (res) windowMode.value = res;
  }

  async function refreshOcrEngineStatus(retryMissing = false) {
    const res = await safeInvoke<OcrEngineStatus>("get_ocr_engine_status", { retryMissing });
    if (res) ocrEngineStatus.value = res;
  }

  async function loadTacticalRuleCatalog() {
    const list = await safeInvoke<TacticalRuleGroupMeta[]>("get_tactical_rule_catalog");
    if (list && list.length > 0) {
      tacticalRuleCatalog.value = list;
    }
  }

  function confirmLayout({ hotkeyStatus, layoutRevision: _, ...cfg }: OverlayLayoutSnapshot) {
    confirmedLayout = { ...DEFAULT_LAYOUT, ...cfg };
    if (hotkeyStatus) applyHotkeyStatus(hotkeyStatus);
  }

  async function loadLayout() {
    const cfg = await safeInvoke<OverlayLayoutSnapshot>("get_overlay_layout");
    if (cfg && layoutRevision === 0) {
      confirmLayout(cfg);
      layout.value = cloneLayout(confirmedLayout);
    }
  }

  let noticeTimer: ReturnType<typeof setTimeout> | null = null;
  onScopeDispose(() => {
    if (noticeTimer) clearTimeout(noticeTimer);
  });
  function flashNotice(msg: string, ms = 2600, kind: "success" | "error" = "success") {
    saveNotice.value = msg;
    saveNoticeKind.value = kind;
    if (noticeTimer) clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => {
      saveNotice.value = null;
      saveNoticeKind.value = "success";
      noticeTimer = null;
    }, ms);
  }

  function saveLayout(
    changes: Partial<OverlayLayoutConfig> = {},
    noticeText = "已自动保存并同步浮层"
  ): Promise<boolean> {
    // Show edits immediately and snapshot the complete draft for this write.
    layout.value = { ...layout.value, ...changes };
    const config = cloneLayout(layout.value);
    const revision = layoutRevision;
    const persist = async () => {
      try {
        const saved: OverlayLayoutSnapshot | null = inTauri.value
          ? await safeInvoke<OverlayLayoutSnapshot>("save_overlay_layout", { config })
          : config;
        if (!saved) throw new Error("未能写入本地配置");
        confirmLayout(saved);
        savedLayoutRevision.value = revision;
        if (revision === layoutRevision) {
          layout.value = cloneLayout(confirmedLayout);
          if (saved.hotkeyStatus?.pending &&
              (changes.ocrHotkey != null || changes.toggleSideHotkey != null)) {
            // The settings view shows an explicit pending state until the
            // native result arrives. Do not leave a green hotkey toast here.
            saveNotice.value = null;
          } else {
            flashNotice(noticeText, 2200, "success");
          }
        }
        return true;
      } catch (e) {
        if (revision === layoutRevision) {
          layout.value = cloneLayout(confirmedLayout);
          flashNotice(`保存失败：${String(e)}`, 4500, "error");
        }
        return false;
      }
    };
    const write = pendingWrite ? pendingWrite.then(persist) : persist();
    pendingWrite = write;
    return write.finally(() => {
      if (pendingWrite === write) pendingWrite = null;
    });
  }

  async function resetLayout(): Promise<boolean> {
    return saveLayout(cloneLayout(DEFAULT_LAYOUT));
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
      flashNotice(`提权重启失败：${String(e)}`, 4000, "error");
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
            flashNotice(`检查更新失败：${res.error}`, 4000, "error");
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
      flashNotice(`更新失败：${msg}`, 5000, "error");
      return false;
    } finally {
      updateInstalling.value = false;
    }
  }

  function mergeChangelogEntries(
    local: ChangelogEntry[],
    remote: ChangelogEntry[]
  ): ChangelogEntry[] {
    const remoteVersions = new Set(remote.map((item) => item.version));
    const localOnly = local.filter((item) => !remoteVersions.has(item.version));
    return [...localOnly, ...remote];
  }

  async function openUpdateModal() {
    updateModalOpen.value = true;
    const remote = await safeInvoke<ChangelogEntry[] | null>("get_remote_changelog");
    if (remote && remote.length > 0) {
      changelog.value = mergeChangelogEntries(localChangelog as ChangelogEntry[], remote);
    }
  }

  async function bootstrap() {
    if (initialized) return;
    initialized = true;

    try {
      await Promise.allSettled([
        safeListen<ConnectionSnapshot>("lcu:state", (payload) => {
          applyConnectionSnapshot(payload);
        }),
        safeListen<OverlayStateEvent>("overlay:state", (payload) => {
          if (!!payload.gameWindowFound !== !!overlayState.value.gameWindowFound) {
            schedulePermissionCheck();
          }
          overlayState.value = payload;
        }),
        safeListen<HotkeyBindStatus>("hotkeys:status", applyHotkeyStatus),
        safeListen<OcrEngineStatus>("ocr:engine-status", (payload) => {
          ocrEngineStatus.value = payload;
        }),
        safeListen<UpdateCheckResult>("updater:available", (payload) => {
          updateInfo.value = payload;
          void safeInvoke<ChangelogEntry[] | null>("get_remote_changelog")
            .then((remote) => {
              if (remote && remote.length > 0) {
                changelog.value = mergeChangelogEntries(localChangelog as ChangelogEntry[], remote);
              }
            })
            .catch((e) => {
              console.warn("[app] get_remote_changelog failed:", e);
            });
        }),
        safeListen<UpdateProgressEvent>("updater:progress", (payload) => {
          updateProgress.value = payload;
        }),
        safeListen<WindowModeCheck>("window-mode:update", (payload) => {
          windowMode.value = payload;
        }),
      ]);

      await Promise.allSettled([
        refreshConnection(),
        loadLayout(),
        loadTacticalRuleCatalog(),
        refreshHotkeyStatus(),
        checkWindowMode(),
        refreshOcrEngineStatus(),
      ]);
    } finally {
      bootstrapDone = true;
      await maybeEmitFrontendReady();
    }
  }

  return {
    inTauri,
    appVersion,
    activeTab,
    sidebarCollapsed,
    connection,
    refreshingConnection,
    hotkeyStatus,
    savedLayoutRevision,
    ocrEngineStatus,
    tacticalRuleCatalog,
    updateInfo,
    updateChecking,
    updateInstalling,
    updateProgress,
    updateModalOpen,
    changelog,
    windowMode,
    layout,
    overlayState,
    saveNotice,
    saveNoticeKind,
    flashNotice,
    bootstrap,
    markMainMounted,
    refreshConnection,
    refreshHotkeyStatus,
    checkWindowMode,
    refreshOcrEngineStatus,
    checkForUpdates,
    openUpdateModal,
    installUpdate,
    saveLayout,
    resetLayout,
    triggerOverlayPreview,
    hideOverlaysNow,
    relaunchAsAdmin,
  };
});
