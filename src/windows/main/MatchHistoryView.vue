<script setup lang="ts">
import { computed, defineAsyncComponent, ref, watch } from "vue";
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
  singleMatchScoreColor,
  tierBadge,
} from "@/lib/scoreTheme";
import type { FunTagTone, QueueFilter, QueueRankBrief } from "@/types/ipc";
import {
  Sparkles,
  Database,
  RefreshCw,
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

watch(
  () => overview.value?.playerNote,
  (val) => {
    noteDraft.value = val ?? "";
  },
  { immediate: true }
);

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

function funTagClass(tone: FunTagTone): string {
  switch (tone) {
    case "highlight":
      return "border-[#f5c97a]/45 bg-[#f5c97a]/14 text-[#fcd34d]";
    case "style":
      return "border-[#38bdf8]/40 bg-[#38bdf8]/12 text-[#7dd3fc]";
    case "meme":
      return "border-[#c084fc]/45 bg-[#a855f7]/15 text-[#e9d5ff]";
  }
}

function funTagDotClass(tone: FunTagTone): string {
  if (tone === "highlight") return "bg-[#fcd34d]";
  if (tone === "style") return "bg-[#38bdf8]";
  return "bg-[#d8b4fe]";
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
  const trimmed = noteDraft.value.trim();
  const prev = (overview.value?.playerNote ?? "").trim();
  if (trimmed === prev) return;
  try {
    await matchesStore.savePlayerNote(player.value.puuid, trimmed);
    noteSavedFlash.value = true;
    setTimeout(() => {
      noteSavedFlash.value = false;
    }, 1800);
  } catch {
    // Keep draft editable if save failed
  }
}
</script>

<template>
  <div class="mx-auto grid max-w-[1440px] grid-cols-[296px_minmax(0,1fr)] gap-4">
    <!-- Left Column: Summoner Profile + Akari Key-Value SummaryPane + Unlimited Tags + Top Champs + Teammates -->
    <div class="flex flex-col gap-3">
      <section class="mac-card p-3.5">
        <!-- Summoner Identity -->
        <div class="flex items-center gap-3">
          <div
            class="relative grid h-11 w-11 shrink-0 place-items-center overflow-hidden rounded-xl border border-white/15 bg-[#232329] text-[13px] font-semibold text-[#f5c97a]"
          >
            <img
              v-if="player && player.profileIconId > 0"
              :src="matchesStore.profileIconUrl(player.profileIconId)"
              :alt="player.gameName"
              class="h-full w-full object-cover"
            />
            <span v-else>{{ player ? (player.gameName || "玩家").slice(0, 2) : "未连" }}</span>
          </div>
          <div class="min-w-0 flex-1">
            <h2 class="truncate text-[15px] font-bold tracking-tight text-white">
              <template v-if="player">
                {{ player.gameName || player.puuid.slice(0, 10) }}
                <span v-if="player.tagLine" class="ml-1 text-[12px] font-normal text-white/50">
                  #{{ player.tagLine }}
                </span>
              </template>
              <template v-else>等待客户端连接</template>
            </h2>
            <div class="mt-0.5 flex flex-wrap items-center gap-1.5 text-[11.5px] text-white/55">
              <span v-if="player && player.summonerLevel > 0" class="num text-white/75">Lv.{{ player.summonerLevel }}</span>
              <span v-if="player && player.summonerLevel > 0">·</span>
              <span>{{ sourceLabel }}</span>
              <span v-if="appStore.connection.sgpRegion">· {{ appStore.connection.sgpRegion }}</span>
            </div>
          </div>
        </div>

        <!-- On-Demand KIWI Annual Report Entry (Zero idle cost until clicked) -->
        <button
          v-if="player && player.puuid"
          type="button"
          class="mt-3 flex w-full cursor-pointer items-center justify-between rounded-lg border border-[#f5c97a]/35 bg-gradient-to-r from-[#f5c97a]/15 via-[#f5c97a]/8 to-transparent px-3 py-2 text-left transition-colors hover:border-[#f5c97a]/60 hover:from-[#f5c97a]/22"
          @click="showAnnualReport = true"
        >
          <span class="flex items-center gap-2 text-[12px] font-semibold text-[#fcd34d]">
            <Sparkles class="h-3.5 w-3.5 shrink-0" />
            <span>生成 {{ annualReportYear }} 海斗年度报告</span>
          </span>
          <span class="text-[10.5px] text-white/50">13 屏 · 导出长图 →</span>
        </button>

        <!-- Tier & Audit Badges -->
        <div v-if="overview" class="mt-3 flex flex-wrap items-center gap-1.5">
          <span
            class="inline-flex items-center rounded-md border px-2 py-0.5 text-[12px] font-semibold"
            :class="tierBadge(overview.evaluation.mainTier, overview.evaluation.confidence).cls"
            :title="
              overview.evaluation.shrunkScore !== null
                ? '近 ' + overview.evaluation.sampleCount + ' 场纯表现综合分 ' + formatAggregateScore(overview.evaluation.shrunkScore) + (overview.evaluation.scoreCiHalf ? ' (±' + overview.evaluation.scoreCiHalf.toFixed(2) + ')' : '')
                : '有效样本不足 5 场'
            "
          >
            {{ tierBadge(overview.evaluation.mainTier, overview.evaluation.confidence).label }}
          </span>
          <span
            v-if="overview.evaluation.winContrastSuffix"
            class="inline-flex items-center rounded-md border border-white/12 bg-white/[0.06] px-2 py-0.5 text-[12px] font-medium text-white/85"
          >
            {{ overview.evaluation.winContrastSuffix }}
          </span>
          <span
            v-if="overview.evaluation.momentumTag"
            class="inline-flex items-center rounded-md border px-2 py-0.5 text-[12px] font-medium"
            :class="
              overview.evaluation.momentumTag === '状态飙升'
                ? 'border-[#34d399]/40 bg-[#34d399]/12 text-[#6ee7b7]'
                : 'border-[#fb923c]/40 bg-[#fb923c]/12 text-[#fdba74]'
            "
          >
            {{ overview.evaluation.momentumTag }}
          </span>
          <span
            v-if="overview.evaluation.partyRoleTag"
            class="inline-flex items-center rounded-md border border-[#f5c97a]/35 bg-[#f5c97a]/10 px-2 py-0.5 text-[12px] font-medium text-[#fcd34d]"
          >
            {{ overview.evaluation.partyRoleTag }}
          </span>
          <span
            v-if="overview.evaluation.isHunzi && overview.evaluation.mainTier !== 'tierD'"
            class="inline-flex items-center rounded-md border border-[#ffd60a]/35 bg-[#ffd60a]/12 px-2 py-0.5 text-[12px] font-medium text-[#ffe57f]"
            :title="overview.evaluation.hunziReason || '核心产出与参团均显著偏低且低死挂机 OB'"
          >
            划水警告
          </span>
          <span
            v-if="overview.evaluation.flashAudit.suspicious"
            class="inline-flex items-center gap-1 rounded-md border border-[#f43f5e]/40 bg-[#f43f5e]/12 px-2 py-0.5 text-[12px] font-medium text-[#fda4af]"
            :title="'近 ' + overview.evaluation.flashAudit.flashGames + ' 场含闪现对局中 D 键 ' + overview.evaluation.flashAudit.flashOnD + ' 场 / F 键 ' + overview.evaluation.flashAudit.flashOnF + ' 场'"
          >
            <Zap class="h-3.5 w-3.5" />
            闪现位异常
          </span>
          <span
            v-if="overview.evaluation.confidence === 'low'"
            class="rounded-md border border-dashed border-white/15 bg-white/[0.04] px-2 py-0.5 text-[12px] text-white/65"
          >
            低置信 · {{ overview.evaluation.sampleCount }}场
          </span>
          <span
            v-if="overview.evaluation.lcuDegradedGames > 0"
            class="rounded-md border border-[#ffd60a]/30 bg-[#ffd60a]/10 px-2 py-0.5 text-[12px] text-[#ffe57f]"
          >
            LCU 降级 ×{{ overview.evaluation.lcuDegradedGames }}
          </span>
        </div>

        <!-- ALL Triggered Personality Tags (No 5-tag limit on personal profile!) -->
        <div
          v-if="stats && stats.funTags && stats.funTags.length > 0"
          class="mt-2 flex flex-wrap items-center gap-1.5"
        >
          <span
            v-for="tag in stats.funTags"
            :key="tag.id"
            class="inline-flex cursor-help items-center gap-1 rounded-md border px-2 py-0.5 text-[12px] font-medium"
            :class="funTagClass(tag.tone)"
            :title="tag.detail"
          >
            <span class="h-1.5 w-1.5 rounded-full" :class="funTagDotClass(tag.tone)" />
            <span>{{ tag.label }}</span>
          </span>
        </div>

        <!-- Akari SummaryPane-Style Clean Left-Label / Right-Value Rows (NO progress bars!) -->
        <div v-if="stats && stats.sampleGames > 0" class="mt-3.5 border-t border-white/[0.07] pt-3">
          <div class="mb-2 flex items-center justify-between">
            <span class="text-[13px] font-bold text-white">近 {{ stats.sampleGames }} 场概览</span>
            <span class="text-[11px] text-white/50">有效对局统计</span>
          </div>
          <div class="flex flex-col gap-1.5 text-[12.5px]">
            <div
              class="flex items-center justify-between"
              :title="
                overview?.evaluation.shrunkScore !== null && overview?.evaluation.shrunkScore !== undefined
                  ? '纯表现分（10分制，基准 7.00）· 原始稳健均值 ' + formatAggregateScore(overview.evaluation.rawWeightedScore) + (overview.evaluation.scoreCiHalf ? ' · 90% 置信区间 ±' + overview.evaluation.scoreCiHalf.toFixed(2) : '')
                  : '有效对局不足 5 场'
              "
            >
              <span class="text-white/60">综合评分</span>
              <span
                class="num text-[13.5px] font-bold"
                :class="aggregateScoreColor(overview?.evaluation.shrunkScore)"
              >
                {{ formatAggregateScore(overview?.evaluation.shrunkScore) }}
              </span>
            </div>
            <div
              class="flex items-center justify-between"
              :title="'场均 ' + stats.avgKills.toFixed(1) + ' / ' + stats.avgDeaths.toFixed(1) + ' / ' + stats.avgAssists.toFixed(1)"
            >
              <span class="text-white/60">平均 KDA</span>
              <span class="num text-[13px] font-medium text-white/92">
                {{ stats.kdaRatio.toFixed(2) }}
                <span class="ml-1 text-[11.5px] text-white/55">
                  ({{ stats.avgKills.toFixed(1) }}/{{ stats.avgDeaths.toFixed(1) }}/{{ stats.avgAssists.toFixed(1) }})
                </span>
              </span>
            </div>
            <div class="flex items-center justify-between">
              <span class="text-white/60">平均参团率</span>
              <span class="num text-[13px] font-medium text-white/92">{{ stats.avgKpPct.toFixed(1) }}%</span>
            </div>
            <div class="flex items-center justify-between">
              <span class="text-white/60">平均伤害占比</span>
              <span class="num text-[13px] font-medium text-white/92">{{ stats.avgDmgSharePct.toFixed(1) }}%</span>
            </div>
            <div class="flex items-center justify-between">
              <span class="text-white/60">平均承伤占比</span>
              <span class="num text-[13px] font-medium text-white/92">{{ stats.avgTankSharePct.toFixed(1) }}%</span>
            </div>
            <div class="flex items-center justify-between">
              <span class="text-white/60">平均经济占比</span>
              <span class="num text-[13px] font-medium text-white/92">{{ stats.avgGoldSharePct.toFixed(1) }}%</span>
            </div>
            <template v-if="isRankedView">
              <div class="flex items-center justify-between">
                <span class="text-white/60">平均补刀</span>
                <span class="num text-[13px] font-medium text-[#5eead4]">{{ stats.avgCsPerMin.toFixed(1) }} / 分</span>
              </div>
              <div class="flex items-center justify-between">
                <span class="text-white/60">平均视野</span>
                <span class="num text-[13px] font-medium text-[#e9d5ff]">{{ stats.avgVisionPerMin.toFixed(2) }} / 分</span>
              </div>
            </template>

            <div class="my-0.5 h-px bg-white/[0.06]" />

            <!-- Win / Loss Separate Row -->
            <div class="flex items-center justify-between">
              <span class="text-white/60">胜负</span>
              <span class="num text-[13px] font-medium text-white/92">
                {{ stats.wins }} 胜 {{ stats.losses }} 负
                <span
                  v-if="winRatePct !== null"
                  class="ml-1 font-semibold"
                  :class="winRatePct >= 55 ? 'text-[#4ade80]' : winRatePct <= 45 ? 'text-[#fb7185]' : 'text-white/80'"
                >
                  ({{ winRatePct }}%)
                </span>
              </span>
            </div>

            <!-- Blue / Red Side Distribution Separate Row -->
            <div class="flex items-center justify-between">
              <span class="text-white/60">阵营分布</span>
              <div class="num flex items-center text-[13px] font-medium text-white/92">
                <span
                  class="inline-flex items-center gap-1"
                  :title="'蓝方：' + stats.blueWins + '胜 ' + stats.blueLosses + '负'"
                >
                  <span class="h-2.5 w-2.5 rounded-full bg-[#3b82f6]" />
                  <span>{{ blueCount }}</span>
                </span>
                <span class="mx-2 text-white/40">/</span>
                <span
                  class="inline-flex items-center gap-1"
                  :title="'红方：' + stats.redWins + '胜 ' + stats.redLosses + '负'"
                >
                  <span class="h-2.5 w-2.5 rounded-full bg-[#f43f5e]" />
                  <span>{{ redCount }}</span>
                </span>
              </div>
            </div>
          </div>
        </div>

        <!-- SQLite Local Note -->
        <div v-if="player" class="mt-3.5 border-t border-white/[0.07] pt-3">
          <div class="mb-1.5 flex items-center justify-between text-[11.5px] text-white/60">
            <span class="inline-flex items-center gap-1">
              <StickyNote class="h-3.5 w-3.5 text-[#7dd3fc]" />
              本地玩家备注 (SQLite)
            </span>
            <span v-if="noteSavedFlash" class="text-[#4ade80]">已保存</span>
          </div>
          <input
            v-model="noteDraft"
            type="text"
            placeholder="记录该玩家打法特征，回车保存..."
            class="h-8 w-full rounded-lg border border-white/[0.09] bg-[#121216] px-2.5 text-[12px] text-white placeholder-white/40 outline-none focus:border-[#3b82f6]/60"
            @keydown.enter="($event.target as HTMLInputElement).blur()"
            @blur="commitNote"
          />
        </div>
      </section>

      <!-- Recent Top Champions -->
      <section v-if="stats && stats.topChampions.length > 0" class="mac-card p-3.5">
        <div class="mb-2.5 flex items-center justify-between">
          <div class="flex items-center gap-1.5 text-[12.5px] font-bold text-white">
            <Swords class="h-3.5 w-3.5 text-[#5eead4]" />
            <span>常用英雄（近 {{ stats.sampleGames }} 场）</span>
          </div>
          <span class="text-[11px] text-white/50">胜率 / 评分</span>
        </div>
        <div class="flex flex-col gap-1.5">
          <div
            v-for="ch in stats.topChampions"
            :key="ch.championId"
            class="flex items-center gap-2 rounded-lg border border-white/[0.05] bg-[#141418] px-2.5 py-1.5"
          >
            <img
              v-if="matchesStore.championMeta(ch.championId)?.iconUrl"
              :src="matchesStore.championMeta(ch.championId)!.iconUrl"
              loading="lazy"
              decoding="async"
              class="h-7 w-7 shrink-0 rounded-lg border border-white/10 object-cover"
            />
            <div class="min-w-0 flex-1">
              <div class="truncate text-[12px] font-medium text-white/90">
                {{ matchesStore.championMeta(ch.championId)?.name ?? ("#" + ch.championId) }}
              </div>
              <div class="num text-[11px] text-white/55">
                {{ ch.avgKills.toFixed(1) }}/{{ ch.avgDeaths.toFixed(1) }}/{{ ch.avgAssists.toFixed(1) }}
              </div>
            </div>
            <div class="num text-right">
              <div class="text-[12px] font-semibold" :class="ch.wins / ch.games >= 0.55 ? 'text-[#4ade80]' : ch.wins / ch.games <= 0.45 ? 'text-[#fb7185]' : 'text-white/90'">
                {{ Math.round((ch.wins / ch.games) * 100) }}%
              </div>
              <div class="text-[10.5px] text-white/50">{{ ch.wins }}胜{{ ch.losses }}负</div>
            </div>
            <div
              class="num w-9 text-right text-[12px] font-bold"
              :class="singleMatchScoreColor(ch.avgScore)"
            >
              {{ formatSingleScore(ch.avgScore) }}
            </div>
          </div>
        </div>
      </section>

      <!-- Recent Teammates -->
      <section v-if="stats && stats.recentTeammates.length > 0" class="mac-card p-3.5">
        <div class="mb-2.5 flex items-center justify-between">
          <div class="flex items-center gap-1.5 text-[12.5px] font-bold text-white">
            <Users class="h-3.5 w-3.5 text-[#7dd3fc]" />
            <span>近期同队战绩</span>
          </div>
          <span class="text-[11px] text-white/50">同模式 ≥2 场</span>
        </div>
        <div class="flex flex-col gap-1.5">
          <button
            v-for="mate in stats.recentTeammates"
            :key="mate.puuid"
            type="button"
            class="flex cursor-pointer items-center justify-between gap-2 rounded-lg border border-white/[0.05] bg-[#141418] px-2.5 py-1.5 text-left hover:border-[#3b82f6]/45 hover:bg-white/[0.04]"
            @click="matchesStore.openPlayerTab(mate)"
          >
            <div class="min-w-0 flex-1">
              <div class="truncate text-[12px] font-medium text-white/90">
                {{ mate.gameName || mate.puuid.slice(0, 8) }}
                <span v-if="mate.tagLine" class="text-[11px] text-white/45">#{{ mate.tagLine }}</span>
              </div>
              <div class="num text-[11px] text-white/55">同队 {{ mate.games }} 场</div>
            </div>
            <div class="num text-right">
              <div class="text-[12px] font-semibold" :class="mate.wins / mate.games >= 0.55 ? 'text-[#4ade80]' : mate.wins / mate.games <= 0.45 ? 'text-[#fb7185]' : 'text-white/90'">
                {{ Math.round((mate.wins / mate.games) * 100) }}%
              </div>
              <div class="text-[10.5px] text-white/50">{{ mate.wins }}胜 {{ mate.losses }}负</div>
            </div>
          </button>
        </div>
      </section>

      <!-- Structural Weakness Profile (last 50 valid games in queue) -->
      <section v-if="stats?.weaknessProfile" class="mac-card p-3.5">
        <div class="mb-2.5 flex items-center justify-between">
          <span class="text-[12.5px] font-semibold text-white">近 {{ stats.weaknessProfile.sampleGames }} 场结构弱点</span>
          <span class="text-[10.5px] text-white/45">本地自动归因</span>
        </div>

        <div v-if="stats.weaknessProfile.durationBuckets.length" class="mb-3 flex flex-col gap-1.5">
          <div class="text-[11px] font-medium text-white/55">按对局时长分段</div>
          <div v-for="b in stats.weaknessProfile.durationBuckets" :key="b.label" class="flex flex-col gap-1">
            <div class="num flex items-center justify-between text-[11px]">
              <span class="truncate text-white/80">{{ b.label }} · {{ b.games }}场</span>
              <span
                class="font-bold"
                :class="b.isStrong ? 'text-[#6ee7b7]' : b.isWeak ? 'text-[#fda4af]' : 'text-[#7dd3fc]'"
              >
                {{ Math.round(b.winRate * 100) }}%{{ b.isWeak ? " ⚠" : "" }}
              </span>
            </div>
            <div class="h-1.5 overflow-hidden rounded-full bg-white/[0.07]">
              <div
                class="h-full rounded-full"
                :style="{
                  width: Math.round(b.winRate * 100) + '%',
                  backgroundColor: b.isStrong ? '#34d399' : b.isWeak ? '#fb7185' : '#38bdf8',
                }"
              />
            </div>
          </div>
        </div>

        <div v-if="stats.weaknessProfile.enemyCompBuckets.length" class="flex flex-col gap-1.5">
          <div class="text-[11px] font-medium text-white/55">按敌方阵容画像</div>
          <div v-for="b in stats.weaknessProfile.enemyCompBuckets" :key="b.label" class="flex flex-col gap-1">
            <div class="num flex items-center justify-between text-[11px]">
              <span class="truncate text-white/80">{{ b.label }} · {{ b.games }}场</span>
              <span
                class="font-bold"
                :class="b.isStrong ? 'text-[#6ee7b7]' : b.isWeak ? 'text-[#fda4af]' : 'text-[#fde68a]'"
              >
                {{ Math.round(b.winRate * 100) }}%{{ b.isWeak ? " ⚠" : "" }}
              </span>
            </div>
            <div class="h-1.5 overflow-hidden rounded-full bg-white/[0.07]">
              <div
                class="h-full rounded-full"
                :style="{
                  width: Math.round(b.winRate * 100) + '%',
                  backgroundColor: b.isStrong ? '#34d399' : b.isWeak ? '#fb7185' : '#fbbf24',
                }"
              />
            </div>
          </div>
        </div>
      </section>
    </div>

    <!-- Right Column: Top Rank & Haidou MMR Banner + Queue Filter + Paginated Match Cards -->
    <section class="flex min-w-0 flex-col gap-3">
      <!-- TOP BANNER: Solo Rank + Flex Rank + Haidou MMR -->
      <div v-if="overview" class="grid grid-cols-3 gap-2.5">
        <div class="mac-card flex items-center justify-between gap-2 px-3.5 py-2.5">
          <div class="min-w-0">
            <div class="flex items-center gap-1.5 text-[11.5px] font-medium text-white/60">
              <Trophy class="h-3.5 w-3.5 text-[#f5c97a]" />
              <span>单双排位</span>
            </div>
            <div class="mt-0.5 truncate text-[15px] font-bold text-white">
              <template v-if="overview.rankedSummary?.solo">
                {{ overview.rankedSummary.solo.tierZh }} {{ overview.rankedSummary.solo.division }}
              </template>
              <span v-else class="text-[13.5px] font-medium text-white/45">未定级</span>
            </div>
            <div class="num mt-0.5 text-[11.5px] text-white/55">
              <template v-if="overview.rankedSummary?.solo">
                {{ overview.rankedSummary.solo.lp }} LP · {{ overview.rankedSummary.solo.wins }}胜{{ overview.rankedSummary.solo.losses }}负
                <span v-if="rankWinRate(overview.rankedSummary.solo)" class="ml-1 text-white/75">({{ rankWinRate(overview.rankedSummary.solo) }})</span>
              </template>
              <template v-else>本赛季暂无单双段位</template>
            </div>
          </div>
          <span
            v-if="overview.rankedSummary?.solo"
            class="num shrink-0 rounded-md border border-[#f5c97a]/35 bg-[#f5c97a]/12 px-2 py-0.5 text-[11.5px] font-semibold text-[#fcd34d]"
          >
            {{ overview.rankedSummary.solo.lp }} LP
          </span>
        </div>

        <div class="mac-card flex items-center justify-between gap-2 px-3.5 py-2.5">
          <div class="min-w-0">
            <div class="flex items-center gap-1.5 text-[11.5px] font-medium text-white/60">
              <Users class="h-3.5 w-3.5 text-[#7dd3fc]" />
              <span>灵活排位</span>
            </div>
            <div class="mt-0.5 truncate text-[15px] font-bold text-white">
              <template v-if="overview.rankedSummary?.flex">
                {{ overview.rankedSummary.flex.tierZh }} {{ overview.rankedSummary.flex.division }}
              </template>
              <span v-else class="text-[13.5px] font-medium text-white/45">未定级</span>
            </div>
            <div class="num mt-0.5 text-[11.5px] text-white/55">
              <template v-if="overview.rankedSummary?.flex">
                {{ overview.rankedSummary.flex.lp }} LP · {{ overview.rankedSummary.flex.wins }}胜{{ overview.rankedSummary.flex.losses }}负
                <span v-if="rankWinRate(overview.rankedSummary.flex)" class="ml-1 text-white/75">({{ rankWinRate(overview.rankedSummary.flex) }})</span>
              </template>
              <template v-else>本赛季暂无灵活段位</template>
            </div>
          </div>
          <span
            v-if="overview.rankedSummary?.flex"
            class="num shrink-0 rounded-md border border-[#38bdf8]/35 bg-[#38bdf8]/12 px-2 py-0.5 text-[11.5px] font-semibold text-[#7dd3fc]"
          >
            {{ overview.rankedSummary.flex.lp }} LP
          </span>
        </div>

        <div
          class="mac-card flex items-center justify-between gap-2 px-3.5 py-2.5"
          :title="overview.haidouMmr?.reason || '需同步海克斯大乱斗对局后反推'"
        >
          <div class="min-w-0">
            <div class="flex items-center gap-1.5 text-[11.5px] font-medium text-white/60">
              <Sparkles class="h-3.5 w-3.5 text-[#c084fc]" />
              <span>预估海斗隐藏分</span>
              <span
                v-if="overview.haidouMmr?.available && overview.haidouMmr.confidenceLevel"
                class="rounded px-1 text-[10px] font-semibold"
                :class="
                  overview.haidouMmr.confidenceLevel === 'high'
                    ? 'bg-[#10b981]/18 text-[#6ee7b7]'
                    : overview.haidouMmr.confidenceLevel === 'medium'
                      ? 'bg-[#38bdf8]/18 text-[#7dd3fc]'
                      : 'bg-[#f59e0b]/18 text-[#fde68a]'
                "
              >
                {{
                  overview.haidouMmr.confidenceLevel === "high"
                    ? "高置信"
                    : overview.haidouMmr.confidenceLevel === "medium"
                      ? "中置信"
                      : "低置信"
                }}
              </span>
              <span v-else class="rounded bg-white/[0.08] px-1 text-[10px] text-white/65">非官方</span>
            </div>
            <div class="mt-0.5 flex items-baseline gap-1.5">
              <template v-if="overview.haidouMmr?.available">
                <span class="num text-[16px] font-bold text-white">{{ overview.haidouMmr.estimatedScore }}</span>
                <span class="num text-[11.5px] text-white/60">±{{ overview.haidouMmr.confidenceHalfWidth }}</span>
                <span
                  v-if="overview.haidouMmr.performanceDelta && overview.haidouMmr.performanceDelta !== 0"
                  class="num text-[11px] font-semibold"
                  :class="overview.haidouMmr.performanceDelta > 0 ? 'text-[#6ee7b7]' : 'text-[#fda4af]'"
                >
                  {{ overview.haidouMmr.performanceDelta > 0 ? "+" : "" }}{{ overview.haidouMmr.performanceDelta }}
                </span>
              </template>
              <span v-else class="text-[13px] font-medium text-white/45">锚点不足</span>
            </div>
            <div class="num mt-0.5 truncate text-[11px] text-white/55">
              <template v-if="overview.haidouMmr?.available">
                近{{ overview.haidouMmr.validKiwiGames }}局 · {{ overview.haidouMmr.rankedAnchors }}锚点<template v-if="overview.haidouMmr.prevSeasonAnchors">(含{{ overview.haidouMmr.prevSeasonAnchors }}往季)</template><template v-if="(overview.haidouMmr.partyGamePct ?? 0) >= 40"> · 组排{{ Math.round(overview.haidouMmr.partyGamePct ?? 0) }}%</template>
              </template>
              <template v-else>{{ overview.haidouMmr?.reason ?? "暂无海斗样本" }}</template>
            </div>
          </div>
          <span
            v-if="overview.haidouMmr?.available && overview.haidouMmr.tierLabel"
            class="shrink-0 rounded-md border border-[#c084fc]/40 bg-[#a855f7]/15 px-2 py-0.5 text-[11.5px] font-semibold text-[#e9d5ff]"
          >
            {{ overview.haidouMmr.tierLabel }}
          </span>
        </div>
      </div>

      <!-- Queue Switcher + SubView Toggle + Collection Controls -->
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex flex-wrap items-center gap-2">
          <div class="mac-segmented">
            <button
              v-for="q in [
                { id: 'kiwi' as QueueFilter, label: '海克斯大乱斗 · KIWI' },
                { id: 'ranked' as QueueFilter, label: '峡谷排位' },
                { id: 'aram' as QueueFilter, label: '极地大乱斗' },
              ]"
              :key="q.id"
              type="button"
              :class="matchesStore.queueFilter === q.id ? 'is-active' : ''"
              @click="switchQueue(q.id)"
            >
              {{ q.label }}
            </button>
          </div>

          <div class="mac-segmented">
            <button
              type="button"
              :class="rightSubView === 'matches' ? 'is-active' : ''"
              @click="rightSubView = 'matches'"
            >
              对局列表
            </button>
            <button
              type="button"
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
            class="num rounded-lg border border-white/[0.08] bg-[#18181d] px-2.5 py-1 text-white/70"
          >
            已存 {{ overview.totalStoredInQueue }} 场
          </span>
          <span
            v-if="overview"
            class="rounded-lg border px-2 py-1 text-[11px] font-medium"
            :class="
              overview.channelUsed === 'sgp'
                ? 'border-[#38bdf8]/35 bg-[#38bdf8]/10 text-[#7dd3fc]'
                : overview.channelUsed === 'lcu-fallback'
                  ? 'border-[#ffd60a]/35 bg-[#ffd60a]/10 text-[#ffe57f]'
                  : 'border-white/12 bg-[#18181d] text-white/70'
            "
          >
            {{ overview.channelUsed === "sgp" ? "SGP 全量" : overview.channelUsed === "lcu-fallback" ? "LCU 降级" : "本地缓存" }}
          </span>
          <button
            v-if="player"
            type="button"
            title="向更早历史深度收集最多 200 局（每页 40 局 × 5 页，自动持久化入 SQLite）"
            class="inline-flex h-7 cursor-pointer items-center gap-1 rounded-lg border border-[#5eead4]/30 bg-[#5eead4]/10 px-2.5 text-[11.5px] font-medium text-[#5eead4] hover:bg-[#5eead4]/18 disabled:opacity-50"
            :disabled="matchesStore.isCurrentLoading || matchesStore.isCurrentLoadingMore"
            @click="matchesStore.collectMoreMatches(5)"
          >
            <Layers class="h-3.5 w-3.5" :class="matchesStore.isCurrentLoadingMore ? 'animate-pulse' : ''" />
            {{ matchesStore.isCurrentLoadingMore ? "收集中..." : "深度收集 +200" }}
          </button>
          <button
            v-if="player"
            type="button"
            class="inline-flex h-7 cursor-pointer items-center gap-1 rounded-lg border border-white/[0.1] bg-white/[0.06] px-2.5 text-[11.5px] font-medium text-white/85 hover:bg-white/[0.12] hover:text-white disabled:opacity-50"
            :disabled="matchesStore.isCurrentLoading"
            @click="matchesStore.refreshCurrent(true)"
          >
            <RefreshCw class="h-3.5 w-3.5" :class="matchesStore.isCurrentLoading ? 'animate-spin' : ''" />
            增量同步
          </button>
        </div>
      </div>

      <div
        v-if="overview?.channelNotice"
        class="flex items-center gap-2 rounded-xl border border-[#ffd60a]/30 bg-[#ffd60a]/10 px-3.5 py-2 text-[12px] text-[#ffe57f]"
      >
        <AlertTriangle class="h-4 w-4 shrink-0" />
        <span>{{ overview.channelNotice }}</span>
      </div>

      <div
        v-if="matchesStore.currentError"
        class="rounded-xl border border-[#f43f5e]/35 bg-[#f43f5e]/12 px-3.5 py-2.5 text-[12.5px] text-[#fda4af]"
      >
        同步战绩失败：{{ matchesStore.currentError }}
      </div>

      <DuoChemistryPanel
        v-if="rightSubView === 'chemistry' && player"
        :puuid="player.puuid"
        :queue-filter="matchesStore.queueFilter"
      />

      <div
        v-else-if="matchesStore.isCurrentLoading && (!overview || overview.matches.length === 0)"
        class="mac-well flex flex-col items-center justify-center py-16 text-center"
      >
        <RefreshCw class="mb-3 h-6 w-6 animate-spin text-[#5eead4]" />
        <div class="text-[14px] font-medium text-white">正在通过 SGP / LCU 同步历史战绩...</div>
        <div class="mt-1 text-[12px] text-white/55">首次同步将自动增量落库至本地 SQLite</div>
      </div>

      <!-- Paginated Match History List (20 cards/page -> 60fps window resize & <5ms tab switching!) -->
      <div v-else-if="overview && overview.matches.length > 0" class="flex flex-col gap-2">
        <MatchRowCard
          v-for="m in pagedMatches"
          :key="m.gameId"
          :match="m"
          :active-puuid="overview.puuid"
          :expanded="uiState.expandedGameId === m.gameId"
          @toggle="toggleExpand"
        />

        <!-- Pagination & Deep Collection Footer -->
        <div class="mac-well flex flex-wrap items-center justify-between gap-2 px-3.5 py-2 text-[12px]">
          <div class="flex items-center gap-2">
            <button
              type="button"
              class="inline-flex h-7 cursor-pointer items-center gap-0.5 rounded-md border border-white/10 bg-white/[0.05] px-2 text-white/85 hover:bg-white/[0.1] disabled:cursor-not-allowed disabled:opacity-40"
              :disabled="safePage <= 1"
              @click="matchesStore.setPage(safePage - 1)"
            >
              <ChevronLeft class="h-3.5 w-3.5" />
              上一页
            </button>
            <span class="num px-1.5 text-white/80">第 {{ safePage }} / {{ totalPages }} 页</span>
            <button
              type="button"
              class="inline-flex h-7 cursor-pointer items-center gap-0.5 rounded-md border border-white/10 bg-white/[0.05] px-2 text-white/85 hover:bg-white/[0.1] disabled:cursor-not-allowed disabled:opacity-40"
              :disabled="safePage >= totalPages"
              @click="matchesStore.setPage(safePage + 1)"
            >
              下一页
              <ChevronRight class="h-3.5 w-3.5" />
            </button>
            <div class="ml-1 flex items-center gap-1 text-[11.5px] text-white/55">
              <span>每页</span>
              <button
                v-for="sz in [20, 40, 50]"
                :key="sz"
                type="button"
                class="num cursor-pointer rounded px-1.5 py-0.5"
                :class="uiState.pageSize === sz ? 'bg-white/15 font-semibold text-white' : 'hover:bg-white/[0.07] text-white/60'"
                @click="matchesStore.setPageSize(sz)"
              >
                {{ sz }}
              </button>
            </div>
          </div>

          <div class="flex items-center gap-2.5">
            <span class="num text-[11.5px] text-white/55">
              本地已存 {{ overview.totalStoredInQueue }} 场
            </span>
            <button
              v-if="overview.canLoadMore || overview.matches.length < overview.totalStoredInQueue"
              type="button"
              class="inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-lg border border-white/14 bg-white/[0.06] px-3 text-[12px] font-medium text-white hover:bg-white/[0.12] disabled:opacity-50"
              :disabled="matchesStore.isCurrentLoadingMore || matchesStore.isCurrentLoading"
              @click="matchesStore.collectMoreMatches(5)"
            >
              <RefreshCw v-if="matchesStore.isCurrentLoadingMore" class="h-3.5 w-3.5 animate-spin text-[#5eead4]" />
              <Download v-else class="h-3.5 w-3.5 text-[#5eead4]" />
              <span>{{ matchesStore.isCurrentLoadingMore ? "正在分页收集..." : "继续收集更多 (+200 局)" }}</span>
            </button>
            <span v-else class="text-[12px] text-white/50">已加载全部可用历史</span>
          </div>
        </div>
      </div>

      <!-- Empty State -->
      <div
        v-else
        class="mac-well flex flex-1 flex-col items-center justify-center border-dashed border-white/[0.09] px-6 py-16 text-center"
      >
        <div class="mb-3.5 grid h-12 w-12 place-items-center rounded-2xl border border-white/10 bg-white/[0.05] text-[#5eead4]">
          <Database class="h-5 w-5" />
        </div>
        <h3 class="text-[15px] font-semibold text-white">
          {{ appStore.connection.connected ? "该模式下暂无已同步战绩" : "未检测到英雄联盟客户端" }}
        </h3>
        <p class="mt-2 max-w-md text-[12.5px] leading-relaxed text-white/65">
          {{
            appStore.connection.connected
              ? "点击右上角「增量同步」或「深度收集 +200」从 SGP / LCU 拉取真实历史战绩并落库至本地 SQLite。"
              : "请先启动英雄联盟客户端（支持 WeGame 管理员启动）。连接后会自动加载当前召唤师并支持顶部搜索任意玩家。"
          }}
        </p>
      </div>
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
