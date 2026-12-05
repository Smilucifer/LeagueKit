<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  Activity,
  Users,
  SlidersHorizontal,
  PanelLeft,
  RefreshCw,
  ShieldAlert,
  Search,
  Sparkles,
  X,
} from "lucide-vue-next";
import {
  closeMainWindow,
  minimizeMainWindow,
  toggleMaximizeMainWindow,
} from "@/lib/tauri";
import { useAppStore, type MainTab } from "@/stores/app";
import { useMatchesStore } from "@/stores/matches";
import MatchHistoryView from "./MatchHistoryView.vue";
import OngoingGameView from "./OngoingGameView.vue";
import HexDataView from "./HexDataView.vue";
import SettingsView from "./SettingsView.vue";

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

const phaseLabel = computed(() => {
  const map: Record<string, string> = {
    Disconnected: "未检测到客户端",
    None: "空闲",
    Lobby: "大厅中",
    Matchmaking: "匹配中",
    ReadyCheck: "对局确认",
    ChampSelect: "英雄选择中",
    InProgress: "对局进行中",
    WaitingForStats: "结算等待中",
    EndOfGame: "赛后结算",
    Unknown: "状态未知",
  };
  return map[store.connection.phase] ?? store.connection.phase;
});

watch(
  () => store.connection.summoner,
  (summoner) => {
    if (summoner && summoner.puuid) {
      matchesStore.ensureSelfTab(summoner);
    }
  },
  { immediate: true }
);

function selectTab(tab: MainTab) {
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
    class="mac-shell grid h-screen w-screen overflow-hidden transition-[grid-template-columns] duration-200 ease-out"
    :style="{
      gridTemplateColumns: store.sidebarCollapsed ? '72px minmax(0,1fr)' : '212px minmax(0,1fr)',
    }"
  >
    <!-- macOS Vibrancy Sidebar with Integrated Traffic Lights -->
    <aside class="mac-sidebar flex flex-col">
      <div
        data-tauri-drag-region
        class="flex h-12 shrink-0 items-center px-3.5"
        :class="store.sidebarCollapsed ? 'justify-center px-2' : 'justify-between'"
        @dblclick="onTitlebarDblClick"
      >
        <div data-no-drag class="group flex items-center gap-2" @mousedown.stop @dblclick.stop>
          <button
            type="button"
            title="隐藏到托盘"
            class="grid h-3 w-3 cursor-pointer place-items-center rounded-full border border-[#e0443e]/60 bg-[#ff5f57] transition-transform active:scale-90"
            @click="closeMainWindow"
          >
            <svg class="h-2 w-2 opacity-0 transition-opacity group-hover:opacity-100" viewBox="0 0 8 8" fill="none">
              <path d="M1.8 1.8L6.2 6.2M6.2 1.8L1.8 6.2" stroke="rgba(77,0,0,0.78)" stroke-width="1.25" stroke-linecap="round" />
            </svg>
          </button>
          <button
            type="button"
            title="最小化"
            class="grid h-3 w-3 cursor-pointer place-items-center rounded-full border border-[#dea123]/60 bg-[#febc2e] transition-transform active:scale-90"
            @click="minimizeMainWindow"
          >
            <svg class="h-2 w-2 opacity-0 transition-opacity group-hover:opacity-100" viewBox="0 0 8 8" fill="none">
              <path d="M1.6 4H6.4" stroke="rgba(110,66,0,0.82)" stroke-width="1.25" stroke-linecap="round" />
            </svg>
          </button>
          <button
            type="button"
            title="最大化 / 还原"
            class="grid h-3 w-3 cursor-pointer place-items-center rounded-full border border-[#1aab29]/60 bg-[#28c840] transition-transform active:scale-90"
            @click="toggleMaximizeMainWindow"
          >
            <svg class="h-2 w-2 opacity-0 transition-opacity group-hover:opacity-100" viewBox="0 0 8 8" fill="none">
              <path d="M2 5.8V2.6H5.2M6 2.2V5.4H2.8" stroke="rgba(0,75,14,0.8)" stroke-width="1.15" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
          </button>
        </div>

        <button
          v-if="!store.sidebarCollapsed"
          type="button"
          title="收起侧栏"
          class="grid h-7 w-7 cursor-pointer place-items-center rounded-lg text-[#8c96a8] transition-colors hover:bg-white/[0.07] hover:text-white"
          @mousedown.stop
          @dblclick.stop
          @click="store.sidebarCollapsed = true"
        >
          <PanelLeft class="h-4 w-4" />
        </button>
      </div>

      <!-- Brand Identity -->
      <div class="px-3 pb-3 pt-1">
        <div
          class="flex items-center gap-2.5 px-1.5"
          :class="store.sidebarCollapsed ? 'flex-col gap-2 px-0' : ''"
        >
          <div
            class="grid h-8 w-8 shrink-0 place-items-center rounded-[10px] border border-white/12 bg-gradient-to-b from-[#253042] to-[#171d29] shadow-[inset_0_1px_0_rgba(255,255,255,0.14),0_4px_10px_rgba(0,0,0,0.35)]"
          >
            <svg width="15" height="15" viewBox="0 0 24 24" fill="none">
              <path d="M12 2L20 6.8V17.2L12 22L4 17.2V6.8L12 2Z" stroke="#5EEAD4" stroke-width="2" />
              <circle cx="12" cy="12" r="3" fill="#F5C97A" />
            </svg>
          </div>
          <div v-if="!store.sidebarCollapsed" class="min-w-0 leading-tight">
            <div class="flex items-center gap-1.5">
              <span class="truncate text-[13.5px] font-semibold tracking-tight text-white">LeagueKit</span>
              <span class="rounded bg-white/[0.07] px-1.5 py-0.5 text-[9px] font-medium text-[#9aa5b8]">v2</span>
            </div>
            <div class="mt-0.5 text-[10px] text-[#6d788b]">KIWI &amp; Rift Companion</div>
          </div>
          <button
            v-else
            type="button"
            title="展开侧栏"
            class="grid h-7 w-7 cursor-pointer place-items-center rounded-lg text-[#8c96a8] transition-colors hover:bg-white/[0.07] hover:text-white"
            @click="store.sidebarCollapsed = false"
          >
            <PanelLeft class="h-4 w-4" />
          </button>
        </div>
      </div>

      <div
        v-if="!store.sidebarCollapsed"
        class="px-4 pb-1.5 pt-1 text-[10.5px] font-semibold tracking-[0.04em] text-[#6b7689]"
      >
        工作台
      </div>

      <nav class="flex flex-col gap-0.5 px-2.5">
        <button
          v-for="item in navItems"
          :key="item.id"
          type="button"
          class="group flex h-9 cursor-pointer items-center gap-2.5 rounded-[9px] px-2.5 text-[12.5px] font-medium transition-all duration-150"
          :class="[
            store.sidebarCollapsed ? 'justify-center px-0' : '',
            store.activeTab === item.id
              ? 'bg-white/[0.1] text-white shadow-[inset_0_1px_0_rgba(255,255,255,0.09)]'
              : 'text-[#a3aec0] hover:bg-white/[0.05] hover:text-white',
          ]"
          :title="item.label"
          @click="selectTab(item.id)"
        >
          <Activity
            v-if="item.id === 'match-history'"
            class="h-4 w-4 shrink-0 transition-colors"
            :class="store.activeTab === item.id ? 'text-[#5eead4]' : 'text-[#7b869a] group-hover:text-[#c7d0de]'"
          />
          <Users
            v-else-if="item.id === 'ongoing-game'"
            class="h-4 w-4 shrink-0 transition-colors"
            :class="store.activeTab === item.id ? 'text-[#38bdf8]' : 'text-[#7b869a] group-hover:text-[#c7d0de]'"
          />
          <Sparkles
            v-else-if="item.id === 'hex-data'"
            class="h-4 w-4 shrink-0 transition-colors"
            :class="store.activeTab === item.id ? 'text-[#c084fc]' : 'text-[#7b869a] group-hover:text-[#c7d0de]'"
          />
          <SlidersHorizontal
            v-else
            class="h-4 w-4 shrink-0 transition-colors"
            :class="store.activeTab === item.id ? 'text-[#f5c97a]' : 'text-[#7b869a] group-hover:text-[#c7d0de]'"
          />
          <span v-if="!store.sidebarCollapsed" class="truncate">{{ item.label }}</span>
          <span
            v-if="!store.sidebarCollapsed && item.badge"
            class="num ml-auto rounded-md bg-white/[0.07] px-1.5 py-0.5 text-[9.5px] font-medium text-[#b8c2d2]"
          >
            {{ item.badge }}
          </span>
        </button>
      </nav>

      <div class="flex-1" />

      <!-- Bottom Live LCU Status Pill -->
      <div class="p-2.5">
        <div
          class="flex items-center gap-2.5 rounded-[10px] border border-white/[0.06] bg-black/25 px-2.5 py-2"
          :class="store.sidebarCollapsed ? 'justify-center px-0' : ''"
          :title="phaseLabel"
        >
          <span
            class="h-2 w-2 shrink-0 rounded-full"
            :class="
              store.connection.connected
                ? 'bg-[#30d158] shadow-[0_0_8px_rgba(48,209,88,0.65)]'
                : 'bg-[#636c7e]'
            "
          />
          <div v-if="!store.sidebarCollapsed" class="min-w-0 leading-tight">
            <div class="truncate text-[11.5px] font-medium text-[#f2f5fa]">
              {{
                store.connection.summoner
                  ? store.connection.summoner.gameName
                  : store.connection.connected
                    ? "LCU 已连接"
                    : "等待客户端"
              }}
            </div>
            <div
              class="mt-0.5 truncate text-[10px]"
              :class="store.connection.connected ? 'text-[#30d158]' : 'text-[#707b8f]'"
            >
              {{ phaseLabel }}
            </div>
          </div>
        </div>
      </div>
    </aside>

    <!-- Main Right Canvas with Unified Context-Aware macOS Titlebar -->
    <div class="flex min-w-0 flex-col overflow-hidden">
      <header
        data-tauri-drag-region
        class="mac-titlebar flex h-12 shrink-0 items-center justify-between gap-3 px-4"
        @dblclick="onTitlebarDblClick"
      >
        <!-- Left: Multi-Player Tab Strip (on Match History) or View Title -->
        <div data-tauri-drag-region class="flex min-w-0 flex-1 items-center gap-2 overflow-hidden">
          <template v-if="store.activeTab === 'match-history' && matchesStore.tabs.length > 0">
            <div data-no-drag class="flex max-w-[540px] items-center gap-1 overflow-x-auto py-1" @mousedown.stop @dblclick.stop>
              <button
                v-for="tab in matchesStore.tabs"
                :key="tab.puuid"
                type="button"
                class="group inline-flex h-7 shrink-0 cursor-pointer items-center gap-1.5 rounded-lg border px-2.5 text-[11.5px] font-medium transition-all"
                :class="
                  matchesStore.activePuuid === tab.puuid
                    ? 'border-white/14 bg-white/[0.11] text-white shadow-[inset_0_1px_0_rgba(255,255,255,0.12)]'
                    : 'border-transparent bg-white/[0.03] text-[#9aa5b8] hover:bg-white/[0.07] hover:text-white'
                "
                @click="matchesStore.selectPlayerTab(tab.puuid)"
              >
                <span
                  v-if="tab.isSelf"
                  class="h-1.5 w-1.5 rounded-full bg-[#5eead4]"
                  title="当前登录账号"
                />
                <span class="max-w-[110px] truncate">{{ tab.gameName || tab.puuid.slice(0, 8) }}</span>
                <span v-if="tab.tagLine" class="text-[10px] text-[#707b8f]">#{{ tab.tagLine }}</span>
                <span
                  v-if="!tab.isSelf"
                  class="ml-0.5 rounded p-0.5 text-[#7c879b] hover:bg-white/10 hover:text-white"
                  title="关闭标签"
                  @click.stop="matchesStore.closePlayerTab(tab.puuid)"
                >
                  <X class="h-2.5 w-2.5" />
                </span>
              </button>
            </div>

            <!-- Compact macOS Summoner Search Box -->
            <form
              data-no-drag
              class="relative flex items-center"
              @mousedown.stop
              @dblclick.stop
              @submit.prevent="onSearchSubmit"
            >
              <Search class="pointer-events-none absolute left-2.5 h-3 w-3 text-[#707b8f]" />
              <input
                v-model="searchInput"
                type="text"
                placeholder="搜索 昵称#编号..."
                :disabled="!store.connection.connected || matchesStore.searchLoading"
                class="h-7 w-40 rounded-lg border border-white/[0.08] bg-black/30 pl-7 pr-2.5 text-[11.5px] text-white placeholder-[#6b7689] outline-none transition-all focus:w-48 focus:border-[#38bdf8]/50 focus:bg-black/45 disabled:opacity-45"
              />
            </form>
            <span v-if="matchesStore.searchError" class="truncate text-[10.5px] text-[#ff6961]">
              {{ matchesStore.searchError }}
            </span>
          </template>

          <template v-else>
            <h1 data-tauri-drag-region class="text-[13.5px] font-semibold tracking-tight text-white">
              {{ activeTitle }}
            </h1>
            <span class="h-3.5 w-px bg-white/10" />
            <span
              class="inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-[11px] font-medium"
              :class="
                store.connection.connected
                  ? 'border-[#30d158]/30 bg-[#30d158]/10 text-[#6ee7b7]'
                  : 'border-white/[0.08] bg-white/[0.04] text-[#9aa5b8]'
              "
            >
              <span
                class="h-1.5 w-1.5 rounded-full"
                :class="store.connection.connected ? 'bg-[#30d158]' : 'bg-[#707b8f]'"
              />
              {{ phaseLabel }}
            </span>
          </template>
        </div>

        <!-- Right: Status Pills & Refresh -->
        <div data-no-drag class="flex shrink-0 items-center gap-1.5" @mousedown.stop @dblclick.stop>
          <span
            v-if="store.connection.connected"
            class="inline-flex items-center rounded-full border px-2 py-0.5 text-[10.5px] font-medium"
            :class="
              store.connection.transport === 'websocket'
                ? 'border-[#5eead4]/25 bg-[#5eead4]/10 text-[#5eead4]'
                : 'border-[#ffd60a]/25 bg-[#ffd60a]/10 text-[#ffd60a]'
            "
          >
            {{ store.connection.transport === "websocket" ? "WS" : "HTTP" }}
          </span>

          <span
            v-if="store.connection.connected"
            class="inline-flex items-center rounded-full border px-2 py-0.5 text-[10.5px] font-medium"
            :class="
              store.connection.sgpReady
                ? 'border-[#38bdf8]/25 bg-[#38bdf8]/10 text-[#7dd3fc]'
                : 'border-[#ffd60a]/25 bg-[#ffd60a]/10 text-[#ffd60a]'
            "
          >
            {{ store.connection.sgpReady ? "SGP" : "LCU" }}
          </span>

          <span
            v-if="store.windowMode && store.windowMode.found && !store.windowMode.overlayCompatible"
            class="inline-flex items-center gap-1 rounded-full border border-[#ff453a]/35 bg-[#ff453a]/12 px-2 py-0.5 text-[10.5px] font-medium text-[#ff6961]"
            title="游戏当前处于全屏独占模式，悬浮窗将不可见"
          >
            <ShieldAlert class="h-3 w-3" />
            全屏独占
          </span>

          <span
            v-if="!store.inTauri"
            class="rounded-full border border-[#ffd60a]/25 bg-[#ffd60a]/10 px-2 py-0.5 text-[10.5px] text-[#ffd60a]"
          >
            浏览器预览
          </span>

          <span
            class="num rounded-lg border border-white/[0.08] bg-white/[0.04] px-2 py-1 text-[10.5px] text-[#a8b2c3]"
          >
            OCR <b class="ml-0.5 text-[#7dd3fc]">{{ store.layout.ocrHotkey }}</b>
          </span>

          <button
            type="button"
            title="刷新客户端状态"
            class="inline-flex h-7 cursor-pointer items-center gap-1 rounded-lg border border-white/[0.08] bg-white/[0.05] px-2.5 text-[11px] font-medium text-[#d5dce8] transition-colors hover:bg-white/[0.1] hover:text-white active:scale-[0.98]"
            @click="store.refreshConnection"
          >
            <RefreshCw class="h-3 w-3" />
            刷新
          </button>
        </div>
      </header>

      <!-- Scrollable View Canvas -->
      <main class="min-h-0 flex-1 overflow-y-auto px-6 py-5">
        <MatchHistoryView v-if="store.activeTab === 'match-history'" />
        <OngoingGameView v-else-if="store.activeTab === 'ongoing-game'" />
        <HexDataView v-else-if="store.activeTab === 'hex-data'" />
        <SettingsView v-else />
      </main>
    </div>
  </div>
</template>
