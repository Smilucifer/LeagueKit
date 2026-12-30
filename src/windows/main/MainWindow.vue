<script setup lang="ts">
import { computed, onErrorCaptured, onMounted, ref, shallowRef, watch } from "vue";
import {
  Activity,
  Users,
  SlidersHorizontal,
  PanelLeft,
  RefreshCw,
  ShieldAlert,
  Search,
  Sparkles,
  Download,
  X,
} from "lucide-vue-next";
import {
  closeMainWindow,
  minimizeMainWindow,
  toggleMaximizeMainWindow,
} from "@/lib/tauri";
import { useWindowGestures } from "@/composables/useWindowGestures";
import { useAppStore, type MainTab } from "@/stores/app";
import { useMatchesStore } from "@/stores/matches";
import { useLiveStore } from "@/stores/live";
import { formatGameflowPhase } from "@/lib/scoreTheme";
import SideHotkeyHint from "@/components/SideHotkeyHint.vue";
import MatchHistoryView from "./MatchHistoryView.vue";
import OngoingGameView from "./OngoingGameView.vue";
import HexDataView from "./HexDataView.vue";
import SettingsView from "./SettingsView.vue";
import UpdateModal from "@/components/UpdateModal.vue";
// A cancelled and immediately retried Vite import can skip in-flight CSS dependencies.
import "@/styles/annualReport.css";

const AnnualReportModal = shallowRef<typeof import("@/components/AnnualReportModal.vue").default>();

const store = useAppStore();
const matchesStore = useMatchesStore();
const liveStore = useLiveStore();
const searchInput = ref("");
const reportTarget = shallowRef<{ puuid: string; gameName: string; tagLine: string; year: number } | null>(null);
const modalTitle = computed(() => {
  if (store.updateModalOpen) return "版本与更新";
  return reportTarget.value ? "年度报告" : "";
});

function openAnnualReport(year: number) {
  const player = matchesStore.activeTab;
  if (player?.puuid) {
    reportTarget.value = { puuid: player.puuid, gameName: player.gameName || "", tagLine: player.tagLine || "", year };
  }
}

// Keep a cancellable shell until the lazy chunk has actually arrived.
watch([reportTarget, AnnualReportModal], ([target, component], _, cleanup) => {
  if (!target || component) return;
  function cancelOnEscape(event: KeyboardEvent) {
    if (event.key === "Escape") reportTarget.value = null;
  }
  function fail() {
    if (reportTarget.value !== target) return;
    reportTarget.value = null;
    store.flashNotice("年度报告加载失败，请重试", 4000, "error");
  }
  const timer = window.setTimeout(fail, 12000);
  window.addEventListener("keydown", cancelOnEscape);
  cleanup(() => {
    window.clearTimeout(timer);
    window.removeEventListener("keydown", cancelOnEscape);
  });
  void import("@/components/AnnualReportModal.vue").then((module) => {
    if (reportTarget.value === target) AnnualReportModal.value = module.default;
  }, fail);
});

const tabStrip = ref<HTMLElement | null>(null);

function revealActiveTab() {
  const list = tabStrip.value;
  const tab = list?.querySelector<HTMLElement>('[aria-current="true"]');
  if (!list || !tab || !list.clientWidth) return;
  const bounds = list.getBoundingClientRect();
  const item = tab.getBoundingClientRect();
  if (item.right > bounds.right - 2) list.scrollLeft += item.right - bounds.right + 3;
  else if (item.left < bounds.left + 2) list.scrollLeft += item.left - bounds.left - 3;
}

watch([tabStrip, () => matchesStore.activePuuid, () => matchesStore.tabs.length, modalTitle],
  ([list], _, cleanup) => {
    if (!list) return;
    revealActiveTab();
    const observer = new ResizeObserver(revealActiveTab);
    observer.observe(list);
    // Names can be hydrated after selection, shifting a later tab without resizing it.
    for (const tab of Array.from(list.children)) observer.observe(tab);
    cleanup(() => observer.disconnect());
  }, { flush: "post" });

const navItems: { id: MainTab; label: string }[] = [
  { id: "match-history", label: "战绩" },
  { id: "ongoing-game", label: "本局" },
  { id: "hex-data", label: "海克斯" },
  { id: "settings", label: "设置" },
];

const connectionDetails = computed(() => {
  const { connected, summoner, transport, sgpReady, sgpRegion, source } = store.connection;
  if (!connected) return phaseLabel.value;
  return [phaseLabel.value, summoner?.gameName, sgpRegion, source, transport, sgpReady ? "SGP" : "LCU"]
    .filter(Boolean).join(" · ");
});

const sideLabel = computed(() => {
  const { phase } = store.connection;
  const { players, build, draft } = store.layout;
  const inGame = players.enabled || build.enabled;
  const action = store.overlayState.sideOverlaysVisible ? "显隐" : "恢复";
  if (phase === "ChampSelect") return draft.enabled ? action + "选人提示" : "";
  if (phase === "InProgress") return inGame ? action + "局内侧栏" : "";
  if (!draft.enabled && !inGame) return "";
  return draft.enabled && inGame ? "选人及局内侧栏" : draft.enabled ? "选人提示" : "局内侧栏";
});

const activeTitle = computed(() => {
  return navItems.find((i) => i.id === store.activeTab)?.label ?? "LeagueKit";
});

const phaseLabel = computed(() => formatGameflowPhase(store.connection.phase));

watch(
  () => store.connection.summoner,
  (summoner) => {
    if (summoner && summoner.puuid) {
      matchesStore.ensureSelfTab(summoner);
    }
  },
  { immediate: true }
);

onMounted(() => {
  store.markMainMounted();
});

const viewError = ref<string | null>(null);

onErrorCaptured((err) => {
  reportTarget.value = null;
  viewError.value = err instanceof Error ? `${err.name}: ${err.message}` : String(err);
  return false;
});

watch(searchInput, () => {
  if (matchesStore.searchError) {
    matchesStore.searchError = null;
  }
});

function selectTab(tab: MainTab) {
  viewError.value = null;
  matchesStore.searchError = null;
  store.activeTab = tab;
}

function reportWindowError(error: unknown) {
  console.error("[window] Control failed", error);
  store.flashNotice("窗口操作失败，请重试或使用托盘菜单", 4000, "error");
}

function runWindowAction(action: () => Promise<void>) {
  void action().catch(reportWindowError);
}

const { prepareDrag, onTitleDoubleClick, cancelGesture } = useWindowGestures(reportWindowError);
watch([modalTitle, AnnualReportModal], cancelGesture, { flush: "sync" });

async function onSearchSubmit() {
  const ok = await matchesStore.searchAndOpen(searchInput.value);
  if (ok) {
    searchInput.value = "";
    store.activeTab = "match-history";
  } else if (matchesStore.searchError) {
    store.flashNotice(matchesStore.searchError, 4000, "error");
  }
}
</script>

<template>
  <div
    @pointerdown="prepareDrag"
    @dblclick="onTitleDoubleClick"
    class="obsidian-bg mac-shell grid h-screen w-screen overflow-hidden"
    :style="{
      gridTemplateColumns: store.sidebarCollapsed ? '68px minmax(0,1fr)' : '178px minmax(0,1fr)',
    }"
  >
    <!-- Obsidian Gilded Navigation Sidebar -->
    <aside class="mac-sidebar flex flex-col bg-[#0e0c0a] border-r border-[#9a7b42]/30">
      <div
        data-window-drag="deep"
        class="flex h-[46px] shrink-0 items-center"
        :class="store.sidebarCollapsed ? 'justify-center px-2' : 'justify-between gap-1.5 px-2.5'"
      >
        <div class="flex min-w-0 items-center gap-2">
          <svg viewBox="0 0 36 36" class="h-7 w-7 shrink-0">
            <polygon
              points="18,2 32,10 32,26 18,34 4,26 4,10"
              fill="#191613"
              stroke="#d8b46a"
              stroke-width="1.5"
            />
            <polygon
              points="18,6 28,12 28,24 18,30 8,24 8,12"
              fill="none"
              stroke="#f0d9a0"
              stroke-width="1"
              stroke-opacity="0.45"
            />
            <path d="M18 10 L23 18 L18 26 L13 18 Z" fill="#d8b46a" />
            <circle cx="18" cy="18" r="2.2" fill="#0b0a09" />
          </svg>
          <div v-if="!store.sidebarCollapsed" class="flex min-w-0 flex-col leading-none">
            <span class="font-display truncate text-[13.5px] font-bold tracking-wider text-[#f5efe6]">
              LEAGUEKIT
            </span>
            <button
              :disabled="!!modalTitle"
              type="button"
              title="查看更新日志与版本记录"
              class="font-tech mt-0.5 w-fit cursor-pointer text-left text-[12px] font-bold text-[#d8b46a] transition-colors hover:text-[#f0d9a0]"
              @click="store.openUpdateModal"
            >
              v{{ store.appVersion }}
            </button>
          </div>
        </div>

        <button
          v-if="!store.sidebarCollapsed"
          :disabled="!!modalTitle"
          type="button"
          title="收起导航"
          aria-label="收起导航"
          class="chamfer-sm grid h-6 w-6 shrink-0 cursor-pointer place-items-center text-[#a99e8e] transition-colors hover:bg-[#191613] hover:text-[#f0d9a0]"
          @click="store.sidebarCollapsed = true"
        >
          <PanelLeft class="h-3.5 w-3.5" />
        </button>
      </div>

      <div v-if="store.sidebarCollapsed" :inert="!!modalTitle" class="flex justify-center pb-2 pt-1">
        <button
          type="button"
          title="展开导航"
          aria-label="展开导航"
          class="chamfer-sm grid h-7 w-7 cursor-pointer place-items-center text-[#a99e8e] transition-colors hover:bg-[#191613] hover:text-[#f0d9a0]"
          @click="store.sidebarCollapsed = false"
        >
          <PanelLeft class="h-4 w-4" />
        </button>
      </div>

      <nav :inert="!!modalTitle" class="mt-2.5 flex flex-col gap-1.5 px-2.5">
        <button
          v-for="item in navItems"
          :key="item.id"
          type="button"
          :aria-current="store.activeTab === item.id ? 'page' : undefined"
          :aria-label="item.label"
          class="group chamfer-sm flex h-[40px] cursor-pointer items-center whitespace-nowrap text-[14px] transition-colors duration-150"
          :class="[
            store.sidebarCollapsed ? 'justify-center px-0' : 'justify-between gap-2 px-2.5',
            store.activeTab === item.id
              ? 'border border-[#d8b46a]/60 bg-[#241d13] font-semibold text-[#f0d9a0]'
              : 'border border-transparent font-medium text-[#a99e8e] hover:bg-[#191613] hover:text-[#f5efe6]',
          ]"
          :title="item.id === 'ongoing-game' && liveStore.pendingAugmentLabel
            ? '本局 · 质变' + liveStore.pendingAugmentLabel : item.label"
          @click="selectTab(item.id)"
        >
          <span class="flex min-w-0 items-center gap-2 whitespace-nowrap">
            <Activity
              v-if="item.id === 'match-history'"
              class="h-4 w-4 shrink-0 transition-colors"
              :class="store.activeTab === item.id ? 'text-[#d8b46a]' : 'text-[#a99e8e] group-hover:text-[#f5efe6]'"
            />
            <Users
              v-else-if="item.id === 'ongoing-game'"
              class="h-4 w-4 shrink-0 transition-colors"
              :class="store.activeTab === item.id ? 'text-[#d8b46a]' : 'text-[#a99e8e] group-hover:text-[#f5efe6]'"
            />
            <Sparkles
              v-else-if="item.id === 'hex-data'"
              class="h-4 w-4 shrink-0 transition-colors"
              :class="store.activeTab === item.id ? 'text-[#d8b46a]' : 'text-[#a99e8e] group-hover:text-[#f5efe6]'"
            />
            <SlidersHorizontal
              v-else
              class="h-4 w-4 shrink-0 transition-colors"
              :class="store.activeTab === item.id ? 'text-[#d8b46a]' : 'text-[#a99e8e] group-hover:text-[#f5efe6]'"
            />
            <span v-if="!store.sidebarCollapsed" class="whitespace-nowrap">{{ item.label }}</span>
          </span>

          <span
            v-if="item.id === 'ongoing-game' && liveStore.pendingAugmentLabel"
            class="shrink-0 rounded bg-[#352043] px-1.5 py-0.5 text-[12px] font-medium text-[#e9d5ff]"
            :class="{ '!size-2 !p-0 !bg-[#d8b4fe]': store.sidebarCollapsed }"
          >{{ store.sidebarCollapsed ? "" : liveStore.pendingAugmentLabel }}</span>
          <span
            v-else-if="!store.sidebarCollapsed && store.activeTab === item.id"
            class="h-1.5 w-1.5 shrink-0 rotate-45 bg-[#f0d9a0]"
          />
        </button>
      </nav>

      <div class="flex-1" />

      <!-- Bottom Live LCU Status Card -->
      <div class="p-2.5">
        <div
          v-if="store.sidebarCollapsed"
          class="chamfer-sm flex items-center justify-center border border-[#9a7b42]/30 bg-[#13110f] p-2.5"
          :title="connectionDetails"
        >
          <span
            class="h-2.5 w-2.5 shrink-0 rounded-full"
            :class="
              store.connection.connected
                ? 'bg-[#7aa2f7]'
                : 'bg-[#a99e8e]/50'
            "
          />
        </div>

        <div
          v-else
          class="chamfer-sm flex flex-col gap-1.5 border border-[#9a7b42]/30 bg-[#13110f] p-2.5"
          :title="connectionDetails"
        >
          <div class="flex items-center justify-between gap-1.5">
            <div class="flex min-w-0 items-center gap-1.5">
              <span
                class="h-2 w-2 shrink-0 rounded-full"
                :class="
                  store.connection.connected
                    ? 'bg-[#7aa2f7]'
                    : 'bg-[#a99e8e]/50'
                "
              />
              <span class="truncate text-[12px] font-medium text-[#f5efe6]">{{ phaseLabel }}</span>
            </div>
          </div>
          <div
            class="flex items-center justify-between gap-1.5 border-t border-[#9a7b42]/20 pt-1 text-[12px] text-[#a99e8e]"
          >
            <span class="truncate">
              {{
                store.connection.summoner
                  ? store.connection.summoner.gameName
                  : store.connection.connected
                    ? "正在同步召唤师…"
                    : "等待客户端"
              }}
            </span>
          </div>
        </div>
      </div>
    </aside>

    <!-- Main Right Canvas with Obsidian Gilded Utility Header -->
    <div class="flex min-w-0 flex-col overflow-hidden">
      <header
        data-window-drag="deep"
        class="mac-titlebar flex h-[46px] shrink-0 items-center justify-between gap-3 border-b border-[#9a7b42]/30 bg-[#0e0c0a] pl-5 pr-0"
      >
        <!-- Left: Multi-Player Tab Strip (on Match History) or View Title -->
        <span v-if="modalTitle" class="flex-1 text-[14px] font-semibold text-[#f0d9a0]">{{ modalTitle }}</span>
        <div v-show="!modalTitle" class="titlebar-left flex min-w-0 flex-1 items-center gap-2.5 overflow-hidden">
          <template v-if="store.activeTab === 'match-history' && matchesStore.tabs.length > 0">
            <div
              ref="tabStrip"
              data-window-drag="false"
              class="flex min-w-0 max-w-[540px] items-center gap-0.5 overflow-x-auto border border-[#9a7b42]/35 bg-[#13110f] p-0.5"
            >
              <div
                v-for="tab in matchesStore.tabs"
                :key="tab.puuid"
                :aria-current="matchesStore.activePuuid === tab.puuid ? 'true' : undefined"
                class="group chamfer-sm inline-flex min-w-0 max-w-full h-[26px] shrink-0 items-center whitespace-nowrap text-[12px] transition-colors"
                :class="
                  matchesStore.activePuuid === tab.puuid
                    ? 'border border-[#d8b46a]/55 bg-[#241d13] font-semibold text-[#f0d9a0]'
                    : 'border border-transparent font-medium text-[#a99e8e] hover:bg-[#191613] hover:text-[#f5efe6]'
                "
              >
                <button
                  type="button"
                  :title="tab.tagLine ? tab.gameName + '#' + tab.tagLine : tab.gameName"
                  class="inline-flex min-w-0 h-full cursor-pointer items-center gap-1.5 whitespace-nowrap pl-2.5"
                  :class="tab.isSelf ? 'pr-2.5' : 'pr-1'"
                  @click="matchesStore.selectPlayerTab(tab.puuid)"
                >
                  <span
                    v-if="tab.isSelf"
                    class="h-1.5 w-1.5 shrink-0 rounded-full bg-[#d8b46a]"
                    title="当前登录账号"
                  />
                  <span class="max-w-[110px] truncate">{{ tab.gameName || tab.puuid.slice(0, 8) }}</span>
                  <span v-if="tab.tagLine" class="player-tag font-tech text-[12px] text-[#a99e8e]">#{{ tab.tagLine }}</span>
                </button>
                <button
                  v-if="!tab.isSelf"
                  type="button"
                  aria-label="关闭标签"
                  title="关闭标签"
                  class="mr-1 grid h-4 w-4 shrink-0 cursor-pointer place-items-center text-[#a99e8e] transition-colors hover:bg-[#221e19] hover:text-[#f5efe6]"
                  @click.stop="matchesStore.closePlayerTab(tab.puuid)"
                >
                  <X class="h-2.5 w-2.5" />
                </button>
              </div>
            </div>
          </template>

          <template v-else>
            <span class="diamond-rivet" />
            <h1
              class="font-display whitespace-nowrap text-[13.5px] font-bold tracking-wide text-[#f5efe6]"
            >
              {{ activeTitle }}
            </h1>
            <span class="h-3.5 w-px bg-[#9a7b42]/35" />
            <span
              class="chamfer-sm inline-flex items-center gap-1.5 whitespace-nowrap border px-2.5 py-0.5 text-[12px] font-medium"
              :class="
                store.connection.connected
                  ? 'border-[#52e0a8]/35 bg-[#52e0a8]/10 text-[#52e0a8]'
                  : 'border-[#9a7b42]/30 bg-[#13110f] text-[#a99e8e]'
              "
            >
              <span
                class="h-1.5 w-1.5 rounded-full"
                :class="store.connection.connected ? 'bg-[#52e0a8]' : 'bg-[#a99e8e]/50'"
              />
              {{ phaseLabel }}
            </span>
          </template>

          <!-- Compact Chamfered Summoner Search Box -->
          <template v-if="store.activeTab === 'match-history' && (matchesStore.tabs.length > 0 || store.connection.connected)">
            <form
              data-window-drag="false"
              class="relative flex items-center"
              @submit.prevent="onSearchSubmit"
            >
              <Search class="pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-[#d8b46a]" />
              <input
                v-model="searchInput"
                type="text"
                placeholder="搜索玩家名#编号"
                :disabled="!store.connection.connected || matchesStore.searchLoading"
                class="chamfer-sm h-[30px] w-[184px] border border-[#9a7b42]/35 bg-[#13110f] pl-7 pr-2.5 text-[12px] text-[#f5efe6] placeholder-[#a99e8e] outline-none transition-all xl:focus:w-[220px] focus:border-[#d8b46a] focus:bg-[#191613] disabled:opacity-45"
              />
            </form>
          </template>
        </div>

        <!-- Right: Status Pills, Refresh, Update & Window Controls -->
        <!-- Keep a drag target even when tabs, search and status badges fill the titlebar. -->
        <div
          data-window-drag="deep"
          title="拖动窗口，双击最大化或还原"
          class="flex h-full w-[72px] shrink-0 items-center justify-center text-[#9a7b42]/65 hover:text-[#d8b46a]"
        >
          <svg width="24" height="8" aria-hidden="true" fill="currentColor">
            <path d="M2 1h2v2H2zm6 0h2v2H8zm6 0h2v2h-2zm6 0h2v2h-2zM2 5h2v2H2zm6 0h2v2H8zm6 0h2v2h-2zm6 0h2v2h-2z" />
          </svg>
        </div>
        <!-- Keep the buttons' no-drag rectangles stable when a dialog opens. -->
        <div :inert="!!modalTitle" data-window-drag="false"
          class="titlebar-tools flex min-w-0 shrink-0 items-center gap-1.5 overflow-hidden inert:opacity-50">
          <button
            v-if="store.inTauri && store.hotkeyStatus?.riotElevated && !store.hotkeyStatus?.selfElevated"
            type="button"
            class="cta-gold-surface chamfer-sm inline-flex h-7 cursor-pointer items-center gap-1 whitespace-nowrap border border-[#d8b46a]/70 px-2.5 text-[12px] font-semibold text-[#f0d9a0] transition-colors hover:border-[#f0d9a0]"
            aria-label="管理员重启解锁热键"
            title="检测到 WeGame / 英雄联盟以管理员权限运行；Windows UIPI 会拦截普通权限软件的局内全局热键，点击以管理员重启即可生效"
            @click="store.relaunchAsAdmin"
          >
            <ShieldAlert class="h-3.5 w-3.5 text-[#d8b46a]" />
            <span class="tool-label">管理员重启解锁热键</span>
          </button>

          <span
            v-if="store.windowMode && store.windowMode.found && !store.windowMode.overlayCompatible"
            class="chamfer-sm inline-flex items-center gap-1 whitespace-nowrap border border-[#d9778a]/50 bg-[#d9778a]/15 px-2 py-0.5 text-[12px] font-semibold text-[#fda4af]"
            title="游戏当前处于全屏独占模式，悬浮窗将不可见"
          >
            <ShieldAlert class="h-3 w-3 text-[#d9778a]" />
            <span class="tool-label">全屏独占</span>
          </span>

          <span
            v-if="!store.inTauri"
            class="chamfer-sm whitespace-nowrap border border-[#d8b46a]/35 bg-[#241d13] px-2 py-0.5 text-[12px] text-[#d8b46a]"
          >
            浏览器预览
          </span>

          <SideHotkeyHint
            v-if="sideLabel && store.hotkeyStatus?.sideBound"
            :combo="store.hotkeyStatus.sideCombo"
            :label="sideLabel"
            class="mr-2"
          />
          <button
            v-else-if="sideLabel && store.hotkeyStatus?.sideError"
            type="button"
            class="mr-2 cursor-pointer text-[12px] text-[#fdba74] hover:underline"
            @click="selectTab('settings')"
          >侧栏热键未生效</button>

          <button
            type="button"
            aria-label="刷新客户端状态"
            title="刷新客户端状态"
            :disabled="store.refreshingConnection"
            class="chamfer-sm inline-flex h-7 cursor-pointer items-center gap-1 whitespace-nowrap border border-[#9a7b42]/40 bg-[#191613] px-2.5 text-[12px] font-medium text-[#f5efe6] transition-colors hover:border-[#d8b46a]/65 hover:bg-[#241d13] hover:text-[#f0d9a0] active:scale-[0.98] disabled:cursor-wait disabled:opacity-60"
            @click="store.refreshConnection(true)"
          >
            <RefreshCw
              class="h-3 w-3 text-[#d8b46a]"
              :class="store.refreshingConnection ? 'animate-spin' : ''"
            />
            <span class="refresh-label">刷新连接</span>
          </button>

          <!-- Windows Standard Top-Right Window Controls (Update button immediately left of Minimize when available) -->
          <span class="ml-1 h-4 w-px bg-[#9a7b42]/30" />
          <button
            v-if="store.inTauri && store.updateInfo?.updateAvailable"
            type="button"
            class="gilded-frame-gold chamfer-sm inline-flex cursor-pointer transition-opacity hover:opacity-95"
            aria-label="查看新版本并更新"
            :title="`发现新版本 v${store.updateInfo.latestVersion}，点击查看更新记录并更新`"
            @click="store.openUpdateModal"
          >
            <span
              class="cta-gold-surface chamfer-sm flex h-[26px] items-center gap-1.5 whitespace-nowrap px-2.5 text-[12px] font-bold text-[#f0d9a0]"
            >
              <span class="tool-label h-1.5 w-1.5 shrink-0 rotate-45 bg-[#f0d9a0]" />
              <Download class="h-3.5 w-3.5 text-[#d8b46a]" />
              <span class="tool-label font-tech">
                {{
                  store.updateInstalling && store.updateProgress
                    ? `更新中 ${store.updateProgress.percent}%`
                    : `更新 v${store.updateInfo.latestVersion}`
                }}
              </span>
            </span>
          </button>
        </div>
        <div data-window-drag="false" class="flex h-[46px] shrink-0 items-stretch">
          <button
            type="button"
            title="最小化"
            aria-label="最小化"
            class="grid h-[46px] w-[46px] cursor-pointer place-items-center text-[#a99e8e] transition-colors hover:bg-[#191613] hover:text-[#f5efe6] active:bg-[#221e19]"
            @click="runWindowAction(minimizeMainWindow)"
          >
            <svg class="h-2.5 w-2.5" viewBox="0 0 10 10" fill="none">
              <path d="M1 5H9" stroke="currentColor" stroke-width="1.15" stroke-linecap="round" />
            </svg>
          </button>
          <button
            type="button"
            title="最大化 / 还原"
            aria-label="最大化 / 还原"
            class="grid h-[46px] w-[46px] cursor-pointer place-items-center text-[#a99e8e] transition-colors hover:bg-[#191613] hover:text-[#f5efe6] active:bg-[#221e19]"
            @click="runWindowAction(toggleMaximizeMainWindow)"
          >
            <svg class="h-2.5 w-2.5" viewBox="0 0 10 10" fill="none">
              <rect x="1.25" y="1.25" width="7.5" height="7.5" stroke="currentColor" stroke-width="1.1" />
            </svg>
          </button>
          <button
            type="button"
            title="隐藏到托盘"
            aria-label="隐藏到托盘"
            class="grid h-[46px] w-[46px] cursor-pointer place-items-center text-[#a99e8e] transition-colors hover:bg-[#d9778a]/30 hover:text-[#f5efe6] active:bg-[#d9778a]/55"
            @click="runWindowAction(closeMainWindow)"
          >
            <svg class="h-2.5 w-2.5" viewBox="0 0 10 10" fill="none">
              <path d="M1.5 1.5L8.5 8.5M8.5 1.5L1.5 8.5" stroke="currentColor" stroke-width="1.15" stroke-linecap="round" />
            </svg>
          </button>
        </div>
      </header>

      <!-- Scrollable View Canvas -->
      <main id="main-scroll-canvas" :inert="!!modalTitle" class="min-h-0 flex-1 overflow-y-auto px-5 py-3.5">
        <div
          v-if="viewError"
          class="gilded-frame-defeat chamfer-md mx-auto max-w-[640px]"
        >
          <div class="chamfer-md flex flex-col gap-3 bg-[#141111] p-5 text-[13px]">
            <div class="font-semibold text-[#fda4af]">当前视图渲染异常</div>
            <pre class="overflow-x-auto border border-[#9a7b42]/25 bg-[#0b0a09] p-3 text-[12px] text-[#f5efe6]">{{ viewError }}</pre>
            <div class="flex gap-2">
              <button
                type="button"
                class="chamfer-sm cursor-pointer border border-[#d8b46a]/50 bg-[#241d13] px-3 py-1.5 text-[12px] font-medium text-[#f0d9a0] transition-colors hover:border-[#f0d9a0] hover:bg-[#2a2112]"
                @click="viewError = null"
              >
                重试渲染
              </button>
            </div>
          </div>
        </div>
        <MatchHistoryView v-else-if="store.activeTab === 'match-history'" @open-annual-report="openAnnualReport" />
        <OngoingGameView v-else-if="store.activeTab === 'ongoing-game'" />
        <HexDataView v-else-if="store.activeTab === 'hex-data'" />
        <SettingsView v-else />
      </main>
    </div>

    <!-- Global Obsidian Gilded Floating Notice Toast -->
    <div
      v-if="store.saveNotice"
      role="status"
      aria-live="polite"
      class="chamfer-sm pointer-events-none fixed bottom-4 right-4 z-[130] flex max-w-md items-center gap-2 border bg-[#191613] px-3.5 py-2 text-[12px] font-semibold shadow-lg"
      :class="
        store.saveNoticeKind === 'error'
          ? 'border-[#d9778a] text-[#fda4af]'
          : 'border-[#d8b46a] text-[#d8b46a]'
      "
    >
      <span
        class="h-1.5 w-1.5 shrink-0 rotate-45"
        :class="store.saveNoticeKind === 'error' ? 'bg-[#d9778a]' : 'bg-[#d8b46a]'"
        aria-hidden="true"
      />
      <span>{{ store.saveNotice }}</span>
    </div>

    <AnnualReportModal
      v-if="reportTarget && AnnualReportModal"
      v-bind="reportTarget"
      @close="reportTarget = null"
    />
    <div v-else-if="reportTarget" role="dialog" aria-label="正在加载年度报告" aria-modal="true"
      class="fixed inset-x-0 bottom-0 top-[46px] z-50 flex items-center justify-center gap-4 bg-[#0b0a09]/90 text-[14px] text-[#f5efe6]">
      <span role="status">正在加载年度报告…</span>
      <button type="button" class="cursor-pointer border border-[#9a7b42] px-3 py-1 text-[#f0d9a0]"
        @click="reportTarget = null">取消加载</button>
    </div>
    <UpdateModal />
  </div>
</template>

<style scoped>
.mac-titlebar {
  container: titlebar / inline-size;
}

.titlebar-left {
  container: titlebar-left / inline-size;
}

@container titlebar-left (max-width: 385px) {
  .player-tag { display: none; }
}

/* Leave room for a visible player tab, search, drag handle and all three controls. */
.titlebar-tools {
  max-width: calc(100% - 520px);
}

@media (min-width: 1280px) {
  /* Account for the extra 36px used by the expanded search input. */
  .titlebar-tools { max-width: calc(100% - 556px); }
}

.titlebar-tools .side-hint {
  min-width: 0;
  flex-shrink: 1;
}

@container titlebar (max-width: 1240px) {
  .tool-label,
  .titlebar-tools:has(.tool-label) .refresh-label {
    display: none;
  }
}
</style>
