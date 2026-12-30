<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { useAppStore } from "@/stores/app";
import { matchKey, MAX_DISPLAY_MATCHES, useMatchesStore } from "@/stores/matches";
import MatchRowCard from "@/components/MatchRowCard.vue";
import DuoChemistryPanel from "@/components/DuoChemistryPanel.vue";

import {
  aggregateScoreColor,
  formatAggregateScore,
  formatSingleScore,
  funTagChipClass,
  singleMatchScoreColor,
  tierBadge,
} from "@/lib/scoreTheme";
import type { FunTagTone, QueueFilter, QueueRankBrief } from "@/types/ipc";
import {
  Sparkles,
  Database,
  RefreshCw,
  Unplug,
  Zap,
  AlertTriangle,
  StickyNote,
  Users,
  Download,
  Swords,
  Trophy,
  ChevronLeft,
  ChevronRight,
} from "lucide-vue-next";

const appStore = useAppStore();
const matchesStore = useMatchesStore();
const player = computed(() => matchesStore.activeTab);

const noteOpen = ref(false);
const noteError = computed(() => matchesStore.currentNote.error);
const noteInput = ref<HTMLInputElement | null>(null);
const noteOwner = ref<string | null>(null);

const noteDraft = computed({
  get: () => matchesStore.currentNote.text,
  set: (text: string) => {
    if (noteOwner.value) matchesStore.editPlayerNote(noteOwner.value, text);
  },
});
const noteSavedFlash = ref(false);
const rightSubView = ref<"matches" | "chemistry" | "analysis">("matches");
const emit = defineEmits<{ openAnnualReport: [year: number] }>();
const annualReportYear = new Date().getFullYear();

const overview = computed(() => matchesStore.currentOverview);
const profileIcon = computed(() => player.value?.profileIconId
  ? matchesStore.profileIconUrl(player.value.profileIconId) : "");
const stats = computed(() => overview.value?.profileStats ?? null);
const isRankedView = computed(() => matchesStore.queueFilter === "ranked");
const uiState = computed(() => matchesStore.currentUiState);

// Client-side pagination keeps DOM tiny (~20 cards) for 60fps window resize even with 500 collected games!
const totalLoadedMatches = computed(() => overview.value?.matches.length ?? 0);
const canCollectMore = computed(() => {
  const history = overview.value;
  return history && (history.canLoadMore ||
    totalLoadedMatches.value < Math.min(history.totalStoredInQueue, MAX_DISPLAY_MATCHES));
});
const totalPages = computed(() => Math.max(1, Math.ceil(totalLoadedMatches.value / uiState.value.pageSize)));
const safePage = computed(() => Math.min(uiState.value.page, totalPages.value));
const pagedMatches = computed(() => {
  const list = overview.value?.matches ?? [];
  const start = (safePage.value - 1) * uiState.value.pageSize;
  return list.slice(start, start + uiState.value.pageSize);
});

let noteFlashTimer: ReturnType<typeof setTimeout> | null = null;

watch(
  [() => player.value?.puuid, () => matchesStore.currentNote],
  ([puuid, note], [previous]) => {
    if (puuid !== previous) finishNoteEdit();
    noteSavedFlash.value = false;
    if (puuid !== previous || note.error) noteOpen.value = note.error;
    if (!puuid) rightSubView.value = "matches";
  },
  { immediate: true }
);

async function toggleNote() {
  if (noteError.value && player.value) {
    await commitNote(player.value.puuid);
    return;
  }
  if (noteOpen.value) noteInput.value?.blur();
  noteOpen.value = !noteOpen.value;
  if (noteOpen.value) {
    await nextTick();
    noteInput.value?.focus();
  }
}

const winRatePct = computed(() => {
  const s = stats.value;
  if (!s || s.wins + s.losses === 0) return null;
  return Math.round((s.wins / (s.wins + s.losses)) * 100);
});

const blueCount = computed(() => (stats.value ? stats.value.blueWins + stats.value.blueLosses : 0));
const redCount = computed(() => (stats.value ? stats.value.redWins + stats.value.redLosses : 0));

const hasDiagnosticContent = computed(() => {
  const s = stats.value;
  if (!s) return false;
  return Boolean(
    s.weaknessProfile ||
      s.topChampions.length > 0 ||
      s.recentTeammates.length > 0
  );
});

const MMR_ARC_LENGTH = Math.PI * 72;

const lobbyDetails = computed(() => {
  const m = overview.value?.haidouMmr;
  if (!m) return "请先同步海斗战绩";
  const date = (ts: number) => new Date(ts).toLocaleDateString("zh-CN");
  return [
    "近 20 场有效海斗的对手段位估计，非官方匹配分",
    `覆盖 ${m.coveredGames}/${m.validKiwiGames} 场 · ${m.rankedAnchors}/${m.totalOpponents} 名不同对手（${m.coveragePct}%）`,
    `现季单双排 ${m.soloAnchors} 人 · 灵活排位 ${m.flexAnchors} 人 · 往季 ${m.prevSeasonAnchors} 人`,
    m.available && `中间 50% 的对手分值为 ${m.lowerQuartile}–${m.upperQuartile}`,
    m.oldestRankMs && m.newestRankMs && `段位采集于 ${date(m.oldestRankMs)} 至 ${date(m.newestRankMs)}`,
    m.partyGamePct > 0 && `有高频队友的场次占 ${m.partyGamePct}%（近 60 场同队至少 3 次）`,
    m.reason,
  ].filter(Boolean).join("\n");
});

const mmrGauge = computed(() => {
  const mmr = overview.value?.haidouMmr;
  if (!mmr?.available || typeof mmr.estimatedScore !== "number" || !Number.isFinite(mmr.estimatedScore)) {
    return {
      available: false,
      dashArray: `0 ${MMR_ARC_LENGTH.toFixed(1)}`,
      knobX: 18,
      knobY: 90,
      qualityLabel: "待补齐",
      qualityCls: "border-[#9a7b42]/35 bg-[#191613] text-[#a99e8e]",
    };
  }
  // 与后端 src-tauri/src/lcu/matches.rs numeric_to_tier_label 真实量程 [400, 4100] 同源
  const progress = Math.min(0.96, Math.max(0.06, (mmr.estimatedScore - 400) / 3700));
  const filled = progress * MMR_ARC_LENGTH;
  const angle = Math.PI * (1 - progress);
  const knobX = 90 + 72 * Math.cos(angle);
  const knobY = 90 - 72 * Math.sin(angle);

  let qualityLabel = "样本有限";
  let qualityCls = "border-[#fdba74]/45 bg-[#fdba74]/12 text-[#fdba74]";
  if (mmr.sampleQuality === "high") {
    qualityLabel = "样本充足";
    qualityCls = "border-[#52e0a8]/45 bg-[#52e0a8]/12 text-[#52e0a8]";
  } else if (mmr.sampleQuality === "medium") {
    qualityLabel = "样本一般";
    qualityCls = "border-[#7aa2f7]/45 bg-[#7aa2f7]/12 text-[#93c5fd]";
  }

  return {
    available: true,
    dashArray: `${filled.toFixed(1)} ${MMR_ARC_LENGTH.toFixed(1)}`,
    knobX: Number(knobX.toFixed(1)),
    knobY: Number(knobY.toFixed(1)),
    qualityLabel,
    qualityCls,
  };
});

function funTagDotClass(tone: FunTagTone): string {
  if (tone === "highlight") return "bg-[#f0d9a0]";
  if (tone === "style") return "bg-[#7aa2f7]";
  return "bg-[#c084fc]";
}

function rankWinRate(q: QueueRankBrief | null | undefined): string {
  if (!q || q.wins + q.losses === 0) return "";
  return Math.round((q.wins / (q.wins + q.losses)) * 100) + "%";
}

function toggleExpand(gameId: string) {
  matchesStore.setExpandedGame(uiState.value.expandedGameId === gameId ? null : gameId);
}

function switchQueue(q: QueueFilter) {
  matchesStore.setQueueFilter(q);
}

// A pending search can switch players before the old input blurs, or remove it
// without a blur event. Consume its original owner exactly once in either case.
function finishNoteEdit() {
  const puuid = noteOwner.value;
  noteOwner.value = null;
  if (puuid) void commitNote(puuid);
}

async function commitNote(targetPuuid: string) {
  const saved = await matchesStore.savePlayerNote(targetPuuid);
  if (!saved || !noteInput.value || player.value?.puuid !== targetPuuid) return;
  noteSavedFlash.value = true;
  if (noteFlashTimer !== null) clearTimeout(noteFlashTimer);
  noteFlashTimer = setTimeout(() => {
    noteSavedFlash.value = false;
    noteFlashTimer = null;
  }, 1800);
}

onBeforeUnmount(() => {
  finishNoteEdit();
  if (noteFlashTimer !== null) {
    clearTimeout(noteFlashTimer);
    noteFlashTimer = null;
  }
});
</script>

<template>
  <div class="history-page mx-auto flex max-w-[1440px] flex-col gap-[8px]">
    <section v-if="player" class="gilded-frame chamfer-lg shrink-0">
      <div class="player-summary chamfer-lg">
        <div class="flex min-w-0 items-center gap-2.5">
          <div class="chamfer-md grid size-[52px] shrink-0 place-items-center bg-[#9a7b42] p-px">
            <div class="chamfer-md relative grid size-full place-items-center bg-[#211b12] text-[16px] font-bold text-[#f0d9a0]">
              <img
                v-if="player.profileIconId > 0"
                :key="profileIcon"
                :src="profileIcon"
                alt=""
                class="absolute inset-0 size-full object-cover"
                @error="($event.target as HTMLImageElement).hidden = true"
              />
              <span>{{ (player.gameName || "玩家").slice(0, 2) }}</span>
            </div>
          </div>
          <div class="min-w-0">
            <div class="flex items-baseline gap-1.5">
              <h1 class="truncate text-[19px] font-bold text-[#f5efe6]" :title="player.gameName">
                {{ player.gameName || player.puuid.slice(0, 10) }}
              </h1>
              <span v-if="player.tagLine" class="font-tech text-[13px]">#{{ player.tagLine }}</span>
            </div>
            <div class="num mt-1 flex items-center gap-1.5 text-[12px]">
              <span
                v-if="overview"
                class="whitespace-nowrap border px-1.5 py-0.5 font-semibold"
                :class="tierBadge(overview.evaluation.mainTier, overview.evaluation.confidence).cls"
              >
                {{ tierBadge(overview.evaluation.mainTier, overview.evaluation.confidence).label }}
              </span>
              <span v-if="player.summonerLevel > 0" class="truncate">Lv.{{ player.summonerLevel }}</span>
            </div>
          </div>
        </div>

        <dl class="overview-metrics num">
          <div>
            <dt>{{ stats?.sampleGames ? `近 ${stats.sampleGames} 场` : "" }}胜率</dt>
            <dd :class="winRatePct != null && winRatePct < 45 ? 'text-[#fda4af]' : 'text-[#93c5fd]'">{{ winRatePct !== null ? winRatePct + "%" : "—" }}</dd>
            <span v-if="stats?.sampleGames">{{ stats.wins }} 胜 {{ stats.losses }} 负</span>
          </div>
          <div>
            <dt>场均 KDA</dt>
            <dd class="text-[#f5efe6]">{{ stats?.sampleGames ? stats.kdaRatio.toFixed(2) : "—" }}</dd>
            <span v-if="stats?.sampleGames">参团 {{ stats.avgKpPct.toFixed(1) }}%</span>
          </div>
          <div
            :title="overview?.evaluation.shrunkScore != null
              ? '原始稳健均值 ' + formatAggregateScore(overview.evaluation.rawWeightedScore) + (overview.evaluation.scoreCiHalf ? ' · 90% 置信区间 ±' + overview.evaluation.scoreCiHalf.toFixed(2) : '')
              : '有效对局不足 5 场'"
          >
            <dt>综合评分</dt>
            <dd :class="aggregateScoreColor(overview?.evaluation.shrunkScore)">
              {{ formatAggregateScore(overview?.evaluation.shrunkScore) }}
            </dd>
            <span v-if="overview">{{ overview.evaluation.confidence === 'low' ? '低置信' : '有效' }} {{ overview.evaluation.sampleCount }} 场</span>
          </div>
        </dl>

        <div class="flex items-center justify-center" :title="lobbyDetails">
          <div class="relative flex h-[67px] w-[122px] shrink-0 items-end justify-center pb-1">
          <svg aria-hidden="true" viewBox="0 0 180 105" class="absolute inset-0 h-full w-full overflow-visible">
            <defs>
              <linearGradient id="lk-mmr-gold-arc" x1="0%" y1="0%" x2="100%" y2="0%">
                <stop offset="0%" stop-color="#9A7B42" />
                <stop offset="58%" stop-color="#D8B46A" />
                <stop offset="100%" stop-color="#F0D9A0" />
              </linearGradient>
            </defs>
            <!-- Base track -->
            <path
              d="M 18 90 A 72 72 0 0 1 162 90"
              fill="none"
              stroke="#221E19"
              stroke-width="10"
              stroke-linecap="butt"
            />
            <!-- Active gilded progress arc -->
            <path
              v-if="mmrGauge.available"
              d="M 18 90 A 72 72 0 0 1 162 90"
              fill="none"
              stroke="url(#lk-mmr-gold-arc)"
              stroke-width="10"
              stroke-linecap="butt"
              :stroke-dasharray="mmrGauge.dashArray"
            />
            <!-- Inner dashed brass calibration ticks -->
            <path
              d="M 28 90 A 62 62 0 0 1 152 90"
              fill="none"
              stroke="#9A7B42"
              stroke-width="1"
              stroke-dasharray="2 5"
              stroke-opacity="0.6"
            />
            <!-- Active indicator knob -->
            <circle
              v-if="mmrGauge.available"
              :cx="mmrGauge.knobX"
              :cy="mmrGauge.knobY"
              r="4.5"
              fill="#F0D9A0"
              stroke="#0B0A09"
              stroke-width="1.5"
            />
          </svg>
            <span class="font-display num text-[23px] leading-none font-bold text-[#f5efe6]">
              {{ mmrGauge.available ? overview?.haidouMmr?.estimatedScore : "—" }}
            </span>
          </div>
          <div class="flex flex-col items-start gap-1.5 text-[12px]">
            <span class="text-[#f0d9a0]">海斗环境分 · 非官方</span>
            <div class="flex items-center gap-1.5">
              <span v-if="mmrGauge.available" class="text-[#f5efe6]">{{ overview?.haidouMmr?.tierLabel }}</span>
              <span class="border px-1 py-0.5" :class="mmrGauge.qualityCls">{{ mmrGauge.qualityLabel }}</span>
            </div>
          </div>
        </div>

        <div class="flex flex-col gap-1">
          <button
            type="button"
            class="cta-gold-surface chamfer-sm inline-flex h-[32px] cursor-pointer items-center justify-center gap-1.5 border border-[#d8b46a]/70 font-semibold text-[#f0d9a0] hover:border-[#f0d9a0]"
            :title="`生成 ${annualReportYear} 海斗年度报告`"
            @click="emit('openAnnualReport', annualReportYear)"
          >
            <Sparkles class="size-4" />年度报告
          </button>
          <button
            type="button"
            class="inline-flex h-[26px] cursor-pointer items-center justify-center gap-1.5 hover:text-[#f0d9a0]"
            :aria-expanded="noteOpen"
            :title="noteDraft || '给这位玩家添加本地备注'"
            @mousedown.prevent
            @click="toggleNote"
          >
            <StickyNote class="size-4" />
            {{ noteError ? "重试保存" : noteOpen ? "收起备注" : noteDraft ? "查看备注" : "添加备注" }}
          </button>
        </div>
      </div>
      <div v-if="noteOpen" :key="player.puuid" class="flex items-center gap-2 border-t border-[#9a7b42]/30 bg-[#191613] px-4 py-2">
        <input
          ref="noteInput"
          v-model="noteDraft"
          aria-label="玩家备注"
          placeholder="记录打法特征，回车保存"
          class="h-8 min-w-0 flex-1 bg-transparent text-[14px] text-[#f5efe6] outline-none"
          @keydown.enter="!$event.isComposing && noteInput?.blur()"
          @focus="noteOwner = player.puuid"
          @blur="finishNoteEdit"
        />
        <span v-if="noteError" role="alert" class="text-[#fda4af]">备注保存失败，请重试</span>
        <span v-else-if="noteSavedFlash" role="status" class="text-[#52e0a8]">已保存</span>
      </div>
    </section>

    <section class="history-toolbar flex flex-wrap items-center justify-between gap-2">
      <div class="mac-segmented chamfer-sm" role="tablist" aria-label="对局模式筛选">
        <button
          v-for="q in [
            { id: 'kiwi' as QueueFilter, label: '海克斯大乱斗' },
            { id: 'ranked' as QueueFilter, label: '峡谷排位' },
            { id: 'aram' as QueueFilter, label: '极地大乱斗' },
          ]"
          :key="q.id"
          type="button"
          role="tab"
          :aria-selected="matchesStore.queueFilter === q.id"
          class="whitespace-nowrap"
          :class="matchesStore.queueFilter === q.id ? 'is-active' : ''"
          @click="switchQueue(q.id)"
        >
          {{ q.label }}
        </button>
      </div>
      <div class="ml-auto flex flex-wrap items-center gap-3">
        <div class="mac-segmented chamfer-sm" role="tablist" aria-label="战绩视图切换">
          <button
            type="button"
            role="tab"
            :aria-selected="rightSubView === 'matches'"
            class="whitespace-nowrap"
            :class="rightSubView === 'matches' ? 'is-active' : ''"
            @click="rightSubView = 'matches'"
          >
            对局
          </button>
          <button
            type="button"
            role="tab"
            :aria-selected="rightSubView === 'chemistry'"
            :disabled="!player"
            :title="!player ? '需先加载召唤师资料后查看车队化学反应' : undefined"
            class="whitespace-nowrap disabled:cursor-not-allowed disabled:opacity-45"
            :class="rightSubView === 'chemistry' ? 'is-active' : ''"
            @click="rightSubView = 'chemistry'"
          >
            组队
          </button>
          <button
            type="button"
            role="tab"
            :aria-selected="rightSubView === 'analysis'"
            :disabled="!player"
            :class="rightSubView === 'analysis' ? 'is-active' : ''"
            class="disabled:cursor-not-allowed disabled:opacity-45"
            @click="rightSubView = 'analysis'"
          >
            分析
          </button>
        </div>
        <button
          v-if="player"
          type="button"
          :title="
            !appStore.connection.connected
              ? '客户端已断开，重新启动英雄联盟客户端连接后即可增量同步'
              : '从 SGP / LCU 增量同步最新战绩'
          "
          class="chamfer-sm inline-flex h-[34px] cursor-pointer items-center gap-1.5 whitespace-nowrap border border-[#d8b46a]/65 bg-[#241d13] px-3 text-[13px] font-semibold text-[#f5efe6] transition-colors hover:border-[#f0d9a0] hover:bg-[#2f2518] disabled:cursor-not-allowed disabled:opacity-50"
          :disabled="!appStore.connection.connected || matchesStore.isCurrentLoading || matchesStore.isCurrentLoadingMore"
          @click="matchesStore.refreshCurrent(true)"
        >
          <RefreshCw class="h-3.5 w-3.5 text-[#f0d9a0]" :class="matchesStore.isCurrentLoading ? 'animate-spin' : ''" />
          {{ matchesStore.isCurrentLoading ? "同步中" : "同步战绩" }}
        </button>
      </div>
    </section>

    <!-- Channel Notice & Error Banners -->
    <div
      v-if="overview?.channelNotice"
      class="chamfer-sm flex items-center gap-2 border border-[#fdba74]/45 bg-[#fdba74]/10 px-3.5 py-2 text-[12px] text-[#fdba74]"
    >
      <AlertTriangle class="h-4 w-4 shrink-0" />
      <span>{{ overview.channelNotice }}</span>
    </div>

    <div
      v-if="matchesStore.currentError"
      class="chamfer-sm flex items-center justify-between gap-3 border border-[#d9778a]/50 bg-[#d9778a]/12 px-3.5 py-2 text-[12px] text-[#fda4af]"
    >
      <span class="min-w-0">同步战绩失败：{{ matchesStore.currentError }}</span>
      <button
        v-if="player"
        type="button"
        class="chamfer-sm inline-flex shrink-0 cursor-pointer items-center gap-1 whitespace-nowrap border border-[#d9778a]/55 bg-[#191613] px-2.5 py-1 text-[12px] font-semibold text-[#fda4af] hover:bg-[#d9778a]/20"
        :disabled="matchesStore.isCurrentLoading"
        @click="matchesStore.refreshCurrent(true)"
      >
        <RefreshCw class="h-3 w-3" :class="matchesStore.isCurrentLoading ? 'animate-spin' : ''" />
        重试
      </button>
    </div>

    <!-- SUBVIEW: DUO CHEMISTRY MATRIX (Full Width) -->
    <DuoChemistryPanel
      v-if="rightSubView === 'chemistry' && player"
      :puuid="player.puuid"
      :queue-filter="matchesStore.queueFilter"
    />

    <section v-else class="history-content" :class="{ 'show-analysis': rightSubView === 'analysis', 'with-stats': hasDiagnosticContent }">
      <div v-if="rightSubView === 'analysis'" class="gilded-frame chamfer-lg">
        <div class="chamfer-lg flex flex-col gap-4 bg-[#13110f] p-4">
          <div class="flex items-center gap-2 text-[14px] font-bold text-[#f0d9a0]">
            <span class="diamond-rivet" />表现分析
          </div>
          <!-- Audit & Evaluation Badges -->
          <div v-if="overview" class="mt-0.5 flex flex-wrap items-center gap-1">
            <span
              v-if="overview.evaluation.winContrastSuffix"
              class="inline-flex items-center whitespace-nowrap border border-[#9a7b42]/40 bg-[#191613] px-1.5 py-0.5 text-[12px] font-medium text-[#f5efe6]"
            >
              {{ overview.evaluation.winContrastSuffix }}
            </span>
            <span
              v-if="overview.evaluation.momentumTag"
              class="inline-flex items-center whitespace-nowrap border px-1.5 py-0.5 text-[12px] font-medium"
              :class="
                overview.evaluation.momentumTag === '状态飙升'
                  ? 'border-[#d8b46a]/55 bg-[#d8b46a]/15 text-[#f0d9a0]'
                  : 'border-[#fdba74]/50 bg-[#fdba74]/12 text-[#fdba74]'
              "
            >
              {{ overview.evaluation.momentumTag }}
            </span>
            <span
              v-if="overview.evaluation.partyRoleTag"
              class="inline-flex items-center whitespace-nowrap border border-[#d8b46a]/45 bg-[#241d13] px-1.5 py-0.5 text-[12px] font-medium text-[#f0d9a0]"
            >
              {{ overview.evaluation.partyRoleTag }}
            </span>
            <span
              v-if="overview.evaluation.isHunzi && overview.evaluation.mainTier !== 'tierD'"
              class="inline-flex items-center whitespace-nowrap border border-[#fdba74]/50 bg-[#fdba74]/14 px-1.5 py-0.5 text-[12px] font-medium text-[#fdba74]"
              :title="overview.evaluation.hunziReason || '核心产出与参团均显著偏低且低死挂机 OB'"
            >
              划水警告
            </span>
            <span
              v-if="overview.evaluation.flashAudit.suspicious"
              class="inline-flex items-center gap-1 whitespace-nowrap border border-[#d9778a]/55 bg-[#d9778a]/15 px-1.5 py-0.5 text-[12px] font-medium text-[#fda4af]"
              :title="'近 ' + overview.evaluation.flashAudit.flashGames + ' 场含闪现对局中 D 键 ' + overview.evaluation.flashAudit.flashOnD + ' 场 / F 键 ' + overview.evaluation.flashAudit.flashOnF + ' 场'"
            >
              <Zap class="h-3 w-3 shrink-0" />
              闪现位异常
            </span>
            <span
              v-if="overview.evaluation.confidence === 'low'"
              class="num whitespace-nowrap border border-dashed border-[#9a7b42]/50 bg-[#191613] px-1.5 py-0.5 text-[12px] text-[#a99e8e]"
            >
              低置信 · {{ overview.evaluation.sampleCount }}场
            </span>
            <span
              v-if="overview.evaluation.lcuDegradedGames > 0"
              class="num whitespace-nowrap border border-[#fdba74]/40 bg-[#fdba74]/12 px-1.5 py-0.5 text-[12px] text-[#fdba74]"
            >
              LCU 降级 ×{{ overview.evaluation.lcuDegradedGames }}
            </span>
          </div>
          <!-- ALL Triggered Personality / Fun Tags (Zero limit!) -->
          <div
            v-if="stats && stats.funTags && stats.funTags.length > 0"
            class="flex flex-wrap items-center gap-1"
          >
            <span
              v-for="tag in stats.funTags"
              :key="tag.id"
              class="inline-flex cursor-help items-center gap-1 whitespace-nowrap border px-1.5 py-0.5 text-[12px] font-medium"
              :class="funTagChipClass(tag.tone)"
              :title="tag.detail"
            >
              <span class="h-1.5 w-1.5 shrink-0 rotate-45" :class="funTagDotClass(tag.tone)" />
              <span>{{ tag.label }}</span>
            </span>
          </div>
          <dl class="num grid grid-cols-3 gap-2 text-center">
            <div
              v-for="metric in [
                { label: '伤害占比', value: stats?.avgDmgSharePct, color: 'text-[#f0d9a0]' },
                { label: '承伤占比', value: stats?.avgTankSharePct, color: 'text-[#93c5fd]' },
                { label: '经济占比', value: stats?.avgGoldSharePct, color: 'text-[#52e0a8]' },
              ]"
              :key="metric.label"
              class="chamfer-sm border border-[#9a7b42]/25 bg-[#191613] py-2"
            >
              <dt class="text-[13px] text-[#c2b7a7]">{{ metric.label }}</dt>
              <dd class="text-[20px] font-bold" :class="metric.color">
                {{ stats?.sampleGames && metric.value != null ? metric.value.toFixed(1) + "%" : "—" }}
              </dd>
            </div>
          </dl>

          <div
            v-if="stats && stats.sampleGames > 0"
            class="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 border-t border-[#9a7b42]/20 pt-1 text-[12px] text-[#a99e8e]"
          >
            <div class="flex flex-wrap items-center gap-3">
              <span class="num inline-flex items-center gap-1">
                <span>场均击杀 / 死亡 / 助攻</span>
                <strong class="font-semibold text-[#f5efe6]">
                  {{ stats.avgKills.toFixed(1) }} / {{ stats.avgDeaths.toFixed(1) }} / {{ stats.avgAssists.toFixed(1) }}
                </strong>
              </span>
              <span class="num inline-flex items-center gap-1.5">
                <span>阵营分布</span>
                <span
                  class="inline-flex cursor-help items-center gap-1 text-[#f5efe6]"
                  :title="'蓝方：' + stats.blueWins + '胜 ' + stats.blueLosses + '负'"
                >
                  <span class="h-2 w-2 rounded-full bg-[#7aa2f7]" />
                  <span>{{ blueCount }}</span>
                </span>
                <span class="text-[#a99e8e]">/</span>
                <span
                  class="inline-flex cursor-help items-center gap-1 text-[#f5efe6]"
                  :title="'红方：' + stats.redWins + '胜 ' + stats.redLosses + '负'"
                >
                  <span class="h-2 w-2 rounded-full bg-[#d9778a]" />
                  <span>{{ redCount }}</span>
                </span>
              </span>
            </div>

            <div v-if="isRankedView" class="num flex items-center gap-2.5">
              <span>
                补刀 <strong class="font-semibold text-[#52e0a8]">{{ stats.avgCsPerMin.toFixed(1) }}/分</strong>
              </span>
              <span>
                视野 <strong class="font-semibold text-[#e9d5ff]">{{ stats.avgVisionPerMin.toFixed(2) }}/分</strong>
              </span>
            </div>
          </div>
          <!-- Solo & Flex Ranked Crests -->
          <div class="grid grid-cols-2 gap-1.5">
            <!-- Solo / Duo Rank -->
            <div
              class="chamfer-sm flex min-w-0 flex-col justify-between border border-[#9a7b42]/35 bg-[#191613] px-2.5 py-2"
              :title="
                overview?.rankedSummary?.solo
                  ? overview.rankedSummary.solo.tierZh + ' ' + overview.rankedSummary.solo.division + ' · ' + overview.rankedSummary.solo.lp + ' LP · ' + overview.rankedSummary.solo.wins + '胜' + overview.rankedSummary.solo.losses + '负'
                  : '本赛季暂无单双段位'
              "
            >
              <div class="flex items-center justify-between gap-1 text-[12px] text-[#a99e8e]">
                <span class="inline-flex items-center gap-1">
                  <Trophy class="h-3 w-3 shrink-0 text-[#d8b46a]" />
                  <span>单双排位</span>
                </span>
                <span
                  v-if="overview?.rankedSummary?.solo"
                  class="font-tech font-bold text-[#f0d9a0]"
                >
                  {{ overview.rankedSummary.solo.lp }} LP
                </span>
              </div>
              <div class="mt-1 truncate text-[12px] font-bold text-[#f5efe6]">
                <template v-if="overview?.rankedSummary?.solo">
                  {{ overview.rankedSummary.solo.tierZh }} {{ overview.rankedSummary.solo.division }}
                </template>
                <span v-else class="text-[12px] font-medium text-[#a99e8e]">未定级</span>
              </div>
              <div class="num mt-0.5 truncate text-[12px] text-[#a99e8e]">
                <template v-if="overview?.rankedSummary?.solo">
                  {{ overview.rankedSummary.solo.wins }}胜{{ overview.rankedSummary.solo.losses }}负
                  <span v-if="rankWinRate(overview.rankedSummary.solo)" class="text-[#d8b46a]">
                    ({{ rankWinRate(overview.rankedSummary.solo) }})
                  </span>
                </template>
                <template v-else>本赛季暂无单双段位</template>
              </div>
            </div>

            <!-- Flex Rank -->
            <div
              class="chamfer-sm flex min-w-0 flex-col justify-between border border-[#9a7b42]/35 bg-[#191613] px-2.5 py-2"
              :title="
                overview?.rankedSummary?.flex
                  ? overview.rankedSummary.flex.tierZh + ' ' + overview.rankedSummary.flex.division + ' · ' + overview.rankedSummary.flex.lp + ' LP · ' + overview.rankedSummary.flex.wins + '胜' + overview.rankedSummary.flex.losses + '负'
                  : '本赛季暂无灵活段位'
              "
            >
              <div class="flex items-center justify-between gap-1 text-[12px] text-[#a99e8e]">
                <span class="inline-flex items-center gap-1">
                  <Users class="h-3 w-3 shrink-0 text-[#7aa2f7]" />
                  <span>灵活排位</span>
                </span>
                <span
                  v-if="overview?.rankedSummary?.flex"
                  class="font-tech font-bold text-[#93c5fd]"
                >
                  {{ overview.rankedSummary.flex.lp }} LP
                </span>
              </div>
              <div class="mt-1 truncate text-[12px] font-bold text-[#f5efe6]">
                <template v-if="overview?.rankedSummary?.flex">
                  {{ overview.rankedSummary.flex.tierZh }} {{ overview.rankedSummary.flex.division }}
                </template>
                <span v-else class="text-[12px] font-medium text-[#a99e8e]">未定级</span>
              </div>
              <div class="num mt-0.5 truncate text-[12px] text-[#a99e8e]">
                <template v-if="overview?.rankedSummary?.flex">
                  {{ overview.rankedSummary.flex.wins }}胜{{ overview.rankedSummary.flex.losses }}负
                  <span v-if="rankWinRate(overview.rankedSummary.flex)" class="text-[#93c5fd]">
                    ({{ rankWinRate(overview.rankedSummary.flex) }})
                  </span>
                </template>
                <template v-else>本赛季暂无灵活段位</template>
              </div>
            </div>
          </div>
          <details class="border-t border-[#9a7b42]/25 pt-3 text-[13px] leading-relaxed text-[#c2b7a7]">
            <summary class="cursor-pointer hover:text-[#f5efe6]">
              <strong class="mr-2 font-semibold text-[#f0d9a0]">海斗环境分估算依据</strong>
              <span v-if="overview?.haidouMmr" class="num">
                覆盖 {{ overview.haidouMmr.coveredGames }}/{{ overview.haidouMmr.validKiwiGames }} 场
                · {{ overview.haidouMmr.rankedAnchors }} 名对手
                <template v-if="mmrGauge.available">
                  · 中间 50% 分值 {{ overview.haidouMmr.lowerQuartile }}–{{ overview.haidouMmr.upperQuartile }}
                </template>
              </span>
              <span v-else>暂无海斗样本</span>
            </summary>
            <p class="mt-2 whitespace-pre-line">{{ lobbyDetails }}</p>
          </details>
        </div>
      </div>
      <div v-else class="flex min-w-0 flex-col gap-2.5">
        <!-- Loading State -->
        <div
          v-if="matchesStore.isCurrentLoading && (!overview || overview.matches.length === 0)"
          class="gilded-frame chamfer-md"
        >
          <div class="chamfer-md flex flex-col items-center justify-center bg-[#13110f] py-16 text-center">
            <RefreshCw class="mb-3 h-6 w-6 animate-spin text-[#d8b46a]" />
            <div class="text-[14px] font-semibold text-[#f5efe6]">正在同步战绩…</div>
            <div class="mt-1 text-[12px] text-[#a99e8e]">首次同步可能需要一点时间</div>
          </div>
        </div>

        <!-- Paginated Match History List -->
        <div v-else-if="overview && totalLoadedMatches" class="flex flex-col gap-2">
          <MatchRowCard
            v-for="m in pagedMatches"
            :key="matchKey(m)"
            :match="m"
            :active-puuid="overview.puuid"
            :expanded="uiState.expandedGameId === matchKey(m)"
            @toggle="toggleExpand(matchKey(m))"
          />
        </div>

        <!-- Empty / Disconnected State -->
        <div v-else class="gilded-frame chamfer-md">
          <div class="chamfer-md flex flex-col items-center justify-center bg-[#13110f] px-6 py-16 text-center">
            <div class="chamfer-sm mb-3.5 grid h-12 w-12 place-items-center border border-[#d8b46a]/45 bg-[#191613] text-[#d8b46a]">
              <RefreshCw
                v-if="appStore.connection.connected && !player"
                class="h-5 w-5 animate-spin"
                aria-hidden="true"
              />
              <Unplug
                v-else-if="player && !appStore.connection.connected"
                class="h-5 w-5"
                aria-hidden="true"
              />
              <Database v-else class="h-5 w-5" aria-hidden="true" />
            </div>
            <h3 class="text-[15px] font-bold text-[#f5efe6]">
              {{
                appStore.connection.connected && !player
                  ? "已连接客户端，正在同步召唤师身份…"
                  : appStore.connection.connected
                    ? "该模式下暂无已同步战绩"
                    : player
                      ? "客户端已断开 · 该模式下暂无本地缓存战绩"
                      : "未检测到英雄联盟客户端"
              }}
            </h3>
            <p class="mt-2 max-w-md text-[12.5px] leading-relaxed text-[#a99e8e]">
              {{
                appStore.connection.connected && !player
                  ? "正在获取玩家资料，也可以点击右上角「刷新连接」重试。"
                  : appStore.connection.connected
                    ? canCollectMore
                      ? "点击「继续收集」查找更早的对局。"
                      : "点击「同步战绩」获取最近的对局。"
                    : player
                      ? "启动英雄联盟客户端后即可同步最新战绩。"
                      : "请先启动英雄联盟客户端（支持 WeGame 管理员启动）。连接后会自动加载当前召唤师并支持顶部搜索任意玩家。"
              }}
            </p>
          </div>
        </div>

        <!-- Obsidian Gilded Pagination & Deep Collection Footer -->
        <div v-if="overview && (totalLoadedMatches || canCollectMore)" class="gilded-frame chamfer-sm">
          <div class="chamfer-sm flex flex-wrap items-center justify-between gap-2 bg-[#13110f] px-3.5 py-2 text-[12px]">
            <div v-if="totalLoadedMatches" class="flex flex-wrap items-center gap-2">
              <button
                type="button"
                class="chamfer-sm inline-flex h-7 cursor-pointer items-center gap-0.5 whitespace-nowrap border border-[#9a7b42]/35 bg-[#191613] px-2.5 text-[#f5efe6] transition-colors hover:border-[#d8b46a]/60 hover:bg-[#241d13] disabled:cursor-not-allowed disabled:opacity-40"
                :disabled="safePage <= 1"
                @click="matchesStore.setPage(safePage - 1)"
              >
                <ChevronLeft class="h-3.5 w-3.5 text-[#d8b46a]" />
                上一页
              </button>
              <span class="font-tech num whitespace-nowrap px-1.5 text-[#f0d9a0]">第 {{ safePage }} / {{ totalPages }} 页</span>
              <button
                type="button"
                class="chamfer-sm inline-flex h-7 cursor-pointer items-center gap-0.5 whitespace-nowrap border border-[#9a7b42]/35 bg-[#191613] px-2.5 text-[#f5efe6] transition-colors hover:border-[#d8b46a]/60 hover:bg-[#241d13] disabled:cursor-not-allowed disabled:opacity-40"
                :disabled="safePage >= totalPages"
                @click="matchesStore.setPage(safePage + 1)"
              >
                下一页
                <ChevronRight class="h-3.5 w-3.5 text-[#d8b46a]" />
              </button>
              <div class="ml-1 flex items-center gap-1 whitespace-nowrap text-[12px] text-[#a99e8e]">
                <span>每页</span>
                <button
                  v-for="sz in [20, 40, 50]"
                  :key="sz"
                  type="button"
                  class="font-tech cursor-pointer whitespace-nowrap border px-1.5 py-0.5 transition-colors"
                  :class="
                    uiState.pageSize === sz
                      ? 'border-[#d8b46a]/60 bg-[#241d13] font-bold text-[#f0d9a0]'
                      : 'border-transparent text-[#a99e8e] hover:border-[#9a7b42]/35 hover:bg-[#191613] hover:text-[#f5efe6]'
                  "
                  @click="matchesStore.setPageSize(sz)"
                >
                  {{ sz }}
                </button>
              </div>
            </div>

            <div class="flex items-center gap-2.5">
              <span class="text-[12px] text-[#a99e8e]">
                {{ overview.channelUsed === "sgp" ? "SGP" : overview.channelUsed === "lcu-fallback" ? "LCU 降级" : "本地缓存" }}
              </span>
              <span class="num whitespace-nowrap text-[12px] text-[#a99e8e]">
                本地已存 <strong class="text-[#f5efe6]">{{ overview.totalStoredInQueue }}</strong> 场
              </span>
              <button
                v-if="canCollectMore"
                type="button"
                :title="
                  !appStore.connection.connected
                    ? '客户端已断开，重新启动英雄联盟客户端连接后即可继续收集'
                    : '向更早历史分页收集最多 200 局'
                "
                class="chamfer-sm inline-flex h-7 cursor-pointer items-center gap-1.5 whitespace-nowrap border border-[#d8b46a]/50 bg-[#241d13] px-3 text-[12px] font-semibold text-[#f0d9a0] transition-colors hover:border-[#f0d9a0] hover:bg-[#2f2518] disabled:cursor-not-allowed disabled:opacity-50"
                :disabled="!appStore.connection.connected || matchesStore.isCurrentLoadingMore || matchesStore.isCurrentLoading"
                @click="matchesStore.collectMoreMatches(5)"
              >
                <RefreshCw v-if="matchesStore.isCurrentLoadingMore" class="h-3.5 w-3.5 animate-spin text-[#f0d9a0]" />
                <Download v-else class="h-3.5 w-3.5 text-[#d8b46a]" />
                <span>{{ matchesStore.isCurrentLoadingMore ? "正在分页收集..." : "继续收集更多 (+200 局)" }}</span>
              </button>
              <span v-else class="whitespace-nowrap text-[12px] text-[#a99e8e]">
                {{ overview.totalStoredInQueue > MAX_DISPLAY_MATCHES ? `已显示最近 ${MAX_DISPLAY_MATCHES} 场` : "已加载全部可用历史" }}
              </span>
            </div>
          </div>
        </div>
      </div>

      <aside v-if="hasDiagnosticContent || rightSubView === 'analysis'" class="diagnostics gilded-frame chamfer-lg min-w-0">
        <div class="chamfer-lg flex flex-col gap-5 bg-[#13110f] p-4">
          <template v-if="hasDiagnosticContent">
            <!-- 1. Structural Weakness Diagnosis -->
            <div v-if="stats?.weaknessProfile">
              <div class="mb-2.5 flex items-center justify-between border-b border-[#9a7b42]/35 pb-2">
                <h2 class="flex items-center gap-1.5 text-[14px] font-bold tracking-wider text-[#f0d9a0]">
                  <span class="diamond-rivet" />
                  <span>结构弱点诊断</span>
                </h2>
                <span class="font-tech text-[12px] text-[#a99e8e]">近 {{ stats.weaknessProfile.sampleGames }} 场</span>
              </div>

              <!-- By Match Duration -->
              <div v-if="stats.weaknessProfile.durationBuckets.length" class="mb-3.5 flex flex-col gap-2">
                <div class="text-[12px] font-medium text-[#a99e8e]">按对局时长分段</div>
                <div
                  v-for="b in stats.weaknessProfile.durationBuckets"
                  :key="b.label"
                  class="flex flex-col gap-1"
                >
                  <div class="num flex items-center justify-between text-[12px]">
                    <span class="truncate text-[#f5efe6]">
                      {{ b.label }} <span class="text-[#a99e8e]">· {{ b.games }}场</span>
                    </span>
                    <span
                      class="font-tech font-bold"
                      :class="b.isStrong ? 'text-[#52e0a8]' : b.isWeak ? 'text-[#fda4af]' : 'text-[#93c5fd]'"
                    >
                      {{ Math.round(b.winRate * 100) }}%{{ b.isWeak ? " ⚠" : "" }}
                    </span>
                  </div>
                  <div class="h-1.5 w-full overflow-hidden bg-[#221e19]">
                    <div
                      class="h-full"
                      :style="{
                        width: Math.round(b.winRate * 100) + '%',
                        backgroundColor: b.isStrong ? '#52e0a8' : b.isWeak ? '#d9778a' : '#7aa2f7',
                      }"
                    />
                  </div>
                </div>
              </div>

              <!-- By Enemy Composition Profile -->
              <div v-if="stats.weaknessProfile.enemyCompBuckets.length" class="flex flex-col gap-2">
                <div class="text-[12px] font-medium text-[#a99e8e]">按敌方阵容画像</div>
                <div
                  v-for="b in stats.weaknessProfile.enemyCompBuckets"
                  :key="b.label"
                  class="flex flex-col gap-1"
                >
                  <div class="num flex items-center justify-between text-[12px]">
                    <span class="truncate text-[#f5efe6]">
                      {{ b.label }} <span class="text-[#a99e8e]">· {{ b.games }}场</span>
                    </span>
                    <span
                      class="font-tech font-bold"
                      :class="b.isStrong ? 'text-[#52e0a8]' : b.isWeak ? 'text-[#fda4af]' : 'text-[#f0d9a0]'"
                    >
                      {{ Math.round(b.winRate * 100) }}%{{ b.isWeak ? " ⚠" : "" }}
                    </span>
                  </div>
                  <div class="h-1.5 w-full overflow-hidden bg-[#221e19]">
                    <div
                      class="h-full"
                      :style="{
                        width: Math.round(b.winRate * 100) + '%',
                        backgroundColor: b.isStrong ? '#52e0a8' : b.isWeak ? '#d9778a' : '#d8b46a',
                      }"
                    />
                  </div>
                </div>
              </div>
            </div>

            <!-- 2. Recent Top Champions -->
            <div v-if="stats && stats.topChampions.length > 0">
              <div class="mb-2.5 flex items-center justify-between border-b border-[#9a7b42]/35 pb-2">
                <h2 class="flex items-center gap-1.5 text-[14px] font-bold tracking-wider text-[#f0d9a0]">
                  <span class="diamond-rivet" />
                  <span>常用英雄</span>
                </h2>
                <span class="flex items-center gap-1 text-[12px] text-[#a99e8e]">
                  <Swords class="h-3 w-3 text-[#d8b46a]" />
                  <span>近 {{ stats.sampleGames }} 场 · 胜率/均分</span>
                </span>
              </div>

              <div class="flex flex-col gap-1.5">
                <div
                  v-for="ch in stats.topChampions"
                  :key="ch.championId"
                  class="chamfer-sm flex items-center gap-2 border border-[#9a7b42]/25 bg-[#191613] px-2.5 py-1.5"
                >
                  <img
                    v-if="matchesStore.championMeta(ch.championId)?.iconUrl"
                    :src="matchesStore.championMeta(ch.championId)!.iconUrl"
                    loading="lazy"
                    decoding="async"
                    class="h-7 w-7 shrink-0 border border-[#9a7b42]/50 object-cover"
                  />
                  <div class="min-w-0 flex-1">
                    <div class="truncate text-[13px] font-semibold text-[#f5efe6]">
                      {{ matchesStore.championMeta(ch.championId)?.name ?? ("#" + ch.championId) }}
                    </div>
                    <div class="font-tech text-[12px] text-[#a99e8e]">
                      {{ ch.avgKills.toFixed(1) }}/{{ ch.avgDeaths.toFixed(1) }}/{{ ch.avgAssists.toFixed(1) }}
                    </div>
                  </div>
                  <div class="num text-right">
                    <div
                      class="font-tech text-[12.5px] leading-tight font-bold"
                      :class="
                        ch.wins / ch.games >= 0.55
                          ? 'text-[#f0d9a0]'
                          : ch.wins / ch.games <= 0.45
                            ? 'text-[#fda4af]'
                            : 'text-[#93c5fd]'
                      "
                    >
                      {{ Math.round((ch.wins / ch.games) * 100) }}%
                    </div>
                    <div class="text-[12px] text-[#a99e8e]">{{ ch.wins }}胜{{ ch.losses }}负</div>
                  </div>
                  <div
                    class="font-display num w-8 text-right text-[13px] font-bold"
                    :class="singleMatchScoreColor(ch.avgScore)"
                  >
                    {{ formatSingleScore(ch.avgScore) }}
                  </div>
                </div>
              </div>
            </div>

            <!-- 3. Recent Teammates (2-col Compact Chamfered Cards) -->
            <div v-if="stats && stats.recentTeammates.length > 0">
              <div class="mb-2.5 flex items-center justify-between border-b border-[#9a7b42]/35 pb-2">
                <h2 class="flex items-center gap-1.5 text-[14px] font-bold tracking-wider text-[#f0d9a0]">
                  <span class="diamond-rivet" />
                  <span>近期同队战绩</span>
                </h2>
                <span class="text-[12px] text-[#a99e8e]">同模式 ≥2 场</span>
              </div>

              <div class="grid grid-cols-2 gap-2">
                <button
                  v-for="mate in stats.recentTeammates"
                  :key="mate.puuid"
                  type="button"
                  class="chamfer-sm flex min-w-0 cursor-pointer flex-col justify-between border border-[#9a7b42]/30 bg-[#191613] px-2.5 py-2 text-left transition-colors hover:border-[#d8b46a]/65 hover:bg-[#241d13]"
                  :title="(mate.gameName || mate.puuid.slice(0, 8)) + (mate.tagLine ? '#' + mate.tagLine : '') + ' · 点击查看战绩'"
                  @click="rightSubView = 'matches'; matchesStore.openPlayerTab(mate)"
                >
                  <div class="truncate text-[13px] font-semibold text-[#f5efe6]">
                    {{ mate.gameName || mate.puuid.slice(0, 8) }}
                  </div>
                  <div class="mt-1 flex items-baseline justify-between gap-1">
                    <span
                      class="font-tech text-[15px] leading-none font-bold"
                      :class="
                        mate.wins / mate.games >= 0.55
                          ? 'text-[#f0d9a0]'
                          : mate.wins / mate.games <= 0.45
                            ? 'text-[#fda4af]'
                            : 'text-[#7aa2f7]'
                      "
                    >
                      {{ Math.round((mate.wins / mate.games) * 100) }}%
                    </span>
                    <span class="num truncate text-[12px] text-[#a99e8e]">
                      {{ mate.wins }}胜{{ mate.losses }}负
                    </span>
                  </div>
                </button>
              </div>
            </div>
          </template>

          <!-- Empty Dossier Fallback -->
          <div v-else class="flex flex-col items-center justify-center py-10 text-center">
            <span class="diamond-rivet mb-2.5 opacity-70" />
            <div class="text-[12.5px] font-semibold text-[#f0d9a0]">战术诊断档案待生成</div>
            <p class="mt-1 text-[12px] leading-relaxed text-[#a99e8e]">
              同步有效对局后将自动归因结构弱点、常用英雄与同队车队胜率。
            </p>
          </div>
        </div>
      </aside>
    </section>
  </div>
</template>

<style scoped>
.history-page {
  container: history / inline-size;
}
.player-summary {
  display: grid;
  grid-template-columns: minmax(180px, 1fr) minmax(276px, 1.6fr) minmax(242px, 1.1fr) 104px;
  align-items: center;
  gap: 10px;
  min-height: 88px;
  padding: 8px 14px;
  background: linear-gradient(105deg, #211b13, #13110f 32%, #13110f 76%, #1c1811);
  color: #c2b7a7;
  font-size: 13px;
  white-space: nowrap;
}
.overview-metrics {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  text-align: center;
  border-inline: 1px solid #9a7b424d;
}
.overview-metrics dd {
  font-size: 24px;
  font-weight: 700;
  line-height: 1.28;
}
.overview-metrics span {
  font-size: 12px;
}
.history-toolbar .mac-segmented button {
  min-height: 30px;
  padding-inline: 14px;
  font-size: 13px;
}
.history-content {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 14px;
  align-items: start;
}
.history-content.show-analysis {
  grid-template-columns: minmax(0, 1fr) minmax(285px, 31%);
}
@container history (width < 1220px) {
  .history-content:not(.show-analysis) .diagnostics {
    display: none;
  }
}
@container history (width >= 1220px) {
  .history-content.with-stats {
    grid-template-columns: minmax(0, 1fr) 310px;
  }
}
@container history (width < 864px) {
  .player-summary {
    grid-template-columns: minmax(185px, 1fr) 1.4fr;
    white-space: normal;
  }
  .history-content.show-analysis {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
