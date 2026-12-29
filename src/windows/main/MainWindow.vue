<script setup lang="ts">
import { computed, onErrorCaptured, onMounted, ref, watch } from "vue";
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
import { useAppStore, type MainTab } from "@/stores/app";
import { useMatchesStore } from "@/stores/matches";
import { formatGameflowPhase } from "@/lib/scoreTheme";
import MatchHistoryView from "./MatchHistoryView.vue";
import OngoingGameView from "./OngoingGameView.vue";
import HexDataView from "./HexDataView.vue";
import SettingsView from "./SettingsView.vue";
import UpdateModal from "@/components/UpdateModal.vue";

const store = useAppStore();
const matchesStore = useMatchesStore();
const searchInput = ref("");

const navItems: { id: MainTab; label: string; badge?: string }[] = [
  { id: "match-history", label: "战绩查询" },
  { id: "ongoing-game", label: "本局对局", badge: "5×2" },
  { id: "hex-data", label: "海克斯数据", badge: "101" },
  { id: "settings", label: "覆盖层与设置" },
];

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

function onTitlebarDblClick(e: MouseEvent) {
  const target = e.target as HTMLElement | null;
  if (target && target.closest("button, input, select, a, [data-no-drag]")) {
    return;
  }
  void toggleMaximizeMainWindow();
}

async function onSearchSubmit() {
  const ok = await matchesStore.searchAndOpen(searchInput.value);
  if (ok) {
    searchInput.value = "";
    store.activeTab = "match-history";
  }
}
</script>

<template>
  <div
    class="obsidian-bg mac-shell grid h-screen w-screen overflow-hidden"
    :style="{
      gridTemplateColumns: store.sidebarCollapsed ? '68px minmax(0,1fr)' : '178px minmax(0,1fr)',
    }"
  >
    <!-- Obsidian Gilded Navigation Sidebar -->
    <aside class="mac-sidebar flex flex-col bg-[#0e0c0a] border-r border-[#9a7b42]/30">
      <div
        data-tauri-drag-region
        class="flex h-[46px] shrink-0 items-center"
        :class="store.sidebarCollapsed ? 'justify-center px-2' : 'justify-between gap-1.5 px-2.5'"
        @dblclick="onTitlebarDblClick"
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
              data-no-drag
              type="button"
              title="查看更新日志与版本记录"
              class="font-tech mt-0.5 w-fit cursor-pointer text-left text-[10.5px] font-bold text-[#d8b46a] transition-colors hover:text-[#f0d9a0]"
              @mousedown.stop
              @dblclick.stop
              @click="store.openUpdateModal"
            >
              v{{ store.appVersion }}
            </button>
          </div>
        </div>

        <button
          v-if="!store.sidebarCollapsed"
          data-no-drag
          type="button"
          title="收起侧栏"
          aria-label="收起侧栏"
          class="chamfer-sm grid h-6 w-6 shrink-0 cursor-pointer place-items-center text-[#a99e8e] transition-colors hover:bg-[#191613] hover:text-[#f0d9a0]"
          @mousedown.stop
          @dblclick.stop
          @click="store.sidebarCollapsed = true"
        >
          <PanelLeft class="h-3.5 w-3.5" />
        </button>
      </div>

      <div v-if="store.sidebarCollapsed" class="flex justify-center pb-2 pt-1">
        <button
          type="button"
          title="展开侧栏"
          aria-label="展开侧栏"
          class="chamfer-sm grid h-7 w-7 cursor-pointer place-items-center text-[#a99e8e] transition-colors hover:bg-[#191613] hover:text-[#f0d9a0]"
          @click="store.sidebarCollapsed = false"
        >
          <PanelLeft class="h-4 w-4" />
        </button>
      </div>

      <nav class="mt-2.5 flex flex-col gap-1.5 px-2.5">
        <button
          v-for="item in navItems"
          :key="item.id"
          type="button"
          :aria-current="store.activeTab === item.id ? 'page' : undefined"
          class="group chamfer-sm flex h-9 cursor-pointer items-center whitespace-nowrap text-[12.5px] transition-colors duration-150"
          :class="[
            store.sidebarCollapsed ? 'justify-center px-0' : 'justify-between gap-2 px-2.5',
            store.activeTab === item.id
              ? 'border border-[#d8b46a]/60 bg-[#241d13] font-semibold text-[#f0d9a0]'
              : 'border border-transparent font-medium text-[#a99e8e] hover:bg-[#191613] hover:text-[#f5efe6]',
          ]"
          :title="item.label"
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
            v-if="!store.sidebarCollapsed && store.activeTab === item.id"
            class="h-1.5 w-1.5 shrink-0 rotate-45 bg-[#f0d9a0]"
          />
          <span
            v-else-if="!store.sidebarCollapsed && item.badge"
            class="font-tech chamfer-sm shrink-0 border border-[#9a7b42]/40 bg-[#191613] px-1.5 py-0.5 text-[10px] leading-none font-semibold"
            :class="item.id === 'ongoing-game' ? 'text-[#d8b46a]' : 'text-[#f5efe6]'"
          >
            {{ item.badge }}
          </span>
        </button>
      </nav>

      <div class="flex-1" />

      <!-- Bottom Live LCU Status Card -->
      <div class="p-2.5">
        <div
          v-if="store.sidebarCollapsed"
          class="chamfer-sm flex items-center justify-center border border-[#9a7b42]/30 bg-[#13110f] p-2.5"
          :title="`${phaseLabel}${store.connection.summoner ? ' · ' + store.connection.summoner.gameName : ''}`"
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
          :title="phaseLabel"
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
              <span class="truncate text-[11px] font-medium text-[#f5efe6]">{{ phaseLabel }}</span>
            </div>
            <span
              v-if="store.connection.connected"
              class="font-tech shrink-0 whitespace-nowrap text-[10px] font-bold text-[#d8b46a]"
            >
              {{ store.connection.transport === "websocket" ? "WS" : "HTTP" }} ·
              {{ store.connection.sgpReady ? "SGP" : "LCU" }}
            </span>
          </div>
          <div
            class="flex items-center justify-between gap-1.5 border-t border-[#9a7b42]/20 pt-1 text-[10px] text-[#a99e8e]"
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
            <span class="font-tech shrink-0 whitespace-nowrap text-[#a99e8e]">
              侧栏 {{ store.layout.toggleSideHotkey || "F6" }}
            </span>
          </div>
        </div>
      </div>
    </aside>

    <!-- Main Right Canvas with Obsidian Gilded Utility Header -->
    <div class="flex min-w-0 flex-col overflow-hidden">
      <header
        data-tauri-drag-region
        class="mac-titlebar flex h-[46px] shrink-0 items-center justify-between gap-3 border-b border-[#9a7b42]/30 bg-[#0e0c0a] pl-5 pr-0"
        @dblclick="onTitlebarDblClick"
      >
        <!-- Left: Multi-Player Tab Strip (on Match History) or View Title -->
        <div data-tauri-drag-region class="flex min-w-0 flex-1 items-center gap-2.5 overflow-hidden">
          <template v-if="store.activeTab === 'match-history' && matchesStore.tabs.length > 0">
            <div
              data-no-drag
              class="flex max-w-[540px] items-center gap-0.5 overflow-x-auto border border-[#9a7b42]/35 bg-[#13110f] p-0.5"
              @mousedown.stop
              @dblclick.stop
            >
              <div
                v-for="tab in matchesStore.tabs"
                :key="tab.puuid"
                class="group chamfer-sm inline-flex h-[26px] shrink-0 items-center whitespace-nowrap text-[11px] transition-colors"
                :class="
                  matchesStore.activePuuid === tab.puuid
                    ? 'border border-[#d8b46a]/55 bg-[#241d13] font-semibold text-[#f0d9a0]'
                    : 'border border-transparent font-medium text-[#a99e8e] hover:bg-[#191613] hover:text-[#f5efe6]'
                "
              >
                <button
                  type="button"
                  class="inline-flex h-full cursor-pointer items-center gap-1.5 whitespace-nowrap pl-2.5"
                  :class="tab.isSelf ? 'pr-2.5' : 'pr-1'"
                  @click="matchesStore.selectPlayerTab(tab.puuid)"
                >
                  <span
                    v-if="tab.isSelf"
                    class="h-1.5 w-1.5 shrink-0 rounded-full bg-[#d8b46a]"
                    title="当前登录账号"
                  />
                  <span class="max-w-[110px] truncate">{{ tab.gameName || tab.puuid.slice(0, 8) }}</span>
                  <span v-if="tab.tagLine" class="font-tech text-[10px] text-[#a99e8e]">#{{ tab.tagLine }}</span>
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
              data-tauri-drag-region
              class="font-display whitespace-nowrap text-[13.5px] font-bold tracking-wide text-[#f5efe6]"
            >
              {{ activeTitle }}
            </h1>
            <span class="h-3.5 w-px bg-[#9a7b42]/35" />
            <span
              class="chamfer-sm inline-flex items-center gap-1.5 whitespace-nowrap border px-2.5 py-0.5 text-[11px] font-medium"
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
              data-no-drag
              class="relative flex items-center"
              @mousedown.stop
              @dblclick.stop
              @submit.prevent="onSearchSubmit"
            >
              <Search class="pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-[#d8b46a]" />
              <input
                v-model="searchInput"
                type="text"
                placeholder="搜索 昵称#编号..."
                :disabled="!store.connection.connected || matchesStore.searchLoading"
                class="chamfer-sm h-7 w-40 border border-[#9a7b42]/35 bg-[#13110f] pl-7 pr-2.5 text-[11.5px] text-[#f5efe6] placeholder-[#a99e8e] outline-none transition-all xl:focus:w-48 focus:border-[#d8b46a] focus:bg-[#191613] disabled:opacity-45"
              />
            </form>
            <span v-if="matchesStore.searchError" class="truncate text-[10.5px] text-[#fda4af]">
              {{ matchesStore.searchError }}
            </span>
          </template>
        </div>

        <!-- Right: Status Pills, Refresh, Update & Window Controls -->
        <div data-no-drag class="flex shrink-0 items-center gap-1.5" @mousedown.stop @dblclick.stop>
          <span
            v-if="store.connection.connected"
            class="font-tech chamfer-sm hidden xl:inline-flex items-center whitespace-nowrap border px-2 py-0.5 text-[10.5px] font-bold"
            :class="
              store.connection.transport === 'websocket'
                ? 'border-[#d8b46a]/40 bg-[#241d13] text-[#f0d9a0]'
                : 'border-[#fdba74]/40 bg-[#fdba74]/10 text-[#fdba74]'
            "
          >
            {{ store.connection.transport === "websocket" ? "WS" : "HTTP" }}
          </span>

          <span
            v-if="store.connection.connected"
            class="font-tech chamfer-sm hidden xl:inline-flex items-center whitespace-nowrap border px-2 py-0.5 text-[10.5px] font-bold"
            :class="
              store.connection.sgpReady
                ? 'border-[#7aa2f7]/40 bg-[#7aa2f7]/12 text-[#93c5fd]'
                : 'border-[#fdba74]/40 bg-[#fdba74]/10 text-[#fdba74]'
            "
          >
            {{ store.connection.sgpReady ? "SGP" : "LCU" }}
          </span>

          <button
            v-if="store.inTauri && store.hotkeyStatus?.riotElevated && !store.hotkeyStatus?.selfElevated"
            type="button"
            class="cta-gold-surface chamfer-sm inline-flex h-7 cursor-pointer items-center gap-1 whitespace-nowrap border border-[#d8b46a]/70 px-2.5 text-[11px] font-semibold text-[#f0d9a0] transition-colors hover:border-[#f0d9a0]"
            title="检测到 WeGame / 英雄联盟以管理员权限运行；Windows UIPI 会拦截普通权限软件的局内全局热键，点击以管理员重启即可生效"
            @click="store.relaunchAsAdmin"
          >
            <ShieldAlert class="h-3.5 w-3.5 text-[#d8b46a]" />
            管理员重启解锁热键
          </button>

          <span
            v-if="store.windowMode && store.windowMode.found && !store.windowMode.overlayCompatible"
            class="chamfer-sm inline-flex items-center gap-1 whitespace-nowrap border border-[#d9778a]/50 bg-[#d9778a]/15 px-2 py-0.5 text-[10.5px] font-semibold text-[#fda4af]"
            title="游戏当前处于全屏独占模式，悬浮窗将不可见"
          >
            <ShieldAlert class="h-3 w-3 text-[#d9778a]" />
            全屏独占
          </span>

          <span
            v-if="!store.inTauri"
            class="chamfer-sm whitespace-nowrap border border-[#d8b46a]/35 bg-[#241d13] px-2 py-0.5 text-[10.5px] text-[#d8b46a]"
          >
            浏览器预览
          </span>

          <span
            class="font-tech chamfer-sm hidden xl:inline-flex items-center whitespace-nowrap border border-[#9a7b42]/30 bg-[#13110f] px-2 py-1 text-[10.5px] text-[#a99e8e]"
          >
            侧栏 <b class="ml-0.5 text-[#f0d9a0]">{{ store.layout.toggleSideHotkey || "F6" }}</b>
          </span>

          <button
            type="button"
            title="刷新客户端状态"
            :disabled="store.refreshingConnection"
            class="chamfer-sm inline-flex h-7 cursor-pointer items-center gap-1 whitespace-nowrap border border-[#9a7b42]/40 bg-[#191613] px-2.5 text-[11px] font-medium text-[#f5efe6] transition-colors hover:border-[#d8b46a]/65 hover:bg-[#241d13] hover:text-[#f0d9a0] active:scale-[0.98] disabled:cursor-wait disabled:opacity-60"
            @click="store.refreshConnection(true)"
          >
            <RefreshCw
              class="h-3 w-3 text-[#d8b46a]"
              :class="store.refreshingConnection ? 'animate-spin' : ''"
            />
            刷新
          </button>

          <!-- Windows Standard Top-Right Window Controls (Update button immediately left of Minimize when available) -->
          <span class="ml-1 h-4 w-px bg-[#9a7b42]/30" />
          <button
            v-if="store.inTauri && store.updateInfo?.updateAvailable"
            type="button"
            class="gilded-frame-gold chamfer-sm inline-flex cursor-pointer transition-opacity hover:opacity-95"
            :title="`发现新版本 v${store.updateInfo.latestVersion}，点击查看更新记录并更新`"
            @click="store.openUpdateModal"
          >
            <span
              class="cta-gold-surface chamfer-sm flex h-[26px] items-center gap-1.5 whitespace-nowrap px-2.5 text-[11.5px] font-bold text-[#f0d9a0]"
            >
              <span class="h-1.5 w-1.5 shrink-0 rotate-45 bg-[#f0d9a0]" />
              <Download class="h-3.5 w-3.5 text-[#d8b46a]" />
              <span class="font-tech">
                {{
                  store.updateInstalling && store.updateProgress
                    ? `更新中 ${store.updateProgress.percent}%`
                    : `更新 v${store.updateInfo.latestVersion}`
                }}
              </span>
            </span>
          </button>
          <div class="flex h-[46px] items-stretch">
            <button
              type="button"
              title="最小化"
              aria-label="最小化"
              class="grid h-[46px] w-11 cursor-pointer place-items-center text-[#a99e8e] transition-colors hover:bg-[#191613] hover:text-[#f5efe6] active:bg-[#221e19]"
              @click="minimizeMainWindow"
            >
              <svg class="h-2.5 w-2.5" viewBox="0 0 10 10" fill="none">
                <path d="M1 5H9" stroke="currentColor" stroke-width="1.15" stroke-linecap="round" />
              </svg>
            </button>
            <button
              type="button"
              title="最大化 / 还原"
              aria-label="最大化 / 还原"
              class="grid h-[46px] w-11 cursor-pointer place-items-center text-[#a99e8e] transition-colors hover:bg-[#191613] hover:text-[#f5efe6] active:bg-[#221e19]"
              @click="toggleMaximizeMainWindow"
            >
              <svg class="h-2.5 w-2.5" viewBox="0 0 10 10" fill="none">
                <rect x="1.25" y="1.25" width="7.5" height="7.5" stroke="currentColor" stroke-width="1.1" />
              </svg>
            </button>
            <button
              type="button"
              title="隐藏到托盘"
              aria-label="隐藏到托盘"
              class="grid h-[46px] w-11 cursor-pointer place-items-center text-[#a99e8e] transition-colors hover:bg-[#d9778a]/30 hover:text-[#f5efe6] active:bg-[#d9778a]/55"
              @click="closeMainWindow"
            >
              <svg class="h-2.5 w-2.5" viewBox="0 0 10 10" fill="none">
                <path d="M1.5 1.5L8.5 8.5M8.5 1.5L1.5 8.5" stroke="currentColor" stroke-width="1.15" stroke-linecap="round" />
              </svg>
            </button>
          </div>
        </div>
      </header>

      <!-- Scrollable View Canvas -->
      <main id="main-scroll-canvas" class="min-h-0 flex-1 overflow-y-auto px-5 py-3.5">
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
        <MatchHistoryView v-else-if="store.activeTab === 'match-history'" />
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
      class="chamfer-sm fixed bottom-4 right-4 z-50 flex max-w-md items-center gap-2 border bg-[#191613] px-3.5 py-2 text-[12px] font-semibold shadow-lg"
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

    <UpdateModal />
  </div>
</template>
