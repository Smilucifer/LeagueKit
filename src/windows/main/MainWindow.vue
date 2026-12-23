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

function selectTab(tab: MainTab) {
  viewError.value = null;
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
    class="mac-shell grid h-screen w-screen overflow-hidden"
    :style="{
      gridTemplateColumns: store.sidebarCollapsed ? '72px minmax(0,1fr)' : '212px minmax(0,1fr)',
    }"
  >
    <!-- Unified Dark Graphite Sidebar -->
    <aside class="mac-sidebar flex flex-col">
      <div
        data-tauri-drag-region
        class="flex h-12 shrink-0 items-center px-3"
        :class="store.sidebarCollapsed ? 'justify-center px-2' : 'justify-between gap-2'"
        @dblclick="onTitlebarDblClick"
      >
        <div class="flex min-w-0 items-center gap-2.5">
          <div
            class="grid h-7 w-7 shrink-0 place-items-center rounded-[9px] border border-white/12 bg-gradient-to-b from-[#253042] to-[#171d29] shadow-[inset_0_1px_0_rgba(255,255,255,0.14),0_4px_10px_rgba(0,0,0,0.35)]"
          >
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none">
              <path d="M12 2L20 6.8V17.2L12 22L4 17.2V6.8L12 2Z" stroke="#5EEAD4" stroke-width="2" />
              <circle cx="12" cy="12" r="3" fill="#F5C97A" />
            </svg>
          </div>
          <div v-if="!store.sidebarCollapsed" class="min-w-0 leading-tight">
            <div class="flex items-center gap-1.5">
              <span class="truncate text-[13.5px] font-semibold tracking-tight text-white">LeagueKit</span>
              <button
                data-no-drag
                type="button"
                title="查看更新日志与版本记录"
                class="num cursor-pointer rounded border border-transparent bg-white/[0.07] px-1.5 py-0.5 text-[11px] font-medium text-[#9aa5b8] transition-colors hover:border-[#5eead4]/35 hover:bg-white/[0.13] hover:text-white"
                @mousedown.stop
                @dblclick.stop
                @click="store.openUpdateModal"
              >
                v{{ store.appVersion }}
              </button>
            </div>
            <div class="mt-0.5 text-[11px] text-[#7c879b]">KIWI &amp; Rift Companion</div>
          </div>
        </div>

        <button
          v-if="!store.sidebarCollapsed"
          data-no-drag
          type="button"
          title="收起侧栏"
          class="grid h-7 w-7 shrink-0 cursor-pointer place-items-center rounded-lg text-[#8c96a8] transition-colors hover:bg-white/[0.07] hover:text-white"
          @mousedown.stop
          @dblclick.stop
          @click="store.sidebarCollapsed = true"
        >
          <PanelLeft class="h-4 w-4" />
        </button>
      </div>

      <div v-if="store.sidebarCollapsed" class="flex justify-center pb-2">
        <button
          type="button"
          title="展开侧栏"
          class="grid h-7 w-7 cursor-pointer place-items-center rounded-lg text-[#8c96a8] transition-colors hover:bg-white/[0.07] hover:text-white"
          @click="store.sidebarCollapsed = false"
        >
          <PanelLeft class="h-4 w-4" />
        </button>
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
        class="mac-titlebar flex h-12 shrink-0 items-center justify-between gap-3 pl-4 pr-0"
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

          <button
            v-if="store.inTauri && store.hotkeyStatus?.riotElevated && !store.hotkeyStatus?.selfElevated"
            type="button"
            class="inline-flex h-7 cursor-pointer items-center gap-1 rounded-full border border-[#f5c97a]/55 bg-[#f5c97a]/15 px-2.5 text-[11px] font-semibold text-[#fde68a] transition-colors hover:bg-[#f5c97a]/25"
            title="检测到 WeGame / 英雄联盟以管理员权限运行；Windows UIPI 会拦截普通权限软件的局内全局热键，点击以管理员重启即可生效"
            @click="store.relaunchAsAdmin"
          >
            <ShieldAlert class="h-3.5 w-3.5" />
            管理员重启解锁热键
          </button>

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
            侧栏 <b class="ml-0.5 text-[#7dd3fc]">{{ store.layout.toggleSideHotkey || "F6" }}</b>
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

          <!-- Windows Standard Top-Right Window Controls (Update button immediately left of Minimize when available) -->
          <span class="ml-1 h-4 w-px bg-white/10" />
          <button
            v-if="store.inTauri && store.updateInfo?.updateAvailable"
            type="button"
            class="inline-flex h-[30px] cursor-pointer items-center gap-1.5 rounded-lg border border-[#38bdf8]/55 bg-gradient-to-br from-[#38bdf8]/25 to-[#0ea5e9]/15 px-2.5 text-[11.5px] font-bold text-[#e0f2fe] shadow-[0_0_14px_rgba(56,189,248,0.22)] transition-colors hover:from-[#38bdf8]/35 hover:to-[#0ea5e9]/25"
            :title="`发现新版本 v${store.updateInfo.latestVersion}，点击查看更新记录并更新`"
            @click="store.openUpdateModal"
          >
            <span class="h-[7px] w-[7px] rounded-full bg-[#38bdf8] shadow-[0_0_0_3px_rgba(56,189,248,0.28)]" />
            <Download class="h-3.5 w-3.5 text-[#7dd3fc]" />
            <span>
              {{
                store.updateInstalling && store.updateProgress
                  ? `更新中 ${store.updateProgress.percent}%`
                  : `更新 v${store.updateInfo.latestVersion}`
              }}
            </span>
          </button>
          <div class="flex h-12 items-stretch">
            <button
              type="button"
              title="最小化"
              class="grid h-12 w-11 cursor-pointer place-items-center text-[#9aa5b8] transition-colors hover:bg-white/[0.08] hover:text-white active:bg-white/[0.12]"
              @click="minimizeMainWindow"
            >
              <svg class="h-2.5 w-2.5" viewBox="0 0 10 10" fill="none">
                <path d="M1 5H9" stroke="currentColor" stroke-width="1.15" stroke-linecap="round" />
              </svg>
            </button>
            <button
              type="button"
              title="最大化 / 还原"
              class="grid h-12 w-11 cursor-pointer place-items-center text-[#9aa5b8] transition-colors hover:bg-white/[0.08] hover:text-white active:bg-white/[0.12]"
              @click="toggleMaximizeMainWindow"
            >
              <svg class="h-2.5 w-2.5" viewBox="0 0 10 10" fill="none">
                <rect x="1.25" y="1.25" width="7.5" height="7.5" rx="1" stroke="currentColor" stroke-width="1.1" />
              </svg>
            </button>
            <button
              type="button"
              title="隐藏到托盘"
              class="grid h-12 w-11 cursor-pointer place-items-center text-[#9aa5b8] transition-colors hover:bg-[#e81123] hover:text-white active:bg-[#c50f1f]"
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
      <main id="main-scroll-canvas" class="min-h-0 flex-1 overflow-y-auto px-6 py-5">
        <div
          v-if="viewError"
          class="mac-card mx-auto flex max-w-[640px] flex-col gap-3 border-[#fb7185]/40 p-5 text-[13px]"
        >
          <div class="font-semibold text-[#fda4af]">当前视图渲染异常</div>
          <pre class="overflow-x-auto rounded-lg bg-black/40 p-3 text-[12px] text-[#e2e8f0]">{{ viewError }}</pre>
          <div class="flex gap-2">
            <button
              type="button"
              class="cursor-pointer rounded-lg border border-white/15 bg-white/[0.08] px-3 py-1.5 text-[12px] font-medium text-white hover:bg-white/[0.15]"
              @click="viewError = null"
            >
              重试渲染
            </button>
          </div>
        </div>
        <MatchHistoryView v-else-if="store.activeTab === 'match-history'" />
        <OngoingGameView v-else-if="store.activeTab === 'ongoing-game'" />
        <HexDataView v-else-if="store.activeTab === 'hex-data'" />
        <SettingsView v-else />
      </main>
    </div>

    <UpdateModal />
  </div>
</template>
