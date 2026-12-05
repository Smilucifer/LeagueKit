<script setup lang="ts">
import { computed } from "vue";
import {
  Activity,
  Users,
  SlidersHorizontal,
  PanelLeftClose,
  PanelLeftOpen,
  RefreshCw,
  ShieldAlert,
} from "lucide-vue-next";
import { useAppStore, type MainTab } from "@/stores/app";
import MatchHistoryView from "./MatchHistoryView.vue";
import OngoingGameView from "./OngoingGameView.vue";
import SettingsView from "./SettingsView.vue";

const store = useAppStore();

const navItems: { id: MainTab; label: string; badge?: string }[] = [
  { id: "match-history", label: "战绩查询" },
  { id: "ongoing-game", label: "本局对局", badge: "5×2" },
  { id: "settings", label: "覆盖层与设置" },
];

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

function selectTab(tab: MainTab) {
  store.activeTab = tab;
  if (tab === "ongoing-game") {
    store.sidebarCollapsed = true;
  }
}
</script>

<template>
  <div
    class="grid h-screen w-screen overflow-hidden transition-[grid-template-columns] duration-200"
    :style="{
      gridTemplateColumns: store.sidebarCollapsed ? '60px minmax(0,1fr)' : '192px minmax(0,1fr)',
    }"
  >
    <!-- LeagueAkari Collapsible Sidebar -->
    <aside
      class="relative flex flex-col border-r border-white/8 bg-[#0c0f15]/85 px-2 py-3 backdrop-blur-xl"
    >
      <div
        class="mb-3 flex h-9 items-center gap-2.5 px-1.5"
        :class="store.sidebarCollapsed ? 'justify-center px-0' : ''"
      >
        <div
          class="grid h-8 w-8 shrink-0 place-items-center rounded-lg border border-[#63e2b7]/45 bg-gradient-to-br from-[#63e2b7]/20 to-[#38d9e8]/15"
        >
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none">
            <path
              d="M12 2L20 6.8V17.2L12 22L4 17.2V6.8L12 2Z"
              stroke="#63E2B7"
              stroke-width="2"
            />
            <circle cx="12" cy="12" r="3" fill="#E5C07B" />
          </svg>
        </div>
        <div v-if="!store.sidebarCollapsed" class="min-w-0 leading-tight">
          <div class="truncate text-sm font-bold tracking-wide text-[#f2f5f9]">LeagueKit</div>
          <div class="text-[9px] tracking-[0.14em] text-[#6c788b]">HEX × AKARI v2</div>
        </div>
      </div>

      <div
        v-if="!store.sidebarCollapsed"
        class="px-2.5 pb-1 pt-2 text-[10px] tracking-[0.12em] text-[#6c788b]"
      >
        核心工作台
      </div>

      <nav class="flex flex-col gap-1">
        <button
          v-for="item in navItems"
          :key="item.id"
          type="button"
          class="relative flex h-9.5 cursor-pointer items-center gap-2.5 rounded-lg px-2.5 text-[12.5px] font-medium transition-colors"
          :class="[
            store.sidebarCollapsed ? 'justify-center px-0' : '',
            store.activeTab === item.id
              ? 'bg-[#63e2b7]/12 text-[#63e2b7] shadow-[inset_0_0_0_1px_rgba(99,226,183,0.24)]'
              : 'text-[#a9b5c6] hover:bg-white/5 hover:text-[#f2f5f9]',
          ]"
          :title="item.label"
          @click="selectTab(item.id)"
        >
          <span
            v-if="store.activeTab === item.id"
            class="absolute -left-2 bottom-2 top-2 w-[3px] rounded-r bg-[#63e2b7] shadow-[0_0_10px_rgba(99,226,183,0.75)]"
          />
          <Activity v-if="item.id === 'match-history'" class="h-4 w-4 shrink-0" />
          <Users v-else-if="item.id === 'ongoing-game'" class="h-4 w-4 shrink-0" />
          <SlidersHorizontal v-else class="h-4 w-4 shrink-0" />
          <span v-if="!store.sidebarCollapsed" class="truncate">{{ item.label }}</span>
          <span
            v-if="!store.sidebarCollapsed && item.badge"
            class="num ml-auto rounded-full border border-[#e5c07b]/35 bg-[#e5c07b]/14 px-1.5 py-0.5 text-[9.5px] text-[#e5c07b]"
          >
            {{ item.badge }}
          </span>
        </button>
      </nav>

      <div class="flex-1" />

      <!-- Bottom Connection Status + Collapse Handle -->
      <div class="flex flex-col gap-2 border-t border-white/8 pt-2.5">
        <div
          class="flex items-center gap-2 rounded-lg border border-white/8 bg-white/[0.03] p-2"
          :class="store.sidebarCollapsed ? 'justify-center p-1.5' : ''"
          :title="phaseLabel"
        >
          <span
            class="h-2.5 w-2.5 shrink-0 rounded-full"
            :class="
              store.connection.connected
                ? 'bg-[#4ade80] shadow-[0_0_8px_rgba(74,222,128,0.7)]'
                : 'bg-[#6c788b]'
            "
          />
          <div v-if="!store.sidebarCollapsed" class="min-w-0 leading-tight">
            <div class="truncate text-[11.5px] font-semibold text-[#f2f5f9]">
              {{ store.connection.connected ? "LCU 已连接" : "等待客户端" }}
            </div>
            <div
              class="truncate text-[10px]"
              :class="store.connection.connected ? 'text-[#4ade80]' : 'text-[#6c788b]'"
            >
              {{ phaseLabel }}
            </div>
          </div>
        </div>

        <button
          type="button"
          class="flex h-8 cursor-pointer items-center justify-center gap-1.5 rounded-lg border border-white/8 bg-white/[0.04] text-[11px] font-semibold text-[#a9b5c6] transition-colors hover:border-[#63e2b7]/45 hover:text-[#63e2b7]"
          :title="store.sidebarCollapsed ? '展开侧栏 (192px)' : '收起侧栏 (60px)'"
          @click="store.sidebarCollapsed = !store.sidebarCollapsed"
        >
          <PanelLeftOpen v-if="store.sidebarCollapsed" class="h-3.5 w-3.5" />
          <PanelLeftClose v-else class="h-3.5 w-3.5" />
          <span v-if="!store.sidebarCollapsed">收起侧栏</span>
        </button>
      </div>
    </aside>

    <!-- Main Right Area -->
    <div class="flex min-w-0 flex-col overflow-hidden">
      <!-- Context Titlebar -->
      <header
        class="flex h-11.5 shrink-0 items-center justify-between gap-3 border-b border-white/8 bg-[#0d1118]/80 px-4 backdrop-blur-md"
      >
        <div class="flex min-w-0 items-center gap-2">
          <span
            class="inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-[11px] font-semibold"
            :class="
              store.connection.connected
                ? 'border-[#63e2b7]/40 bg-[#63e2b7]/12 text-[#63e2b7]'
                : 'border-white/12 bg-white/[0.04] text-[#a9b5c6]'
            "
          >
            <span
              class="h-1.5 w-1.5 rounded-full"
              :class="store.connection.connected ? 'bg-[#63e2b7]' : 'bg-[#6c788b]'"
            />
            {{ phaseLabel }}
          </span>

          <span
            v-if="store.connection.connected"
            class="inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[10.5px] font-medium"
            :class="
              store.connection.transport === 'websocket'
                ? 'border-[#63e2b7]/35 bg-[#63e2b7]/12 text-[#63e2b7]'
                : 'border-[#fbbf24]/35 bg-[#fbbf24]/12 text-[#fbbf24]'
            "
          >
            {{ store.connection.transport === "websocket" ? "LCU WS 事件驱动" : "HTTP 轮询降级" }}
          </span>

          <span
            v-if="store.connection.connected"
            class="inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[10.5px] font-medium"
            :class="
              store.connection.sgpReady
                ? 'border-[#38d9e8]/35 bg-[#38d9e8]/12 text-[#38d9e8]'
                : 'border-[#fbbf24]/35 bg-[#fbbf24]/12 text-[#fbbf24]'
            "
          >
            {{ store.connection.sgpReady ? "SGP 主通道就绪" : "LCU 降级口径" }}
          </span>

          <span
            v-if="store.windowMode && store.windowMode.found && !store.windowMode.overlayCompatible"
            class="inline-flex items-center gap-1 rounded-full border border-[#fb7185]/45 bg-[#fb7185]/14 px-2.5 py-0.5 text-[10.5px] font-semibold text-[#fb7185]"
          >
            <ShieldAlert class="h-3 w-3" />
            游戏当前为全屏独占，悬浮窗将不可见
          </span>
        </div>

        <div class="flex items-center gap-2">
          <span
            v-if="!store.inTauri"
            class="rounded-md border border-[#fbbf24]/35 bg-[#fbbf24]/10 px-2 py-1 text-[10.5px] text-[#fbbf24]"
          >
            浏览器预览态（无原生 Win32/LCU）
          </span>
          <span
            class="num rounded-md border border-white/10 bg-white/[0.04] px-2.5 py-1 text-[11px] text-[#a9b5c6]"
          >
            OCR 热键 <b class="text-[#38d9e8]">{{ store.layout.ocrHotkey }}</b>
          </span>
          <button
            type="button"
            class="inline-flex h-7.5 cursor-pointer items-center gap-1.5 rounded-md border border-white/10 bg-white/[0.04] px-2.5 text-[11px] text-[#a9b5c6] transition-colors hover:border-[#63e2b7]/45 hover:text-[#f2f5f9]"
            @click="store.refreshConnection"
          >
            <RefreshCw class="h-3 w-3" />
            刷新状态
          </button>
        </div>
      </header>

      <!-- Active View -->
      <main class="min-h-0 flex-1 overflow-y-auto p-4">
        <MatchHistoryView v-if="store.activeTab === 'match-history'" />
        <OngoingGameView v-else-if="store.activeTab === 'ongoing-game'" />
        <SettingsView v-else />
      </main>
    </div>
  </div>
</template>
