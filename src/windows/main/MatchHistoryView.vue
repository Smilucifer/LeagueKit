<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { useAppStore } from "@/stores/app";
import { useMatchesStore } from "@/stores/matches";
import { computeSingleMatchPills } from "@/lib/matchTags";
import MatchDetailPanel from "@/components/MatchDetailPanel.vue";
import type {
  FunTagTone,
  MainTier,
  QueueFilter,
  QueueRankBrief,
  ScoredMatchItem,
  ScoredParticipant,
} from "@/types/ipc";
import {
  Sparkles,
  Database,
  RefreshCw,
  ChevronDown,
  Zap,
  AlertTriangle,
  StickyNote,
  Users,
  Download,
  Swords,
  Trophy,
  Layers,
} from "lucide-vue-next";

const appStore = useAppStore();
const matchesStore = useMatchesStore();

const noteDraft = ref("");
const noteSavedFlash = ref(false);

const overview = computed(() => matchesStore.currentOverview);
const player = computed(() => matchesStore.activeTab);
const stats = computed(() => overview.value?.profileStats ?? null);
const isRankedView = computed(() => matchesStore.queueFilter === "ranked");
const expandedGameId = computed(() => matchesStore.currentUiState.expandedGameId);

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

const queueTitle = computed(() => {
  if (matchesStore.queueFilter === "kiwi") return "海克斯大乱斗";
  if (matchesStore.queueFilter === "ranked") return "峡谷排位";
  return "极地大乱斗";
});

const winRatePct = computed(() => {
  const s = stats.value;
  if (!s || s.wins + s.losses === 0) return null;
  return Math.round((s.wins / (s.wins + s.losses)) * 100);
});

const sideSplit = computed(() => {
  const s = stats.value;
  if (!s) return { blueTotal: 0, redTotal: 0, bluePct: 50, blueWr: null as number | null, redWr: null as number | null };
  const blueTotal = s.blueWins + s.blueLosses;
  const redTotal = s.redWins + s.redLosses;
  const total = blueTotal + redTotal;
  return {
    blueTotal,
    redTotal,
    bluePct: total > 0 ? Math.round((blueTotal / total) * 100) : 50,
    blueWr: blueTotal > 0 ? Math.round((s.blueWins / blueTotal) * 100) : null,
    redWr: redTotal > 0 ? Math.round((s.redWins / redTotal) * 100) : null,
  };
});

function funTagClass(tone: FunTagTone): string {
  switch (tone) {
    case "highlight":
      return "border-[#f5c97a]/40 bg-[#f5c97a]/12 text-[#fcd34d]";
    case "style":
      return "border-[#38bdf8]/35 bg-[#38bdf8]/12 text-[#7dd3fc]";
    case "meme":
      return "border-[#c084fc]/40 bg-[#a855f7]/14 text-[#e9d5ff]";
  }
}

function funTagDotClass(tone: FunTagTone): string {
  if (tone === "highlight") return "bg-[#fcd34d]";
  if (tone === "style") return "bg-[#38bdf8]";
  return "bg-[#d8b4fe]";
}

function tierBadge(tier: MainTier): { label: string; cls: string } {
  switch (tier) {
    case "topHorse":
      return { label: "上等马", cls: "border-[#f5c97a]/40 bg-[#f5c97a]/14 text-[#f5c97a]" };
    case "midHorse":
      return { label: "中等马", cls: "border-[#38bdf8]/35 bg-[#38bdf8]/12 text-[#7dd3fc]" };
    case "lowHorse":
      return { label: "下等马", cls: "border-[#f43f5e]/40 bg-[#f43f5e]/12 text-[#fda4af]" };
    default:
      return { label: "样本不足", cls: "border-white/10 bg-white/[0.04] text-[#a1a1aa]" };
  }
}

function rankWinRate(q: QueueRankBrief | null | undefined): string {
  if (!q || q.wins + q.losses === 0) return "";
  return Math.round((q.wins / (q.wins + q.losses)) * 100) + "%";
}

function formatDuration(sec: number): string {
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  return String(m).padStart(2, "0") + ":" + String(s).padStart(2, "0");
}

function formatRelativeTime(ms: number): string {
  const diffSec = Math.max(0, Math.floor((Date.now() - ms) / 1000));
  if (diffSec < 60) return "刚刚";
  if (diffSec < 3600) return Math.floor(diffSec / 60) + " 分钟前";
  if (diffSec < 86400) return Math.floor(diffSec / 3600) + " 小时前";
  const days = Math.floor(diffSec / 86400);
  if (days < 30) return days + " 天前";
  const d = new Date(ms);
  return d.getMonth() + 1 + "/" + d.getDate();
}

function queueLabel(queueId: number, mode: string): string {
  if (queueId === 2400 || queueId === 3270) return "海克斯大乱斗";
  if (queueId === 450) return "极地大乱斗";
  if (queueId === 420) return "单双排位";
  if (queueId === 440) return "灵活排位";
  return mode || "队列 " + queueId;
}

function isKiwiMatch(m: ScoredMatchItem): boolean {
  return m.queueId === 2400 || m.queueId === 3270;
}

function teamParticipants(m: ScoredMatchItem, teamId: number): ScoredParticipant[] {
  return m.participants.filter((p) => p.teamId === teamId);
}

function myDamageSharePct(m: ScoredMatchItem): number {
  const team = teamParticipants(m, m.me.teamId);
  const total = Math.max(1, team.reduce((s, p) => s + p.damageToChampions, 0));
  return Math.round((m.me.damageToChampions / total) * 100);
}

function myKpPct(m: ScoredMatchItem): number {
  const team = teamParticipants(m, m.me.teamId);
  const tk = Math.max(1, team.reduce((s, p) => s + p.kills, 0));
  return Math.round(((m.me.kills + m.me.assists) / tk) * 100);
}

function myKdaRatio(m: ScoredMatchItem): string {
  return ((m.me.kills + m.me.assists) / Math.max(1, m.me.deaths)).toFixed(2);
}

function augBorder(augId: number): string {
  const meta = matchesStore.augmentMeta(augId);
  if (!meta) return "border-[#a1a1aa]/35 bg-[#27272d]";
  if (meta.level === "kPrismatic") return "border-[#d8b4fe]/70 bg-[#581c87]/35";
  if (meta.level === "kGold") return "border-[#f5c97a]/65 bg-[#78350f]/35";
  return "border-[#94a3b8]/55 bg-[#334155]/35";
}

function augTitle(augId: number): string {
  const meta = matchesStore.augmentMeta(augId);
  if (!meta) return "海克斯强化 #" + augId;
  return meta.name + " [" + meta.levelZh + "]\n" + (meta.tooltip || "");
}

function toggleExpand(gameId: number) {
  matchesStore.setExpandedGame(expandedGameId.value === gameId ? null : gameId);
}

function switchQueue(q: QueueFilter) {
  matchesStore.setQueueFilter(q);
}

async function commitNote() {
  if (!player.value) return;
  await matchesStore.savePlayerNote(player.value.puuid, noteDraft.value);
  noteSavedFlash.value = true;
  setTimeout(() => {
    noteSavedFlash.value = false;
  }, 1800);
}
</script>

<template>
  <div class="mx-auto grid max-w-[1360px] grid-cols-[316px_minmax(0,1fr)] gap-4">
    <!-- Left Column: Summoner Profile + NGA Score + 5 Personality Tags + 20-Game Metrics + Top Champs + Teammates -->
    <div class="flex flex-col gap-3">
      <section class="mac-card p-3.5">
        <div class="flex items-center gap-3">
          <div
            class="relative grid h-11 w-11 shrink-0 place-items-center overflow-hidden rounded-xl border border-white/12 bg-[#232329] text-[13px] font-semibold text-[#f5c97a]"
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
            <h2 class="truncate text-[15px] font-semibold tracking-tight text-white">
              <template v-if="player">
                {{ player.gameName || player.puuid.slice(0, 10) }}
                <span v-if="player.tagLine" class="ml-1 text-[11.5px] font-normal text-[#71717a]">
                  #{{ player.tagLine }}
                </span>
              </template>
              <template v-else>等待客户端连接</template>
            </h2>
            <div class="mt-0.5 flex flex-wrap items-center gap-1.5 text-[10.5px] text-[#71717a]">
              <span v-if="player && player.summonerLevel > 0" class="num text-[#a1a1aa]">Lv.{{ player.summonerLevel }}</span>
              <span v-if="player && player.summonerLevel > 0">·</span>
              <span>{{ sourceLabel }}</span>
              <span v-if="appStore.connection.sgpRegion">· {{ appStore.connection.sgpRegion }}</span>
            </div>
          </div>
        </div>

        <!-- NGA Score + Winrate Hero Row -->
        <div class="mt-3 grid grid-cols-2 gap-2">
          <div class="mac-well p-2.5">
            <div class="flex items-center justify-between text-[10px] font-medium text-[#a1a1aa]">
              <span>NGA Score</span>
              <span class="text-[9.5px] text-[#71717a]">{{ queueTitle }}</span>
            </div>
            <div class="mt-0.5 flex items-baseline gap-1">
              <span
                class="num text-[22px] font-bold tracking-tight"
                :class="
                  !overview?.evaluation.shrunkScore
                    ? 'text-[#a1a1aa]'
                    : overview.evaluation.shrunkScore >= 76
                      ? 'text-[#f5c97a]'
                      : overview.evaluation.shrunkScore >= 65
                        ? 'text-[#5eead4]'
                        : 'text-[#fb7185]'
                "
              >
                {{ overview?.evaluation.shrunkScore !== null && overview?.evaluation.shrunkScore !== undefined ? overview.evaluation.shrunkScore.toFixed(1) : "—" }}
              </span>
              <span class="num text-[10px] text-[#71717a]">/100</span>
            </div>
            <div class="num text-[10px] text-[#71717a]">
              {{ overview ? "近 " + overview.evaluation.sampleCount + " 场有效" : "等待同步" }}
            </div>
          </div>

          <div class="mac-well p-2.5">
            <div class="flex items-center justify-between text-[10px] font-medium text-[#a1a1aa]">
              <span>近 {{ stats?.sampleGames ?? 0 }} 场胜率</span>
              <span v-if="stats && stats.sampleGames > 0" class="num text-[9.5px] text-[#7dd3fc]">
                KDA {{ stats.kdaRatio.toFixed(2) }}
              </span>
            </div>
            <div
              class="num mt-0.5 text-[22px] font-bold tracking-tight"
              :class="
                winRatePct === null
                  ? 'text-[#a1a1aa]'
                  : winRatePct >= 55
                    ? 'text-[#4ade80]'
                    : winRatePct <= 45
                      ? 'text-[#fb7185]'
                      : 'text-white'
              "
            >
              {{ winRatePct !== null ? winRatePct + "%" : "—" }}
            </div>
            <div class="num text-[10px] text-[#71717a]">
              {{ stats && stats.sampleGames > 0 ? stats.wins + " 胜 " + stats.losses + " 负" : "暂无样本" }}
            </div>
          </div>
        </div>

        <!-- Main Tier + Audit Pills -->
        <div v-if="overview" class="mt-2.5 flex flex-wrap items-center gap-1.5">
          <span
            class="inline-flex items-center rounded-md border px-2 py-0.5 text-[10.5px] font-semibold"
            :class="tierBadge(overview.evaluation.mainTier).cls"
          >
            {{ tierBadge(overview.evaluation.mainTier).label }}
          </span>
          <span
            v-if="overview.evaluation.winContrastSuffix"
            class="inline-flex items-center rounded-md border border-white/10 bg-white/[0.05] px-2 py-0.5 text-[10px] font-medium text-[#d4d4d8]"
          >
            {{ overview.evaluation.winContrastSuffix }}
          </span>
          <span
            v-if="overview.evaluation.isHunzi"
            class="inline-flex items-center rounded-md border border-[#ffd60a]/35 bg-[#ffd60a]/12 px-2 py-0.5 text-[10px] font-medium text-[#ffe57f]"
            title="输出与承伤贡献显著低于平均但死亡极低"
          >
            混子
          </span>
          <span
            v-if="overview.evaluation.flashAudit.suspicious"
            class="inline-flex items-center gap-1 rounded-md border border-[#f43f5e]/35 bg-[#f43f5e]/12 px-2 py-0.5 text-[10px] font-medium text-[#fda4af]"
            :title="'近 ' + overview.evaluation.flashAudit.flashGames + ' 场含闪现对局中 D 键 ' + overview.evaluation.flashAudit.flashOnD + ' 场 / F 键 ' + overview.evaluation.flashAudit.flashOnF + ' 场'"
          >
            <Zap class="h-3 w-3" />
            闪现位异常
          </span>
          <span
            v-if="overview.evaluation.lowConfidence && overview.evaluation.sampleCount >= 5"
            class="rounded-md border border-white/[0.08] bg-white/[0.03] px-1.5 py-0.5 text-[9.5px] text-[#71717a]"
          >
            低置信
          </span>
          <span
            v-if="overview.evaluation.lcuDegradedGames > 0"
            class="rounded-md border border-[#ffd60a]/25 bg-[#ffd60a]/10 px-1.5 py-0.5 text-[9.5px] text-[#ffe57f]"
          >
            LCU 降级 ×{{ overview.evaluation.lcuDegradedGames }}
          </span>
        </div>

        <!-- Approved 27-Tag Personality Badges (Up to 5, Color-Coded) -->
        <div
          v-if="stats && stats.funTags && stats.funTags.length > 0"
          class="mt-2 flex flex-wrap items-center gap-1.5"
        >
          <span
            v-for="tag in stats.funTags.slice(0, 5)"
            :key="tag.id"
            class="inline-flex cursor-help items-center gap-1 rounded-md border px-2 py-0.5 text-[10.5px] font-medium"
            :class="funTagClass(tag.tone)"
            :title="tag.detail"
          >
            <span class="h-1.5 w-1.5 rounded-full" :class="funTagDotClass(tag.tone)" />
            <span>{{ tag.label }}</span>
          </span>
        </div>

        <!-- 20-Game Averages -->
        <div v-if="stats && stats.sampleGames > 0" class="mt-3 border-t border-white/[0.06] pt-2.5">
          <div class="mb-2 flex items-center justify-between text-[10.5px] text-[#a1a1aa]">
            <span>近 {{ stats.sampleGames }} 场场均</span>
            <span class="num text-[#e4e4e7]">
              {{ stats.avgKills.toFixed(1) }} / <span class="text-[#fb7185]">{{ stats.avgDeaths.toFixed(1) }}</span> / {{ stats.avgAssists.toFixed(1) }}
            </span>
          </div>
          <div class="grid grid-cols-2 gap-1.5">
            <div class="rounded-lg border border-white/[0.05] bg-[#141418] px-2.5 py-1.5">
              <div class="flex items-center justify-between text-[10px]">
                <span class="text-[#a1a1aa]">参团率</span>
                <span class="num font-semibold text-white">{{ stats.avgKpPct.toFixed(1) }}%</span>
              </div>
              <div class="mt-1 h-1 overflow-hidden rounded-full bg-white/[0.07]">
                <div class="h-full rounded-full bg-[#38bdf8]" :style="{ width: Math.min(100, stats.avgKpPct) + '%' }" />
              </div>
            </div>
            <div class="rounded-lg border border-white/[0.05] bg-[#141418] px-2.5 py-1.5">
              <div class="flex items-center justify-between text-[10px]">
                <span class="text-[#a1a1aa]">伤害占比</span>
                <span class="num font-semibold text-[#fca5a5]">{{ stats.avgDmgSharePct.toFixed(1) }}%</span>
              </div>
              <div class="mt-1 h-1 overflow-hidden rounded-full bg-white/[0.07]">
                <div class="h-full rounded-full bg-[#f87171]" :style="{ width: Math.min(100, stats.avgDmgSharePct * 2.5) + '%' }" />
              </div>
            </div>
            <div class="rounded-lg border border-white/[0.05] bg-[#141418] px-2.5 py-1.5">
              <div class="flex items-center justify-between text-[10px]">
                <span class="text-[#a1a1aa]">承伤占比</span>
                <span class="num font-semibold text-[#93c5fd]">{{ stats.avgTankSharePct.toFixed(1) }}%</span>
              </div>
              <div class="mt-1 h-1 overflow-hidden rounded-full bg-white/[0.07]">
                <div class="h-full rounded-full bg-[#60a5fa]" :style="{ width: Math.min(100, stats.avgTankSharePct * 2.5) + '%' }" />
              </div>
            </div>
            <div class="rounded-lg border border-white/[0.05] bg-[#141418] px-2.5 py-1.5">
              <div class="flex items-center justify-between text-[10px]">
                <span class="text-[#a1a1aa]">经济占比</span>
                <span class="num font-semibold text-[#f5c97a]">{{ stats.avgGoldSharePct.toFixed(1) }}%</span>
              </div>
              <div class="mt-1 h-1 overflow-hidden rounded-full bg-white/[0.07]">
                <div class="h-full rounded-full bg-[#f5c97a]" :style="{ width: Math.min(100, stats.avgGoldSharePct * 2.8) + '%' }" />
              </div>
            </div>
          </div>

          <div v-if="isRankedView" class="mt-1.5 grid grid-cols-2 gap-1.5">
            <div class="rounded-lg border border-[#5eead4]/20 bg-[#5eead4]/[0.05] px-2.5 py-1.5">
              <div class="flex items-center justify-between text-[10px]">
                <span class="text-[#a1a1aa]">场均补刀</span>
                <span class="num font-semibold text-[#5eead4]">{{ stats.avgCsPerMin.toFixed(1) }} /分</span>
              </div>
            </div>
            <div class="rounded-lg border border-[#c084fc]/20 bg-[#c084fc]/[0.05] px-2.5 py-1.5">
              <div class="flex items-center justify-between text-[10px]">
                <span class="text-[#a1a1aa]">场均视野</span>
                <span class="num font-semibold text-[#e9d5ff]">{{ stats.avgVisionPerMin.toFixed(2) }} /分</span>
              </div>
            </div>
          </div>

          <!-- Blue / Red Split -->
          <div class="mt-2.5">
            <div class="mb-1 flex items-center justify-between text-[10px]">
              <span class="num text-[#93c5fd]">
                蓝方 {{ stats.blueWins }}胜{{ stats.blueLosses }}负
                <span v-if="sideSplit.blueWr !== null" class="text-[#71717a]">({{ sideSplit.blueWr }}%)</span>
              </span>
              <span class="num text-[#fda4af]">
                红方 {{ stats.redWins }}胜{{ stats.redLosses }}负
                <span v-if="sideSplit.redWr !== null" class="text-[#71717a]">({{ sideSplit.redWr }}%)</span>
              </span>
            </div>
            <div class="flex h-1.5 overflow-hidden rounded-full bg-white/[0.08]">
              <div class="bg-[#3b82f6]" :style="{ width: sideSplit.bluePct + '%' }" />
              <div class="flex-1 bg-[#f43f5e]" />
            </div>
          </div>
        </div>

        <!-- SQLite Local Note -->
        <div v-if="player" class="mt-3 border-t border-white/[0.06] pt-2.5">
          <div class="mb-1 flex items-center justify-between text-[10px] text-[#a1a1aa]">
            <span class="inline-flex items-center gap-1">
              <StickyNote class="h-3 w-3 text-[#7dd3fc]" />
              本地玩家备注 (SQLite)
            </span>
            <span v-if="noteSavedFlash" class="text-[#4ade80]">已保存</span>
          </div>
          <input
            v-model="noteDraft"
            type="text"
            placeholder="记录该玩家打法特征，回车保存..."
            class="h-7.5 w-full rounded-lg border border-white/[0.08] bg-[#121216] px-2.5 text-[11px] text-white placeholder-[#71717a] outline-none transition-colors focus:border-[#3b82f6]/60"
            @keydown.enter="commitNote"
            @blur="commitNote"
          />
        </div>
      </section>

      <!-- Recent Top Champions -->
      <section v-if="stats && stats.topChampions.length > 0" class="mac-card p-3.5">
        <div class="mb-2 flex items-center justify-between">
          <div class="flex items-center gap-1.5 text-[11.5px] font-semibold text-white">
            <Swords class="h-3.5 w-3.5 text-[#5eead4]" />
            <span>常用英雄（近 {{ stats.sampleGames }} 场）</span>
          </div>
          <span class="text-[10px] text-[#71717a]">胜率 / NGA</span>
        </div>
        <div class="flex flex-col gap-1.5">
          <div
            v-for="ch in stats.topChampions"
            :key="ch.championId"
            class="flex items-center gap-2 rounded-lg border border-white/[0.05] bg-[#141418] px-2 py-1.5"
          >
            <img
              v-if="matchesStore.championMeta(ch.championId)?.iconUrl"
              :src="matchesStore.championMeta(ch.championId)!.iconUrl"
              class="h-7 w-7 shrink-0 rounded-lg border border-white/10 object-cover"
            />
            <div class="min-w-0 flex-1">
              <div class="truncate text-[11.5px] font-medium text-[#e4e4e7]">
                {{ matchesStore.championMeta(ch.championId)?.name ?? ("#" + ch.championId) }}
              </div>
              <div class="num text-[9.5px] text-[#71717a]">
                {{ ch.avgKills.toFixed(1) }}/{{ ch.avgDeaths.toFixed(1) }}/{{ ch.avgAssists.toFixed(1) }}
              </div>
            </div>
            <div class="num text-right">
              <div class="text-[11px] font-semibold" :class="ch.wins / ch.games >= 0.55 ? 'text-[#4ade80]' : ch.wins / ch.games <= 0.45 ? 'text-[#fb7185]' : 'text-[#e4e4e7]'">
                {{ Math.round((ch.wins / ch.games) * 100) }}%
              </div>
              <div class="text-[9.5px] text-[#71717a]">{{ ch.wins }}胜{{ ch.losses }}负</div>
            </div>
            <div
              class="num w-8 text-right text-[11px] font-bold"
              :class="!ch.avgScore ? 'text-[#71717a]' : ch.avgScore >= 76 ? 'text-[#f5c97a]' : ch.avgScore >= 65 ? 'text-[#5eead4]' : 'text-[#fb7185]'"
            >
              {{ ch.avgScore ? ch.avgScore.toFixed(1) : "—" }}
            </div>
          </div>
        </div>
      </section>

      <!-- Recent Teammates -->
      <section v-if="stats && stats.recentTeammates.length > 0" class="mac-card p-3.5">
        <div class="mb-2 flex items-center justify-between">
          <div class="flex items-center gap-1.5 text-[11.5px] font-semibold text-white">
            <Users class="h-3.5 w-3.5 text-[#7dd3fc]" />
            <span>近期同队战绩</span>
          </div>
          <span class="text-[10px] text-[#71717a]">同模式 ≥2 场</span>
        </div>
        <div class="flex flex-col gap-1.5">
          <button
            v-for="mate in stats.recentTeammates"
            :key="mate.puuid"
            type="button"
            class="flex cursor-pointer items-center justify-between gap-2 rounded-lg border border-white/[0.05] bg-[#141418] px-2.5 py-1.5 text-left transition-colors hover:border-[#3b82f6]/40 hover:bg-white/[0.04]"
            @click="matchesStore.openPlayerTab(mate)"
          >
            <div class="min-w-0 flex-1">
              <div class="truncate text-[11.5px] font-medium text-[#e4e4e7]">
                {{ mate.gameName || mate.puuid.slice(0, 8) }}
                <span v-if="mate.tagLine" class="text-[10px] text-[#71717a]">#{{ mate.tagLine }}</span>
              </div>
              <div class="num text-[9.5px] text-[#71717a]">同队 {{ mate.games }} 场</div>
            </div>
            <div class="num text-right">
              <div class="text-[11px] font-semibold" :class="mate.wins / mate.games >= 0.55 ? 'text-[#4ade80]' : mate.wins / mate.games <= 0.45 ? 'text-[#fb7185]' : 'text-[#e4e4e7]'">
                {{ Math.round((mate.wins / mate.games) * 100) }}%
              </div>
              <div class="text-[9.5px] text-[#71717a]">{{ mate.wins }}胜 {{ mate.losses }}负</div>
            </div>
          </button>
        </div>
      </section>
    </div>

    <!-- Right Column: Top Rank & Haidou MMR Banner + Queue Filter + Akari Match Cards -->
    <section class="flex min-w-0 flex-col gap-3">
      <!-- TOP BANNER: Solo Rank + Flex Rank + Haidou MMR (Moved to Very Top Above Matches!) -->
      <div v-if="overview" class="grid grid-cols-3 gap-2.5">
        <!-- Solo / Duo Ranked -->
        <div class="mac-card flex items-center justify-between gap-2 px-3.5 py-2.5">
          <div class="min-w-0">
            <div class="flex items-center gap-1.5 text-[10.5px] font-medium text-[#a1a1aa]">
              <Trophy class="h-3.5 w-3.5 text-[#f5c97a]" />
              <span>单双排位</span>
            </div>
            <div class="mt-1 truncate text-[15px] font-bold text-white">
              <template v-if="overview.rankedSummary?.solo">
                {{ overview.rankedSummary.solo.tierZh }} {{ overview.rankedSummary.solo.division }}
              </template>
              <span v-else class="text-[13px] font-medium text-[#71717a]">未定级</span>
            </div>
            <div class="num mt-0.5 text-[10.5px] text-[#71717a]">
              <template v-if="overview.rankedSummary?.solo">
                {{ overview.rankedSummary.solo.lp }} LP · {{ overview.rankedSummary.solo.wins }}胜{{ overview.rankedSummary.solo.losses }}负
                <span v-if="rankWinRate(overview.rankedSummary.solo)" class="ml-1 text-[#a1a1aa]">({{ rankWinRate(overview.rankedSummary.solo) }})</span>
              </template>
              <template v-else>本赛季暂无单双段位</template>
            </div>
          </div>
          <span
            v-if="overview.rankedSummary?.solo"
            class="num shrink-0 rounded-md border border-[#f5c97a]/30 bg-[#f5c97a]/10 px-2 py-0.5 text-[10.5px] font-semibold text-[#fcd34d]"
          >
            {{ overview.rankedSummary.solo.lp }} LP
          </span>
        </div>

        <!-- Flex Ranked -->
        <div class="mac-card flex items-center justify-between gap-2 px-3.5 py-2.5">
          <div class="min-w-0">
            <div class="flex items-center gap-1.5 text-[10.5px] font-medium text-[#a1a1aa]">
              <Users class="h-3.5 w-3.5 text-[#7dd3fc]" />
              <span>灵活排位</span>
            </div>
            <div class="mt-1 truncate text-[15px] font-bold text-white">
              <template v-if="overview.rankedSummary?.flex">
                {{ overview.rankedSummary.flex.tierZh }} {{ overview.rankedSummary.flex.division }}
              </template>
              <span v-else class="text-[13px] font-medium text-[#71717a]">未定级</span>
            </div>
            <div class="num mt-0.5 text-[10.5px] text-[#71717a]">
              <template v-if="overview.rankedSummary?.flex">
                {{ overview.rankedSummary.flex.lp }} LP · {{ overview.rankedSummary.flex.wins }}胜{{ overview.rankedSummary.flex.losses }}负
                <span v-if="rankWinRate(overview.rankedSummary.flex)" class="ml-1 text-[#a1a1aa]">({{ rankWinRate(overview.rankedSummary.flex) }})</span>
              </template>
              <template v-else>本赛季暂无灵活段位</template>
            </div>
          </div>
          <span
            v-if="overview.rankedSummary?.flex"
            class="num shrink-0 rounded-md border border-[#38bdf8]/30 bg-[#38bdf8]/10 px-2 py-0.5 text-[10.5px] font-semibold text-[#7dd3fc]"
          >
            {{ overview.rankedSummary.flex.lp }} LP
          </span>
        </div>

        <!-- Estimated Haidou MMR -->
        <div
          class="mac-card flex items-center justify-between gap-2 px-3.5 py-2.5"
          :title="overview.haidouMmr?.reason || '需同步海克斯大乱斗对局后反推'"
        >
          <div class="min-w-0">
            <div class="flex items-center gap-1.5 text-[10.5px] font-medium text-[#a1a1aa]">
              <Sparkles class="h-3.5 w-3.5 text-[#c084fc]" />
              <span>预估海斗隐藏分</span>
              <span class="rounded bg-white/[0.06] px-1 text-[9px] text-[#a1a1aa]">非官方</span>
            </div>
            <div class="mt-1 flex items-baseline gap-1.5">
              <template v-if="overview.haidouMmr?.available">
                <span class="num text-[16px] font-bold text-white">{{ overview.haidouMmr.estimatedScore }}</span>
                <span class="num text-[10.5px] text-[#a1a1aa]">±{{ overview.haidouMmr.confidenceHalfWidth }}</span>
              </template>
              <span v-else class="text-[12.5px] font-medium text-[#71717a]">锚点不足</span>
            </div>
            <div class="num mt-0.5 truncate text-[10px] text-[#71717a]">
              <template v-if="overview.haidouMmr?.available">
                {{ overview.haidouMmr.validKiwiGames }} 局 · {{ overview.haidouMmr.rankedAnchors }} 锚点 ({{ overview.haidouMmr.coveragePct.toFixed(0) }}%)
              </template>
              <template v-else>{{ overview.haidouMmr?.reason ?? "暂无海斗样本" }}</template>
            </div>
          </div>
          <span
            v-if="overview.haidouMmr?.available && overview.haidouMmr.tierLabel"
            class="shrink-0 rounded-md border border-[#c084fc]/35 bg-[#a855f7]/14 px-2 py-0.5 text-[10.5px] font-semibold text-[#e9d5ff]"
          >
            {{ overview.haidouMmr.tierLabel }}
          </span>
        </div>
      </div>

      <!-- Queue Filter Bar + Deep Collect Controls -->
      <div class="flex flex-wrap items-center justify-between gap-2">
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

        <div class="flex flex-wrap items-center gap-1.5 text-[11px]">
          <span
            v-if="overview"
            class="num rounded-lg border border-white/[0.08] bg-[#18181d] px-2.5 py-1 text-[#a1a1aa]"
          >
            已存 {{ overview.totalStoredInQueue }} 场
          </span>
          <span
            v-if="overview"
            class="rounded-lg border px-2 py-1 text-[10.5px] font-medium"
            :class="
              overview.channelUsed === 'sgp'
                ? 'border-[#38bdf8]/30 bg-[#38bdf8]/10 text-[#7dd3fc]'
                : overview.channelUsed === 'lcu-fallback'
                  ? 'border-[#ffd60a]/30 bg-[#ffd60a]/10 text-[#ffe57f]'
                  : 'border-white/10 bg-[#18181d] text-[#a1a1aa]'
            "
          >
            {{ overview.channelUsed === "sgp" ? "SGP 全量" : overview.channelUsed === "lcu-fallback" ? "LCU 降级" : "本地缓存" }}
          </span>
          <button
            v-if="player"
            type="button"
            title="继续向更早历史深度收集最多 200 局（单次分页 40 局 × 5 页）"
            class="inline-flex h-7 cursor-pointer items-center gap-1 rounded-lg border border-[#5eead4]/25 bg-[#5eead4]/10 px-2.5 text-[11px] font-medium text-[#5eead4] transition-colors hover:bg-[#5eead4]/18 disabled:opacity-50"
            :disabled="matchesStore.isCurrentLoading || matchesStore.isCurrentLoadingMore"
            @click="matchesStore.collectMoreMatches(5)"
          >
            <Layers class="h-3 w-3" :class="matchesStore.isCurrentLoadingMore ? 'animate-pulse' : ''" />
            {{ matchesStore.isCurrentLoadingMore ? "收集中..." : "深度收集 +200" }}
          </button>
          <button
            v-if="player"
            type="button"
            class="inline-flex h-7 cursor-pointer items-center gap-1 rounded-lg border border-white/[0.08] bg-white/[0.05] px-2.5 text-[11px] font-medium text-[#d4d4d8] transition-colors hover:bg-white/[0.1] hover:text-white disabled:opacity-50"
            :disabled="matchesStore.isCurrentLoading"
            @click="matchesStore.refreshCurrent(true)"
          >
            <RefreshCw class="h-3 w-3" :class="matchesStore.isCurrentLoading ? 'animate-spin' : ''" />
            增量同步
          </button>
        </div>
      </div>

      <div
        v-if="overview?.channelNotice"
        class="flex items-center gap-2 rounded-xl border border-[#ffd60a]/30 bg-[#ffd60a]/10 px-3.5 py-2 text-[11.5px] text-[#ffe57f]"
      >
        <AlertTriangle class="h-3.5 w-3.5 shrink-0" />
        <span>{{ overview.channelNotice }}</span>
      </div>

      <div
        v-if="matchesStore.currentError"
        class="rounded-xl border border-[#f43f5e]/35 bg-[#f43f5e]/12 px-3.5 py-2.5 text-[12px] text-[#fda4af]"
      >
        同步战绩失败：{{ matchesStore.currentError }}
      </div>

      <div
        v-if="matchesStore.isCurrentLoading && (!overview || overview.matches.length === 0)"
        class="mac-well flex flex-col items-center justify-center py-16 text-center"
      >
        <RefreshCw class="mb-3 h-6 w-6 animate-spin text-[#5eead4]" />
        <div class="text-[13.5px] font-medium text-white">正在通过 SGP / LCU 同步历史战绩...</div>
        <div class="mt-1 text-[11.5px] text-[#71717a]">首次同步将自动增量落库至本地 SQLite</div>
      </div>

      <!-- LeagueAkari-Style Match History List -->
      <div v-else-if="overview && overview.matches.length > 0" class="flex flex-col gap-2">
        <div
          v-for="m in overview.matches"
          :key="m.gameId"
          class="overflow-hidden rounded-[10px] border transition-colors"
          :class="m.isRemake ? 'match-card-remake' : m.me.win ? 'match-card-win' : 'match-card-loss'"
        >
          <!-- Collapsed Akari-Style Row -->
          <div
            class="flex cursor-pointer items-center gap-3 px-3.5 py-2.5 transition-colors hover:bg-white/[0.02]"
            @click="toggleExpand(m.gameId)"
          >
            <!-- Left: Champ + Result + Mode/Duration -->
            <div class="flex w-[142px] shrink-0 flex-col justify-between gap-1.5">
              <div class="flex items-center gap-2">
                <div class="relative h-11 w-11 shrink-0">
                  <img
                    v-if="matchesStore.championMeta(m.me.championId)?.iconUrl"
                    :src="matchesStore.championMeta(m.me.championId)!.iconUrl"
                    :alt="matchesStore.championMeta(m.me.championId)!.name"
                    class="h-11 w-11 rounded-lg border-2 object-cover"
                    :class="m.isRemake ? 'border-[#a1a1aa]/70' : m.me.win ? 'border-[#60a5fa]/80' : 'border-[#fb7185]/80'"
                  />
                  <span class="num absolute -bottom-1 -right-1 rounded bg-black/85 px-1 text-[9px] font-semibold text-[#e4e4e7] ring-1 ring-white/15">
                    {{ m.me.champLevel }}
                  </span>
                </div>
                <div class="min-w-0">
                  <div
                    class="text-[13px] font-bold leading-tight"
                    :class="m.isRemake ? 'text-[#a1a1aa]' : m.me.win ? 'text-[#60a5fa]' : 'text-[#fb7185]'"
                  >
                    {{ m.isRemake ? "重开" : m.me.win ? "胜利" : "失败" }}
                  </div>
                  <div class="mt-0.5 truncate text-[11px] font-medium text-[#e4e4e7]">
                    {{ matchesStore.championMeta(m.me.championId)?.name ?? ("#" + m.me.championId) }}
                  </div>
                </div>
              </div>
              <div class="num truncate text-[10px] text-[#a1a1aa]">
                {{ queueLabel(m.queueId, m.gameMode) }} · {{ formatDuration(m.gameDurationSec) }} · {{ formatRelativeTime(m.gameCreationMs) }}
              </div>
            </div>

            <!-- Middle: Top (Spells + Augments + KDA + Dmg% + NGA) / Bottom (Items + Akari Match Pills) -->
            <div class="flex min-w-0 flex-1 flex-col gap-2">
              <!-- Top Half -->
              <div class="flex flex-wrap items-center gap-3">
                <!-- Spells -->
                <div class="flex flex-col gap-0.5">
                  <img
                    v-if="matchesStore.summonerSpellIconUrl(m.me.spell1Id)"
                    :src="matchesStore.summonerSpellIconUrl(m.me.spell1Id)!"
                    class="h-4.5 w-4.5 rounded-[4px] object-cover"
                  />
                  <img
                    v-if="matchesStore.summonerSpellIconUrl(m.me.spell2Id)"
                    :src="matchesStore.summonerSpellIconUrl(m.me.spell2Id)!"
                    class="h-4.5 w-4.5 rounded-[4px] object-cover"
                  />
                </div>

                <!-- KIWI Augments -->
                <div v-if="isKiwiMatch(m) && m.me.augments.length > 0" class="flex items-center gap-1">
                  <div
                    v-for="augId in m.me.augments.slice(0, 4)"
                    :key="augId"
                    class="grid h-6 w-6 place-items-center overflow-hidden rounded border p-0.5"
                    :class="augBorder(augId)"
                    :title="augTitle(augId)"
                  >
                    <img
                      v-if="matchesStore.augmentMeta(augId)?.iconUrl"
                      :src="matchesStore.augmentMeta(augId)!.iconUrl"
                      class="h-full w-full object-contain"
                    />
                    <Sparkles v-else class="h-3 w-3 text-[#d8b4fe]" />
                  </div>
                </div>

                <!-- KDA + KP -->
                <div class="num min-w-[82px] text-center leading-tight">
                  <div class="text-[14px] font-bold text-white">
                    {{ m.me.kills }} / <span class="text-[#fb7185]">{{ m.me.deaths }}</span> / {{ m.me.assists }}
                  </div>
                  <div class="mt-0.5 text-[10.5px] text-[#a1a1aa]">
                    {{ myKdaRatio(m) }} ({{ myKpPct(m) }}%)
                  </div>
                </div>

                <!-- Damage Share% + Total Damage -->
                <div class="num min-w-[78px] text-center leading-tight">
                  <div class="text-[13.5px] font-bold text-white">{{ myDamageSharePct(m) }}%</div>
                  <div class="mt-0.5 text-[10.5px] text-[#a1a1aa]">
                    {{ Math.round(m.me.damageToChampions).toLocaleString() }} 伤害
                  </div>
                </div>

                <!-- NGA Score Badge -->
                <div class="num ml-auto text-right leading-tight">
                  <div
                    class="text-[14px] font-bold"
                    :class="
                      !m.me.score
                        ? 'text-[#71717a]'
                        : m.me.score.finalScore >= 79
                          ? 'text-[#f5c97a]'
                          : m.me.score.finalScore >= 64
                            ? 'text-[#5eead4]'
                            : 'text-[#fb7185]'
                    "
                  >
                    {{ m.me.score ? m.me.score.finalScore.toFixed(1) : "—" }}
                  </div>
                  <div class="text-[9.5px] text-[#a1a1aa]">
                    {{ m.me.score ? m.me.score.dominantRole : "不计分" }}
                  </div>
                </div>
              </div>

              <!-- Bottom Half: 6 Items + Trinket + Akari Single-Match Highlight Pills -->
              <div class="flex flex-wrap items-center gap-1.5">
                <div class="flex items-center gap-0.5">
                  <div
                    v-for="(itemId, idx) in m.me.items.slice(0, 7)"
                    :key="idx"
                    class="h-6 w-6 overflow-hidden border border-white/10 bg-black/45"
                    :class="idx === 6 ? 'ml-0.5 rounded-full' : 'rounded-[4px]'"
                    :title="matchesStore.itemMeta(itemId)?.name ?? (itemId ? '装备 #' + itemId : '空栏位')"
                  >
                    <img
                      v-if="itemId && matchesStore.itemMeta(itemId)?.iconUrl"
                      :src="matchesStore.itemMeta(itemId)!.iconUrl"
                      class="h-full w-full object-cover"
                    />
                  </div>
                </div>
                <div class="flex flex-wrap items-center gap-1">
                  <span
                    v-for="pill in computeSingleMatchPills(m, m.me, 5)"
                    :key="pill.key"
                    class="cursor-help rounded px-1.5 py-0.5 text-[10px] font-semibold leading-none"
                    :class="pill.cls"
                    :title="pill.title"
                  >
                    {{ pill.label }}
                  </span>
                </div>
              </div>
            </div>

            <!-- Right: Akari 2-Column Compact 5v5 Mini Roster -->
            <div class="hidden w-[186px] shrink-0 grid-cols-2 gap-x-2 gap-y-0.5 xl:grid" @click.stop>
              <div v-for="teamId in [100, 200]" :key="teamId" class="flex min-w-0 flex-col gap-0.5">
                <button
                  v-for="p in teamParticipants(m, teamId)"
                  :key="p.puuid || p.championId + p.gameName"
                  type="button"
                  class="flex min-w-0 cursor-pointer items-center gap-1 text-left text-[10px] leading-tight hover:text-[#7dd3fc]"
                  :class="p.puuid === overview.puuid ? 'font-bold text-white' : 'text-[#a1a1aa]'"
                  :title="p.gameName + (p.tagLine ? '#' + p.tagLine : '')"
                  @click="matchesStore.openPlayerTab(p)"
                >
                  <img
                    v-if="matchesStore.championMeta(p.championId)?.iconUrl"
                    :src="matchesStore.championMeta(p.championId)!.iconUrl"
                    class="h-3.5 w-3.5 shrink-0 rounded-[3px] object-cover"
                  />
                  <span class="truncate">{{ p.gameName || "未知" }}</span>
                </button>
              </div>
            </div>

            <ChevronDown
              class="h-4 w-4 shrink-0 text-[#71717a] transition-transform duration-150"
              :class="expandedGameId === m.gameId ? 'rotate-180 text-white' : ''"
            />
          </div>

          <!-- Expanded Akari 5-Tab Detail Panel -->
          <MatchDetailPanel
            v-if="expandedGameId === m.gameId"
            :match="m"
            :active-puuid="overview.puuid"
          />
        </div>

        <!-- Deep Collection Footer -->
        <div class="mac-well flex flex-wrap items-center justify-between gap-2 px-4 py-2.5 text-[11.5px]">
          <span class="num text-[#a1a1aa]">
            已展示 {{ overview.matches.length }} 场 · SQLite 本地已存 {{ overview.totalStoredInQueue }} 场
            <template v-if="overview.channelUsed === 'lcu-fallback'">
              （当前为 LCU 降级通道，约限近 20 场）
            </template>
          </span>
          <div class="flex items-center gap-2">
            <button
              v-if="overview.canLoadMore || overview.matches.length < overview.totalStoredInQueue || appStore.connection.sgpReady"
              type="button"
              class="inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-lg border border-white/12 bg-white/[0.06] px-3 text-[11.5px] font-medium text-white transition-colors hover:bg-white/[0.12] disabled:opacity-50"
              :disabled="matchesStore.isCurrentLoadingMore || matchesStore.isCurrentLoading"
              @click="matchesStore.collectMoreMatches(4)"
            >
              <RefreshCw v-if="matchesStore.isCurrentLoadingMore" class="h-3.5 w-3.5 animate-spin text-[#5eead4]" />
              <Download v-else class="h-3.5 w-3.5 text-[#5eead4]" />
              <span>{{ matchesStore.isCurrentLoadingMore ? "正在分页收集更早对局..." : "继续收集更多 (+160 局)" }}</span>
            </button>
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
        <h3 class="text-[14.5px] font-semibold text-white">
          {{ appStore.connection.connected ? "该模式下暂无已同步战绩" : "未检测到英雄联盟客户端" }}
        </h3>
        <p class="mt-2 max-w-md text-[12px] leading-relaxed text-[#a1a1aa]">
          {{
            appStore.connection.connected
              ? "点击右上角「增量同步」或「深度收集 +200」从 SGP / LCU 拉取真实历史战绩并落库至本地 SQLite。"
              : "请先启动英雄联盟客户端（支持 WeGame 管理员启动）。连接后会自动加载当前召唤师并支持顶部搜索任意玩家。"
          }}
        </p>
      </div>
    </section>
  </div>
</template>
