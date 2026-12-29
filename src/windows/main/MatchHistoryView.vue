<script setup lang="ts">
import { computed, defineAsyncComponent, onUnmounted, ref, watch } from "vue";
import { useAppStore } from "@/stores/app";
import { useMatchesStore } from "@/stores/matches";
import MatchRowCard from "@/components/MatchRowCard.vue";
import DuoChemistryPanel from "@/components/DuoChemistryPanel.vue";

const AnnualReportModal = defineAsyncComponent(
  () => import("@/components/AnnualReportModal.vue")
);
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
  Layers,
  ChevronLeft,
  ChevronRight,
} from "lucide-vue-next";

const appStore = useAppStore();
const matchesStore = useMatchesStore();

const noteDraft = ref("");
const noteSavedFlash = ref(false);
const rightSubView = ref<"matches" | "chemistry">("matches");
const showAnnualReport = ref(false);
const annualReportYear = new Date().getFullYear();

const overview = computed(() => matchesStore.currentOverview);
const player = computed(() => matchesStore.activeTab);
const stats = computed(() => overview.value?.profileStats ?? null);
const isRankedView = computed(() => matchesStore.queueFilter === "ranked");
const uiState = computed(() => matchesStore.currentUiState);

// Client-side pagination keeps DOM tiny (~20 cards) for 60fps window resize even with 500 collected games!
const totalLoadedMatches = computed(() => overview.value?.matches.length ?? 0);
const totalPages = computed(() => Math.max(1, Math.ceil(totalLoadedMatches.value / uiState.value.pageSize)));
const safePage = computed(() => Math.min(uiState.value.page, totalPages.value));
const pagedMatches = computed(() => {
  const list = overview.value?.matches ?? [];
  const start = (safePage.value - 1) * uiState.value.pageSize;
  return list.slice(start, start + uiState.value.pageSize);
});

let noteFlashTimer: ReturnType<typeof setTimeout> | null = null;

watch(
  [() => player.value?.puuid, () => overview.value?.playerNote],
  ([nextPuuid, val], oldVal) => {
    const prevPuuid = oldVal?.[0];
    noteDraft.value = val ?? "";
    if (nextPuuid !== prevPuuid) {
      noteSavedFlash.value = false;
      if (noteFlashTimer !== null) {
        clearTimeout(noteFlashTimer);
        noteFlashTimer = null;
      }
    }
  },
  { immediate: true }
);

watch(player, (next) => {
  if (!next && rightSubView.value === "chemistry") {
    rightSubView.value = "matches";
  }
});

const sourceLabel = computed(() => {
  switch (appStore.connection.source) {
    case "wegame-process":
      return "WeGame 进程";
    case "ux-log":
      return "ClientUx 日志";
    case "lockfile":
      return "Lockfile";
    default:
      return "未连接";
  }
});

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

const mmrGauge = computed(() => {
  const mmr = overview.value?.haidouMmr;
  if (!mmr?.available || typeof mmr.estimatedScore !== "number" || !Number.isFinite(mmr.estimatedScore)) {
    return {
      available: false,
      dashArray: `0 ${MMR_ARC_LENGTH.toFixed(1)}`,
      knobX: 18,
      knobY: 90,
      confidenceLabel: "非官方",
      confidenceCls: "border-[#9a7b42]/35 bg-[#191613] text-[#a99e8e]",
    };
  }
  // 与后端 src-tauri/src/lcu/matches.rs numeric_to_tier_label 真实量程 [400, 3800] 同源
  const progress = Math.min(0.96, Math.max(0.06, (mmr.estimatedScore - 400) / 3400));
  const filled = progress * MMR_ARC_LENGTH;
  const angle = Math.PI * (1 - progress);
  const knobX = 90 + 72 * Math.cos(angle);
  const knobY = 90 - 72 * Math.sin(angle);

  let confidenceLabel = "低置信";
  let confidenceCls = "border-[#fdba74]/45 bg-[#fdba74]/12 text-[#fdba74]";
  if (mmr.confidenceLevel === "high") {
    confidenceLabel = "高置信";
    confidenceCls = "border-[#52e0a8]/45 bg-[#52e0a8]/12 text-[#52e0a8]";
  } else if (mmr.confidenceLevel === "medium") {
    confidenceLabel = "中置信";
    confidenceCls = "border-[#7aa2f7]/45 bg-[#7aa2f7]/12 text-[#93c5fd]";
  }

  return {
    available: true,
    dashArray: `${filled.toFixed(1)} ${MMR_ARC_LENGTH.toFixed(1)}`,
    knobX: Number(knobX.toFixed(1)),
    knobY: Number(knobY.toFixed(1)),
    confidenceLabel,
    confidenceCls,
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

function toggleExpand(gameId: number) {
  matchesStore.setExpandedGame(uiState.value.expandedGameId === gameId ? null : gameId);
}

function switchQueue(q: QueueFilter) {
  matchesStore.setQueueFilter(q);
}

async function commitNote() {
  if (!player.value) return;
  const targetPuuid = player.value.puuid;
  const trimmed = noteDraft.value.trim();
  const prev = (overview.value?.playerNote ?? "").trim();
  if (trimmed === prev) return;
  try {
    await matchesStore.savePlayerNote(targetPuuid, trimmed);
    if (player.value?.puuid !== targetPuuid) return;
    noteSavedFlash.value = true;
    if (noteFlashTimer !== null) clearTimeout(noteFlashTimer);
    noteFlashTimer = setTimeout(() => {
      noteSavedFlash.value = false;
      noteFlashTimer = null;
    }, 1800);
  } catch {
    // Keep draft editable if save failed
  }
}

onUnmounted(() => {
  if (noteFlashTimer !== null) {
    clearTimeout(noteFlashTimer);
    noteFlashTimer = null;
  }
});
</script>

<template>
  <div class="mx-auto flex max-w-[1440px] flex-col gap-3">
    <!-- TOP PANORAMIC SUMMONER COMMAND BANNER (Obsidian Gilded Blueprint) -->
    <section class="gilded-frame chamfer-lg shrink-0">
      <div class="chamfer-lg relative grid grid-cols-1 gap-4 bg-[#13110f] px-4 py-3.5 md:grid-cols-12 xl:grid-cols-12 xl:items-center xl:px-5">
        <!-- Corner 6px Rotated Diamond Rivets -->
        <span class="diamond-rivet pointer-events-none absolute top-2 left-2.5" />
        <span class="diamond-rivet pointer-events-none absolute top-2 right-2.5" />
        <span class="diamond-rivet pointer-events-none absolute bottom-2 left-2.5 opacity-60" />
        <span class="diamond-rivet pointer-events-none absolute bottom-2 right-2.5 opacity-60" />

        <!-- LEFT 4 COLS (7 COLS on md..lg): Summoner Identity + Audit/Fun Badges + SQLite Note -->
        <div class="flex min-w-0 flex-col gap-2.5 md:col-span-7 md:border-r md:border-[#9a7b42]/30 md:pr-4 xl:col-span-4">
          <div class="flex items-start gap-3">
            <!-- Chamfered Gilded Avatar Crest + Lv Badge -->
            <div class="relative shrink-0 pb-1.5">
              <div class="gilded-frame-gold chamfer-md h-[66px] w-[66px]">
                <div class="chamfer-md grid h-full w-full place-items-center overflow-hidden bg-[#191613] text-[15px] font-bold text-[#f0d9a0]">
                  <img
                    v-if="player && player.profileIconId > 0"
                    :src="matchesStore.profileIconUrl(player.profileIconId)"
                    :alt="player.gameName"
                    class="h-full w-full object-cover"
                  />
                  <span v-else-if="player">{{ (player.gameName || "玩家").slice(0, 2) }}</span>
                  <RefreshCw
                    v-else-if="appStore.connection.connected"
                    class="h-5 w-5 animate-spin text-[#d8b46a]"
                    aria-hidden="true"
                  />
                  <Unplug
                    v-else
                    class="h-5 w-5 text-[#a99e8e]"
                    aria-hidden="true"
                  />
                </div>
              </div>
              <div
                v-if="player && player.summonerLevel > 0"
                class="font-tech absolute -bottom-0.5 left-1/2 -translate-x-1/2 whitespace-nowrap border border-[#d8b46a] bg-[#0b0a09] px-1.5 py-0.5 text-[10px] leading-none font-bold text-[#f0d9a0]"
              >
                Lv.{{ player.summonerLevel }}
              </div>
            </div>

            <!-- Name, TagLine, Main Tier, Region & Source -->
            <div class="flex min-w-0 flex-1 flex-col gap-1">
              <div class="flex flex-wrap items-center gap-1.5">
                <h1 class="truncate text-[18px] leading-tight font-bold tracking-wide text-[#f5efe6]">
                  <template v-if="player">
                    {{ player.gameName || player.puuid.slice(0, 10) }}
                  </template>
                  <template v-else-if="appStore.connection.connected">正在同步召唤师信息…</template>
                  <template v-else>等待客户端连接</template>
                </h1>
                <span
                  v-if="player?.tagLine"
                  class="font-tech text-[12px] font-medium text-[#a99e8e]"
                >
                  #{{ player.tagLine }}
                </span>
                <span
                  v-if="overview"
                  class="chamfer-sm inline-flex items-center whitespace-nowrap border px-2 py-0.5 text-[11px] font-bold"
                  :class="tierBadge(overview.evaluation.mainTier, overview.evaluation.confidence).cls"
                  :title="
                    overview.evaluation.shrunkScore !== null
                      ? '近 ' + overview.evaluation.sampleCount + ' 场纯表现综合分 ' + formatAggregateScore(overview.evaluation.shrunkScore) + (overview.evaluation.scoreCiHalf ? ' (±' + overview.evaluation.scoreCiHalf.toFixed(2) + ')' : '')
                      : '有效样本不足 5 场'
                  "
                >
                  {{ tierBadge(overview.evaluation.mainTier, overview.evaluation.confidence).label }}
                </span>
              </div>

              <div class="flex flex-wrap items-center gap-1.5 text-[11px] text-[#a99e8e]">
                <span v-if="appStore.connection.sgpRegion" class="font-medium text-[#d8b46a]">
                  {{ appStore.connection.sgpRegion }}
                </span>
                <span v-if="appStore.connection.sgpRegion" class="text-[#a99e8e]">·</span>
                <span>{{ sourceLabel }}</span>
              </div>

              <!-- Audit & Evaluation Badges -->
              <div v-if="overview" class="mt-0.5 flex flex-wrap items-center gap-1">
                <span
                  v-if="overview.evaluation.winContrastSuffix"
                  class="inline-flex items-center whitespace-nowrap border border-[#9a7b42]/40 bg-[#191613] px-1.5 py-0.5 text-[10.5px] font-medium text-[#f5efe6]"
                >
                  {{ overview.evaluation.winContrastSuffix }}
                </span>
                <span
                  v-if="overview.evaluation.momentumTag"
                  class="inline-flex items-center whitespace-nowrap border px-1.5 py-0.5 text-[10.5px] font-medium"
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
                  class="inline-flex items-center whitespace-nowrap border border-[#d8b46a]/45 bg-[#241d13] px-1.5 py-0.5 text-[10.5px] font-medium text-[#f0d9a0]"
                >
                  {{ overview.evaluation.partyRoleTag }}
                </span>
                <span
                  v-if="overview.evaluation.isHunzi && overview.evaluation.mainTier !== 'tierD'"
                  class="inline-flex items-center whitespace-nowrap border border-[#fdba74]/50 bg-[#fdba74]/14 px-1.5 py-0.5 text-[10.5px] font-medium text-[#fdba74]"
                  :title="overview.evaluation.hunziReason || '核心产出与参团均显著偏低且低死挂机 OB'"
                >
                  划水警告
                </span>
                <span
                  v-if="overview.evaluation.flashAudit.suspicious"
                  class="inline-flex items-center gap-1 whitespace-nowrap border border-[#d9778a]/55 bg-[#d9778a]/15 px-1.5 py-0.5 text-[10.5px] font-medium text-[#fda4af]"
                  :title="'近 ' + overview.evaluation.flashAudit.flashGames + ' 场含闪现对局中 D 键 ' + overview.evaluation.flashAudit.flashOnD + ' 场 / F 键 ' + overview.evaluation.flashAudit.flashOnF + ' 场'"
                >
                  <Zap class="h-3 w-3 shrink-0" />
                  闪现位异常
                </span>
                <span
                  v-if="overview.evaluation.confidence === 'low'"
                  class="num whitespace-nowrap border border-dashed border-[#9a7b42]/50 bg-[#191613] px-1.5 py-0.5 text-[10.5px] text-[#a99e8e]"
                >
                  低置信 · {{ overview.evaluation.sampleCount }}场
                </span>
                <span
                  v-if="overview.evaluation.lcuDegradedGames > 0"
                  class="num whitespace-nowrap border border-[#fdba74]/40 bg-[#fdba74]/12 px-1.5 py-0.5 text-[10.5px] text-[#fdba74]"
                >
                  LCU 降级 ×{{ overview.evaluation.lcuDegradedGames }}
                </span>
              </div>
            </div>
          </div>

          <!-- ALL Triggered Personality / Fun Tags (Zero limit!) -->
          <div
            v-if="stats && stats.funTags && stats.funTags.length > 0"
            class="flex flex-wrap items-center gap-1"
          >
            <span
              v-for="tag in stats.funTags"
              :key="tag.id"
              class="inline-flex cursor-help items-center gap-1 whitespace-nowrap border px-1.5 py-0.5 text-[10.5px] font-medium"
              :class="funTagChipClass(tag.tone)"
              :title="tag.detail"
            >
              <span class="h-1.5 w-1.5 shrink-0 rotate-45" :class="funTagDotClass(tag.tone)" />
              <span>{{ tag.label }}</span>
            </span>
          </div>

          <!-- Compact Embedded SQLite Player Note -->
          <div v-if="player" class="flex items-center gap-2 border border-[#9a7b42]/30 bg-[#191613] px-2.5 py-1 focus-within:border-[#d8b46a]/65 chamfer-sm">
            <StickyNote class="h-3.5 w-3.5 shrink-0 text-[#d8b46a]" />
            <input
              v-model="noteDraft"
              type="text"
              placeholder="本地备注 (SQLite)：记录打法特征，回车保存..."
              class="h-6 min-w-0 flex-1 bg-transparent text-[11.5px] text-[#f5efe6] placeholder-[#a99e8e] outline-none"
              @keydown.enter="($event.target as HTMLInputElement).blur()"
              @blur="commitNote"
            />
            <span v-if="noteSavedFlash" class="shrink-0 whitespace-nowrap text-[10.5px] font-semibold text-[#52e0a8]">
              已保存
            </span>
          </div>
        </div>

        <!-- CENTER 5 COLS (Full-width Row 2 on md..lg): Semi-Circular SVG Haidou MMR Arc Gauge + Aggregate Score + 5 Core Metrics -->
        <div class="flex min-w-0 flex-col gap-3 sm:flex-row sm:items-center md:order-3 md:col-span-12 md:border-t md:border-[#9a7b42]/25 md:pt-3 xl:order-none xl:col-span-5 xl:border-t-0 xl:border-r xl:border-[#9a7b42]/30 xl:pt-0 xl:pr-4">
          <!-- Semi-Circular Gilded Arc Gauge (Haidou MMR) -->
          <div
            class="flex w-full shrink-0 flex-col items-center sm:w-[154px]"
            :title="
              overview?.haidouMmr?.available
                ? '近' + overview.haidouMmr.validKiwiGames + '局 · ' + overview.haidouMmr.rankedAnchors + '锚点' + (overview.haidouMmr.prevSeasonAnchors ? '(含' + overview.haidouMmr.prevSeasonAnchors + '往季)' : '') + ((overview.haidouMmr.partyGamePct ?? 0) >= 40 ? ' · 组排' + Math.round(overview.haidouMmr.partyGamePct ?? 0) + '%' : '') + (overview.haidouMmr.reason ? '\n' + overview.haidouMmr.reason : '')
                : (overview?.haidouMmr?.reason || '需同步海克斯大乱斗对局后反推')
            "
          >
            <div class="relative flex h-[92px] w-[154px] flex-col items-center justify-end">
              <svg viewBox="0 0 180 105" class="h-[90px] w-[154px] overflow-visible">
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

              <div class="pointer-events-none absolute inset-0 flex flex-col items-center justify-end pb-0.5">
                <span class="text-[10px] font-medium tracking-wider text-[#d8b46a]">预估海斗隐藏分</span>
                <div class="mt-0.5 flex items-baseline gap-1">
                  <template v-if="mmrGauge.available && overview?.haidouMmr">
                    <span class="font-display num text-[25px] leading-none font-bold text-[#f5efe6]">
                      {{ overview.haidouMmr.estimatedScore }}
                    </span>
                    <span
                      v-if="overview.haidouMmr.confidenceHalfWidth != null"
                      class="font-tech text-[11px] font-semibold text-[#d8b46a]"
                    >
                      ±{{ overview.haidouMmr.confidenceHalfWidth }}
                    </span>
                  </template>
                  <span v-else class="font-display text-[22px] leading-none font-bold text-[#a99e8e]">—</span>
                </div>
              </div>
            </div>

            <!-- MMR Tier Capsule + Confidence + Sample Details -->
            <div class="mt-1 flex flex-wrap items-center justify-center gap-1 text-[10px]">
              <span
                v-if="mmrGauge.available && overview?.haidouMmr?.tierLabel"
                class="whitespace-nowrap border border-[#c084fc]/45 bg-[#1e132b] px-1.5 py-0.5 font-semibold text-[#e9d5ff]"
              >
                {{ overview.haidouMmr.tierLabel }}
              </span>
              <span
                v-else-if="!mmrGauge.available"
                class="whitespace-nowrap border border-dashed border-[#9a7b42]/45 bg-[#191613] px-1.5 py-0.5 font-semibold text-[#a99e8e]"
              >
                锚点不足
              </span>
              <span
                class="whitespace-nowrap border px-1.5 py-0.5 font-semibold"
                :class="mmrGauge.confidenceCls"
              >
                {{ mmrGauge.confidenceLabel }}
              </span>
            </div>
            <div class="num mt-1 max-w-[154px] truncate text-center text-[10px] text-[#a99e8e]">
              <template v-if="mmrGauge.available && overview?.haidouMmr">
                近{{ overview.haidouMmr.validKiwiGames }}局 · {{ overview.haidouMmr.rankedAnchors }}锚点<template v-if="overview.haidouMmr.prevSeasonAnchors">(含{{ overview.haidouMmr.prevSeasonAnchors }}往季)</template><template v-if="(overview.haidouMmr.partyGamePct ?? 0) >= 40"> · 组排{{ Math.round(overview.haidouMmr.partyGamePct ?? 0) }}%</template>
              </template>
              <template v-else>{{ overview?.haidouMmr?.reason || "锚点不足 · 暂无海斗样本" }}</template>
            </div>
          </div>

          <!-- Right Sub-Column: Aggregate Score Header + 5 KPI Cards + Side/Ranked Meta Row -->
          <div class="flex min-w-0 flex-1 flex-col gap-2">
            <!-- Aggregate Score Header -->
            <div class="flex flex-wrap items-center justify-between gap-1.5 border-b border-[#9a7b42]/25 pb-1.5">
              <div
                class="flex items-baseline gap-2"
                :title="
                  overview?.evaluation.shrunkScore !== null && overview?.evaluation.shrunkScore !== undefined
                    ? '纯表现分（10分制，基准 7.00）· 原始稳健均值 ' + formatAggregateScore(overview.evaluation.rawWeightedScore) + (overview.evaluation.scoreCiHalf ? ' · 90% 置信区间 ±' + overview.evaluation.scoreCiHalf.toFixed(2) : '')
                    : '有效对局不足 5 场'
                "
              >
                <span class="text-[11px] text-[#a99e8e]">
                  {{ stats && stats.sampleGames > 0 ? `近 ${stats.sampleGames} 场综合评分` : "综合评分" }}
                </span>
                <span
                  class="font-display num text-[22px] leading-none font-bold"
                  :class="aggregateScoreColor(overview?.evaluation.shrunkScore)"
                >
                  {{ formatAggregateScore(overview?.evaluation.shrunkScore) }}
                </span>
              </div>

              <div class="font-tech flex flex-wrap items-center gap-1.5 text-[10px]">
                <span
                  v-if="mmrGauge.available && overview?.haidouMmr?.performanceDelta && overview.haidouMmr.performanceDelta !== 0"
                  class="whitespace-nowrap border px-1.5 py-0.5 font-semibold"
                  :class="
                    overview.haidouMmr.performanceDelta > 0
                      ? 'border-[#d8b46a]/45 bg-[#d8b46a]/15 text-[#f0d9a0]'
                      : 'border-[#d9778a]/45 bg-[#d9778a]/15 text-[#fda4af]'
                  "
                >
                  {{ overview.haidouMmr.performanceDelta > 0 ? "+" : "" }}{{ overview.haidouMmr.performanceDelta }} 表现修正
                </span>
                <span v-if="stats && stats.sampleGames > 0" class="whitespace-nowrap text-[#a99e8e]">
                  有效 {{ stats.sampleGames }} 局
                </span>
              </div>
            </div>

            <!-- 5 Core Metric Chamfered Mini-Cards -->
            <div class="grid grid-cols-5 gap-1.5 text-center">
              <!-- Win Rate -->
              <div
                class="chamfer-sm border border-[#9a7b42]/25 bg-[#191613] px-1 py-1.5"
                :title="
                  stats && stats.sampleGames > 0 && winRatePct !== null
                    ? '近 ' + stats.sampleGames + ' 场胜率 ' + winRatePct + '% · ' + stats.wins + '胜 ' + stats.losses + '负'
                    : '暂无有效对局样本'
                "
              >
                <div class="text-[10px] text-[#a99e8e]">胜率</div>
                <div
                  class="font-tech mt-0.5 text-[14px] leading-tight font-bold xl:text-[15px]"
                  :class="
                    winRatePct === null
                      ? 'text-[#a99e8e]'
                      : winRatePct >= 55
                        ? 'text-[#7aa2f7]'
                        : winRatePct <= 45
                          ? 'text-[#fda4af]'
                          : 'text-[#f5efe6]'
                  "
                >
                  {{ winRatePct !== null ? winRatePct + "%" : "—" }}
                </div>
                <div class="num mt-0.5 truncate text-[9.5px] text-[#a99e8e]">
                  <template v-if="stats && stats.sampleGames > 0">{{ stats.wins }}胜 {{ stats.losses }}负</template>
                  <template v-else>—</template>
                </div>
              </div>

              <!-- Avg KDA -->
              <div
                class="chamfer-sm border border-[#9a7b42]/25 bg-[#191613] px-1 py-1.5"
                :title="
                  stats && stats.sampleGames > 0
                    ? '场均 KDA ' + stats.kdaRatio.toFixed(2) + ' · ' + stats.avgKills.toFixed(1) + ' / ' + stats.avgDeaths.toFixed(1) + ' / ' + stats.avgAssists.toFixed(1)
                    : '暂无有效对局样本'
                "
              >
                <div class="text-[10px] text-[#a99e8e]">场均KDA</div>
                <div class="font-tech mt-0.5 text-[14px] leading-tight font-bold text-[#f5efe6] xl:text-[15px]">
                  {{ stats && stats.sampleGames > 0 ? stats.kdaRatio.toFixed(2) : "—" }}
                </div>
                <div class="num mt-0.5 truncate text-[9.5px] text-[#d8b46a]">
                  <template v-if="stats && stats.sampleGames > 0">
                    {{ stats.avgKills.toFixed(1) }}/{{ stats.avgDeaths.toFixed(1) }}/{{ stats.avgAssists.toFixed(1) }}
                  </template>
                  <template v-else>—</template>
                </div>
              </div>

              <!-- Kill Participation -->
              <div
                class="chamfer-sm border border-[#9a7b42]/25 bg-[#191613] px-1 py-1.5"
                :title="
                  stats && stats.sampleGames > 0
                    ? '近 ' + stats.sampleGames + ' 场平均参团率 ' + stats.avgKpPct.toFixed(1) + '%'
                    : '暂无有效对局样本'
                "
              >
                <div class="text-[10px] text-[#a99e8e]">参团率</div>
                <div class="font-tech mt-0.5 text-[14px] leading-tight font-bold text-[#f5efe6] xl:text-[15px]">
                  {{ stats && stats.sampleGames > 0 ? stats.avgKpPct.toFixed(1) + "%" : "—" }}
                </div>
                <div class="mt-0.5 truncate text-[9.5px] text-[#a99e8e]">
                  {{ stats && stats.sampleGames > 0 ? "平均参团" : "—" }}
                </div>
              </div>

              <!-- Damage Share (+ Tank Share sub-line) -->
              <div
                class="chamfer-sm border border-[#9a7b42]/25 bg-[#191613] px-1 py-1.5"
                :title="
                  stats && stats.sampleGames > 0
                    ? '平均伤害占比 ' + stats.avgDmgSharePct.toFixed(1) + '% · 平均承伤占比 ' + stats.avgTankSharePct.toFixed(1) + '%'
                    : '暂无有效对局样本'
                "
              >
                <div class="text-[10px] text-[#a99e8e]">伤害占比</div>
                <div class="font-tech mt-0.5 text-[14px] leading-tight font-bold text-[#f0d9a0] xl:text-[15px]">
                  {{ stats && stats.sampleGames > 0 ? stats.avgDmgSharePct.toFixed(1) + "%" : "—" }}
                </div>
                <div class="num mt-0.5 truncate text-[9.5px] text-[#a99e8e]">
                  <template v-if="stats && stats.sampleGames > 0">承伤 {{ stats.avgTankSharePct.toFixed(1) }}%</template>
                  <template v-else>—</template>
                </div>
              </div>

              <!-- Gold Share -->
              <div
                class="chamfer-sm border border-[#9a7b42]/25 bg-[#191613] px-1 py-1.5"
                :title="
                  stats && stats.sampleGames > 0
                    ? '近 ' + stats.sampleGames + ' 场平均经济占比 ' + stats.avgGoldSharePct.toFixed(1) + '%'
                    : '暂无有效对局样本'
                "
              >
                <div class="text-[10px] text-[#a99e8e]">经济占比</div>
                <div class="font-tech mt-0.5 text-[14px] leading-tight font-bold text-[#f5efe6] xl:text-[15px]">
                  {{ stats && stats.sampleGames > 0 ? stats.avgGoldSharePct.toFixed(1) + "%" : "—" }}
                </div>
                <div class="mt-0.5 truncate text-[9.5px] text-[#a99e8e]">
                  {{ stats && stats.sampleGames > 0 ? "资源占比" : "—" }}
                </div>
              </div>
            </div>

            <!-- Dedicated Win/Loss + Side Distribution (with Hover Details) + Ranked CS/Vision Row -->
            <div
              v-if="stats && stats.sampleGames > 0"
              class="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 border-t border-[#9a7b42]/20 pt-1 text-[10.5px] text-[#a99e8e]"
            >
              <div class="flex flex-wrap items-center gap-3">
                <span class="num inline-flex items-center gap-1">
                  <span>胜负</span>
                  <strong class="font-semibold text-[#f5efe6]">{{ stats.wins }}胜 {{ stats.losses }}负</strong>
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
          </div>
        </div>

        <!-- RIGHT 3 COLS (5 COLS on md..lg): Gilded Annual Report CTA + Solo / Flex Rank Cards -->
        <div class="flex min-w-0 flex-col gap-2 md:order-2 md:col-span-5 md:self-center xl:order-none xl:col-span-3">
          <!-- On-Demand KIWI Annual Report Entry (Zero idle cost until clicked) -->
          <div
            v-if="player && player.puuid"
            class="gilded-frame-gold chamfer-md"
          >
            <button
              type="button"
              class="cta-gold-surface chamfer-md flex w-full cursor-pointer items-center justify-between gap-2 px-3.5 py-2.5 text-left transition-colors"
              @click="showAnnualReport = true"
            >
              <div class="min-w-0">
                <div class="flex items-center gap-1.5 text-[12px] font-bold tracking-wide text-[#f0d9a0]">
                  <Sparkles class="h-3.5 w-3.5 shrink-0 text-[#d8b46a]" />
                  <span class="truncate">生成 {{ annualReportYear }} 海斗年度报告</span>
                </div>
                <div class="mt-0.5 text-[10px] text-[#d8b46a]">13 屏典藏战报 · 导出长图 →</div>
              </div>
              <svg class="h-6 w-6 shrink-0 text-[#f0d9a0]" viewBox="0 0 28 28" fill="none">
                <polygon
                  points="14,2 25,8 25,20 14,26 3,20 3,8"
                  stroke="#F0D9A0"
                  stroke-width="1.4"
                  fill="#D8B46A"
                  fill-opacity="0.16"
                />
                <path
                  d="M14 8v11M9.5 14.5L14 19l4.5-4.5"
                  stroke="#F0D9A0"
                  stroke-width="1.7"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              </svg>
            </button>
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
              <div class="flex items-center justify-between gap-1 text-[10px] text-[#a99e8e]">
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
                <span v-else class="text-[11.5px] font-medium text-[#a99e8e]">未定级</span>
              </div>
              <div class="num mt-0.5 truncate text-[10px] text-[#a99e8e]">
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
              <div class="flex items-center justify-between gap-1 text-[10px] text-[#a99e8e]">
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
                <span v-else class="text-[11.5px] font-medium text-[#a99e8e]">未定级</span>
              </div>
              <div class="num mt-0.5 truncate text-[10px] text-[#a99e8e]">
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
        </div>
      </div>
    </section>

    <!-- MIDDLE CONTROLS STRIP: Queue Filter + SubView Switch + Storage/Sync Actions -->
    <section class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex flex-wrap items-center gap-2">
        <div class="mac-segmented chamfer-sm" role="tablist" aria-label="对局模式筛选">
          <button
            v-for="q in [
              { id: 'kiwi' as QueueFilter, label: '海克斯大乱斗 · KIWI' },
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

        <div class="mac-segmented chamfer-sm" role="tablist" aria-label="战绩视图切换">
          <button
            type="button"
            role="tab"
            :aria-selected="rightSubView === 'matches'"
            class="whitespace-nowrap"
            :class="rightSubView === 'matches' ? 'is-active' : ''"
            @click="rightSubView = 'matches'"
          >
            对局列表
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
            车队化学反应
          </button>
        </div>
      </div>

      <div class="flex flex-wrap items-center gap-1.5 text-[11.5px]">
        <span
          v-if="overview"
          class="chamfer-sm num whitespace-nowrap border border-[#9a7b42]/30 bg-[#13110f] px-2.5 py-1 text-[#a99e8e]"
        >
          已存 <strong class="font-tech font-bold text-[#f5efe6]">{{ overview.totalStoredInQueue }}</strong> 场
        </span>
        <span
          v-if="overview"
          class="chamfer-sm whitespace-nowrap border px-2 py-1 text-[11px] font-medium"
          :class="
            overview.channelUsed === 'sgp'
              ? 'border-[#7aa2f7]/45 bg-[#7aa2f7]/12 text-[#93c5fd]'
              : overview.channelUsed === 'lcu-fallback'
                ? 'border-[#fdba74]/45 bg-[#fdba74]/12 text-[#fdba74]'
                : 'border-[#9a7b42]/35 bg-[#13110f] text-[#a99e8e]'
          "
        >
          {{ overview.channelUsed === "sgp" ? "SGP 全量" : overview.channelUsed === "lcu-fallback" ? "LCU 降级" : "本地缓存" }}
        </span>
        <button
          v-if="player"
          type="button"
          :title="
            !appStore.connection.connected
              ? '客户端已断开，重新启动英雄联盟客户端连接后即可深度收集'
              : '向更早历史深度收集最多 200 局（每页 40 局 × 5 页，自动持久化入 SQLite）'
          "
          class="chamfer-sm inline-flex h-[30px] cursor-pointer items-center gap-1.5 whitespace-nowrap border border-[#d8b46a]/45 bg-[#191613] px-3 text-[11.5px] font-medium text-[#f0d9a0] transition-colors hover:border-[#d8b46a]/75 hover:bg-[#241d13] disabled:cursor-not-allowed disabled:opacity-50"
          :disabled="!appStore.connection.connected || matchesStore.isCurrentLoading || matchesStore.isCurrentLoadingMore"
          @click="matchesStore.collectMoreMatches(5)"
        >
          <Layers class="h-3.5 w-3.5 text-[#d8b46a]" :class="matchesStore.isCurrentLoadingMore ? 'animate-pulse' : ''" />
          {{ matchesStore.isCurrentLoadingMore ? "收集中..." : "深度收集 +200" }}
        </button>
        <button
          v-if="player"
          type="button"
          :title="
            !appStore.connection.connected
              ? '客户端已断开，重新启动英雄联盟客户端连接后即可增量同步'
              : '从 SGP / LCU 增量同步最新战绩'
          "
          class="chamfer-sm inline-flex h-[30px] cursor-pointer items-center gap-1.5 whitespace-nowrap border border-[#d8b46a]/65 bg-[#241d13] px-3 text-[11.5px] font-semibold text-[#f5efe6] transition-colors hover:border-[#f0d9a0] hover:bg-[#2f2518] disabled:cursor-not-allowed disabled:opacity-50"
          :disabled="!appStore.connection.connected || matchesStore.isCurrentLoading"
          @click="matchesStore.refreshCurrent(true)"
        >
          <RefreshCw class="h-3.5 w-3.5 text-[#f0d9a0]" :class="matchesStore.isCurrentLoading ? 'animate-spin' : ''" />
          增量同步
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
        class="chamfer-sm inline-flex shrink-0 cursor-pointer items-center gap-1 whitespace-nowrap border border-[#d9778a]/55 bg-[#191613] px-2.5 py-1 text-[11px] font-semibold text-[#fda4af] hover:bg-[#d9778a]/20"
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

    <!-- SUBVIEW: 7:3 ASYMMETRIC SPLIT (Match Feed + Unified Tactical Dossier) -->
    <section v-else class="grid grid-cols-1 items-start gap-3.5 xl:grid-cols-10">
      <!-- LEFT 7 COLS: Match History Feed + Gilded Pagination Footer -->
      <div class="flex min-w-0 flex-col gap-2.5 xl:col-span-7">
        <!-- Loading State -->
        <div
          v-if="matchesStore.isCurrentLoading && (!overview || overview.matches.length === 0)"
          class="gilded-frame chamfer-md"
        >
          <div class="chamfer-md flex flex-col items-center justify-center bg-[#13110f] py-16 text-center">
            <RefreshCw class="mb-3 h-6 w-6 animate-spin text-[#d8b46a]" />
            <div class="text-[14px] font-semibold text-[#f5efe6]">正在通过 SGP / LCU 同步历史战绩...</div>
            <div class="mt-1 text-[12px] text-[#a99e8e]">首次同步将自动增量落库至本地 SQLite</div>
          </div>
        </div>

        <!-- Paginated Match History List -->
        <template v-else-if="overview && overview.matches.length > 0">
          <div class="flex flex-col gap-2">
            <MatchRowCard
              v-for="m in pagedMatches"
              :key="m.gameId"
              :match="m"
              :active-puuid="overview.puuid"
              :expanded="uiState.expandedGameId === m.gameId"
              @toggle="toggleExpand"
            />
          </div>

          <!-- Obsidian Gilded Pagination & Deep Collection Footer -->
          <div class="gilded-frame chamfer-sm">
            <div class="chamfer-sm flex flex-wrap items-center justify-between gap-2 bg-[#13110f] px-3.5 py-2 text-[12px]">
              <div class="flex flex-wrap items-center gap-2">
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
                <div class="ml-1 flex items-center gap-1 whitespace-nowrap text-[11.5px] text-[#a99e8e]">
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
                <span class="num whitespace-nowrap text-[11.5px] text-[#a99e8e]">
                  本地已存 <strong class="text-[#f5efe6]">{{ overview.totalStoredInQueue }}</strong> 场
                </span>
                <button
                  v-if="overview.canLoadMore || overview.matches.length < overview.totalStoredInQueue"
                  type="button"
                  :title="
                    !appStore.connection.connected
                      ? '客户端已断开，重新启动英雄联盟客户端连接后即可继续收集'
                      : '向更早历史分页收集最多 200 局'
                  "
                  class="chamfer-sm inline-flex h-7 cursor-pointer items-center gap-1.5 whitespace-nowrap border border-[#d8b46a]/50 bg-[#241d13] px-3 text-[11.5px] font-semibold text-[#f0d9a0] transition-colors hover:border-[#f0d9a0] hover:bg-[#2f2518] disabled:cursor-not-allowed disabled:opacity-50"
                  :disabled="!appStore.connection.connected || matchesStore.isCurrentLoadingMore || matchesStore.isCurrentLoading"
                  @click="matchesStore.collectMoreMatches(5)"
                >
                  <RefreshCw v-if="matchesStore.isCurrentLoadingMore" class="h-3.5 w-3.5 animate-spin text-[#f0d9a0]" />
                  <Download v-else class="h-3.5 w-3.5 text-[#d8b46a]" />
                  <span>{{ matchesStore.isCurrentLoadingMore ? "正在分页收集..." : "继续收集更多 (+200 局)" }}</span>
                </button>
                <span v-else class="whitespace-nowrap text-[11.5px] text-[#a99e8e]">已加载全部可用历史</span>
              </div>
            </div>
          </div>
        </template>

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
                  ? "客户端已完成进程与 WS 握手，正在等待当前召唤师资料就绪（通常 1~3 秒），也可点击右上角「刷新」立即重试。"
                  : appStore.connection.connected
                    ? "点击上方「增量同步」或「深度收集 +200」从 SGP / LCU 拉取真实历史战绩并落库至本地 SQLite。"
                    : player
                      ? "当前仅可浏览已落库的本地缓存战绩；重新启动英雄联盟客户端连接后即可拉取最新对局。"
                      : "请先启动英雄联盟客户端（支持 WeGame 管理员启动）。连接后会自动加载当前召唤师并支持顶部搜索任意玩家。"
              }}
            </p>
          </div>
        </div>
      </div>

      <!-- RIGHT 3 COLS: Unified Obsidian Gilded Tactical Dossier Panel -->
      <aside class="gilded-frame chamfer-lg min-w-0 xl:col-span-3">
        <div class="chamfer-lg flex flex-col gap-5 bg-[#13110f] p-4">
          <template v-if="hasDiagnosticContent">
            <!-- 1. Structural Weakness Diagnosis -->
            <div v-if="stats?.weaknessProfile">
              <div class="mb-2.5 flex items-center justify-between border-b border-[#9a7b42]/35 pb-2">
                <h2 class="flex items-center gap-1.5 text-[13px] font-bold tracking-wider text-[#f0d9a0]">
                  <span class="diamond-rivet" />
                  <span>结构弱点诊断</span>
                </h2>
                <span class="font-tech text-[10.5px] text-[#a99e8e]">近 {{ stats.weaknessProfile.sampleGames }} 场</span>
              </div>

              <!-- By Match Duration -->
              <div v-if="stats.weaknessProfile.durationBuckets.length" class="mb-3.5 flex flex-col gap-2">
                <div class="text-[10.5px] font-medium text-[#a99e8e]">按对局时长分段</div>
                <div
                  v-for="b in stats.weaknessProfile.durationBuckets"
                  :key="b.label"
                  class="flex flex-col gap-1"
                >
                  <div class="num flex items-center justify-between text-[11px]">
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
                <div class="text-[10.5px] font-medium text-[#a99e8e]">按敌方阵容画像</div>
                <div
                  v-for="b in stats.weaknessProfile.enemyCompBuckets"
                  :key="b.label"
                  class="flex flex-col gap-1"
                >
                  <div class="num flex items-center justify-between text-[11px]">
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
                <h2 class="flex items-center gap-1.5 text-[13px] font-bold tracking-wider text-[#f0d9a0]">
                  <span class="diamond-rivet" />
                  <span>常用英雄</span>
                </h2>
                <span class="flex items-center gap-1 text-[10.5px] text-[#a99e8e]">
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
                    <div class="truncate text-[12px] font-semibold text-[#f5efe6]">
                      {{ matchesStore.championMeta(ch.championId)?.name ?? ("#" + ch.championId) }}
                    </div>
                    <div class="font-tech text-[10.5px] text-[#a99e8e]">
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
                    <div class="text-[10px] text-[#a99e8e]">{{ ch.wins }}胜{{ ch.losses }}负</div>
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
                <h2 class="flex items-center gap-1.5 text-[13px] font-bold tracking-wider text-[#f0d9a0]">
                  <span class="diamond-rivet" />
                  <span>近期同队战绩</span>
                </h2>
                <span class="text-[10.5px] text-[#a99e8e]">同模式 ≥2 场</span>
              </div>

              <div class="grid grid-cols-2 gap-2">
                <button
                  v-for="mate in stats.recentTeammates"
                  :key="mate.puuid"
                  type="button"
                  class="chamfer-sm flex min-w-0 cursor-pointer flex-col justify-between border border-[#9a7b42]/30 bg-[#191613] px-2.5 py-2 text-left transition-colors hover:border-[#d8b46a]/65 hover:bg-[#241d13]"
                  :title="(mate.gameName || mate.puuid.slice(0, 8)) + (mate.tagLine ? '#' + mate.tagLine : '') + ' · 点击查看战绩'"
                  @click="matchesStore.openPlayerTab(mate)"
                >
                  <div class="truncate text-[11.5px] font-semibold text-[#f5efe6]">
                    {{ mate.gameName || mate.puuid.slice(0, 8) }}
                    <span v-if="mate.tagLine" class="text-[10px] font-normal text-[#a99e8e]">#{{ mate.tagLine }}</span>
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
                    <span class="num truncate text-[10px] text-[#a99e8e]">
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
            <p class="mt-1 text-[11px] leading-relaxed text-[#a99e8e]">
              同步有效对局后将自动归因结构弱点、常用英雄与同队车队胜率。
            </p>
          </div>
        </div>
      </aside>
    </section>
  </div>

  <AnnualReportModal
    v-if="showAnnualReport && player && player.puuid"
    :puuid="player.puuid"
    :game-name="player.gameName || ''"
    :tag-line="player.tagLine || ''"
    :year="annualReportYear"
    @close="showAnnualReport = false"
  />
</template>
