<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { useAppStore } from "@/stores/app";
import { useMatchesStore } from "@/stores/matches";
import type { FunTagTone, MainTier, QueueFilter, ScoredMatchItem, ScoredParticipant } from "@/types/ipc";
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
} from "lucide-vue-next";

const appStore = useAppStore();
const matchesStore = useMatchesStore();

const expandedGameId = ref<number | null>(null);
const noteDraft = ref("");
const noteSavedFlash = ref(false);

const overview = computed(() => matchesStore.currentOverview);
const player = computed(() => matchesStore.activeTab);
const stats = computed(() => overview.value?.profileStats ?? null);
const isRankedView = computed(() => matchesStore.queueFilter === "ranked");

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
      return "border-[#f5c97a]/45 bg-[#f5c97a]/14 text-[#fcd34d]";
    case "style":
      return "border-[#38bdf8]/35 bg-[#38bdf8]/12 text-[#7dd3fc]";
    case "meme":
      return "border-[#c084fc]/45 bg-[#a855f7]/16 text-[#e9d5ff]";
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
      return { label: "下等马", cls: "border-[#ff6961]/35 bg-[#ff453a]/12 text-[#ff8a80]" };
    default:
      return { label: "样本不足", cls: "border-white/10 bg-white/[0.04] text-[#8d98ab]" };
  }
}

function formatDuration(sec: number): string {
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  return m + "分" + String(s).padStart(2, "0") + "秒";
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

function formatK(val: number): string {
  if (val >= 10000) return (val / 1000).toFixed(1) + "k";
  return Math.round(val).toString();
}

function formatCsPerMin(cs: number, durationSec: number): string {
  const mins = Math.max(1, durationSec / 60);
  return (cs / mins).toFixed(1);
}

function toggleExpand(gameId: number) {
  expandedGameId.value = expandedGameId.value === gameId ? null : gameId;
}

function teamParticipants(m: ScoredMatchItem, teamId: number): ScoredParticipant[] {
  return m.participants.filter((p) => p.teamId === teamId);
}

function teamSummary(m: ScoredMatchItem, teamId: number) {
  const ps = teamParticipants(m, teamId);
  const kills = ps.reduce((s, p) => s + p.kills, 0);
  const deaths = ps.reduce((s, p) => s + p.deaths, 0);
  const assists = ps.reduce((s, p) => s + p.assists, 0);
  const gold = ps.reduce((s, p) => s + p.goldEarned, 0);
  const dmg = ps.reduce((s, p) => s + p.damageToChampions, 0);
  const win = ps[0]?.win ?? false;
  return { kills, deaths, assists, gold, dmg, win };
}

function maxMatchDmg(m: ScoredMatchItem): number {
  return Math.max(1, ...m.participants.map((p) => p.damageToChampions));
}

function maxMatchTank(m: ScoredMatchItem): number {
  return Math.max(1, ...m.participants.map((p) => p.damageTaken + p.damageSelfMitigated));
}

function augmentBorderClass(augId: number): string {
  const meta = matchesStore.augmentMeta(augId);
  if (!meta) return "border-[#c084fc]/40 bg-[#a855f7]/12";
  if (meta.level === "kPrismatic") return "border-[#d8b4fe]/70 bg-[#a855f7]/20";
  if (meta.level === "kGold") return "border-[#f5c97a]/65 bg-[#f5c97a]/18";
  return "border-[#94a3b8]/55 bg-[#64748b]/18";
}

function augmentTooltip(augId: number): string {
  const meta = matchesStore.augmentMeta(augId);
  if (!meta) return "海克斯强化 #" + augId;
  return meta.name + " [" + meta.levelZh + "]\n" + (meta.tooltip || "");
}

function isKiwiMatch(m: ScoredMatchItem): boolean {
  return m.queueId === 2400 || m.queueId === 3270;
}

function isSrMatch(m: ScoredMatchItem): boolean {
  return m.queueId === 420 || m.queueId === 440;
}

function switchQueue(q: QueueFilter) {
  expandedGameId.value = null;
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
  <div class="mx-auto grid max-w-[1340px] grid-cols-[336px_minmax(0,1fr)] gap-5">
    <!-- Left Column: Summoner Profile + 20-Game NGA Score + Akari Stats + Teammates + Haidou MMR -->
    <div class="flex flex-col gap-3.5">
      <!-- Profile & NGA Score Overview Card -->
      <section class="mac-card p-4">
        <div class="flex items-center gap-3">
          <div
            class="relative grid h-12 w-12 shrink-0 place-items-center overflow-hidden rounded-2xl border border-white/12 bg-gradient-to-b from-[#2b3242] to-[#1a1f2b] text-[14px] font-semibold text-[#f5c97a] shadow-[inset_0_1px_0_rgba(255,255,255,0.14)]"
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
            <h2 class="truncate text-[15.5px] font-semibold tracking-tight text-white">
              <template v-if="player">
                {{ player.gameName || player.puuid.slice(0, 10) }}
                <span v-if="player.tagLine" class="ml-1 text-[12px] font-normal text-[#7e8a9e]">
                  #{{ player.tagLine }}
                </span>
              </template>
              <template v-else>等待客户端连接</template>
            </h2>
            <div class="mt-0.5 flex flex-wrap items-center gap-1.5 text-[10.5px] text-[#7c879b]">
              <span v-if="player && player.summonerLevel > 0" class="num text-[#9aa5b8]">
                Lv.{{ player.summonerLevel }}
              </span>
              <span v-if="player && player.summonerLevel > 0">·</span>
              <span>{{ sourceLabel }}</span>
              <span v-if="appStore.connection.sgpRegion">· {{ appStore.connection.sgpRegion }}</span>
            </div>
          </div>
        </div>

        <!-- NGA Score + Winrate Hero Row -->
        <div class="mt-3.5 grid grid-cols-2 gap-2.5">
          <div class="mac-well p-3">
            <div class="flex items-center justify-between text-[10.5px] font-medium text-[#8d98ab]">
              <span>NGA Score</span>
              <span class="num text-[9.5px] text-[#6d788b]">{{ queueTitle }}</span>
            </div>
            <div class="mt-1 flex items-baseline gap-1.5">
              <span
                class="num text-[24px] font-bold tracking-tight"
                :class="
                  !overview?.evaluation.shrunkScore
                    ? 'text-[#9aa5b8]'
                    : overview.evaluation.shrunkScore >= 76
                      ? 'text-[#f5c97a]'
                      : overview.evaluation.shrunkScore >= 65
                        ? 'text-[#5eead4]'
                        : 'text-[#ff8a80]'
                "
              >
                {{ overview?.evaluation.shrunkScore !== null && overview?.evaluation.shrunkScore !== undefined ? overview.evaluation.shrunkScore.toFixed(1) : "—" }}
              </span>
              <span class="num text-[10px] text-[#6d788b]">/100</span>
            </div>
            <div class="num mt-0.5 text-[10px] text-[#7c879b]">
              {{ overview ? "近 " + overview.evaluation.sampleCount + " 场有效对局" : "等待同步" }}
            </div>
          </div>

          <div class="mac-well p-3">
            <div class="flex items-center justify-between text-[10.5px] font-medium text-[#8d98ab]">
              <span>近 {{ stats?.sampleGames ?? 0 }} 场胜率</span>
              <span v-if="stats && stats.sampleGames > 0" class="num text-[9.5px] text-[#7dd3fc]">
                KDA {{ stats.kdaRatio.toFixed(2) }}
              </span>
            </div>
            <div
              class="num mt-1 text-[24px] font-bold tracking-tight"
              :class="
                winRatePct === null
                  ? 'text-[#9aa5b8]'
                  : winRatePct >= 55
                    ? 'text-[#6ee7b7]'
                    : winRatePct <= 45
                      ? 'text-[#ff6961]'
                      : 'text-white'
              "
            >
              {{ winRatePct !== null ? winRatePct + "%" : "—" }}
            </div>
            <div class="num mt-0.5 text-[10px] text-[#7c879b]">
              {{ stats && stats.sampleGames > 0 ? stats.wins + " 胜 " + stats.losses + " 负" : "暂无样本" }}
            </div>
          </div>
        </div>

        <!-- Tier Badges & Audit Pills -->
        <div v-if="overview" class="mt-2.5 flex flex-wrap items-center gap-1.5">
          <span
            class="inline-flex items-center rounded-md border px-2 py-0.5 text-[11px] font-semibold"
            :class="tierBadge(overview.evaluation.mainTier).cls"
          >
            {{ tierBadge(overview.evaluation.mainTier).label }}
          </span>
          <span
            v-if="overview.evaluation.winContrastSuffix"
            class="inline-flex items-center rounded-md border border-white/10 bg-white/[0.05] px-2 py-0.5 text-[10.5px] font-medium text-[#d5dce8]"
          >
            {{ overview.evaluation.winContrastSuffix }}
          </span>
          <span
            v-if="overview.evaluation.isHunzi"
            class="inline-flex items-center rounded-md border border-[#ffd60a]/35 bg-[#ffd60a]/12 px-2 py-0.5 text-[10.5px] font-medium text-[#ffe57f]"
            title="输出与承伤贡献显著低于平均但死亡极低"
          >
            混子
          </span>
          <span
            v-if="overview.evaluation.flashAudit.suspicious"
            class="inline-flex items-center gap-1 rounded-md border border-[#ff453a]/35 bg-[#ff453a]/12 px-2 py-0.5 text-[10.5px] font-medium text-[#ff8a80]"
            :title="'近 ' + overview.evaluation.flashAudit.flashGames + ' 场含闪现对局中 D 键 ' + overview.evaluation.flashAudit.flashOnD + ' 场 / F 键 ' + overview.evaluation.flashAudit.flashOnF + ' 场'"
          >
            <Zap class="h-3 w-3" />
            闪现位异常
          </span>
          <span
            v-if="overview.evaluation.lowConfidence && overview.evaluation.sampleCount >= 5"
            class="rounded-md border border-white/[0.08] bg-white/[0.03] px-1.5 py-0.5 text-[10px] text-[#7c879b]"
          >
            低置信
          </span>
          <span
            v-if="overview.evaluation.lcuDegradedGames > 0"
            class="rounded-md border border-[#ffd60a]/25 bg-[#ffd60a]/10 px-1.5 py-0.5 text-[10px] text-[#ffe57f]"
            title="LCU 降级通道不含队友治盾字段，软辅维度已按剩余权重重归一化"
          >
            LCU 降级 ×{{ overview.evaluation.lcuDegradedGames }}
          </span>
        </div>

        <!-- Approved Fun / Personality Tags (Up to 5, Color-Coded by Tone) -->
        <div
          v-if="stats && stats.funTags && stats.funTags.length > 0"
          class="mt-2 flex flex-wrap items-center gap-1.5"
        >
          <span
            v-for="tag in stats.funTags.slice(0, 5)"
            :key="tag.id"
            class="inline-flex cursor-help items-center gap-1 rounded-md border px-2 py-0.5 text-[10.5px] font-medium transition-opacity hover:opacity-95"
            :class="funTagClass(tag.tone)"
            :title="tag.detail"
          >
            <span class="h-1.5 w-1.5 rounded-full" :class="funTagDotClass(tag.tone)" />
            <span>{{ tag.label }}</span>
          </span>
        </div>

        <!-- Akari/HexBox 20-Game Metrics Grid -->
        <div v-if="stats && stats.sampleGames > 0" class="mt-3.5 border-t border-white/[0.06] pt-3">
          <div class="mb-2 flex items-center justify-between text-[11px] font-medium text-[#9aa5b8]">
            <span>近 {{ stats.sampleGames }} 场场均表现</span>
            <span class="num text-[11px] text-[#e5ebf5]">
              {{ stats.avgKills.toFixed(1) }} / <span class="text-[#ff8a80]">{{ stats.avgDeaths.toFixed(1) }}</span> / {{ stats.avgAssists.toFixed(1) }}
            </span>
          </div>

          <div class="grid grid-cols-2 gap-2">
            <div class="rounded-lg border border-white/[0.06] bg-white/[0.025] px-2.5 py-1.5">
              <div class="flex items-center justify-between text-[10.5px]">
                <span class="text-[#8d98ab]">参团率</span>
                <span class="num font-semibold text-[#e5ebf5]">{{ stats.avgKpPct.toFixed(1) }}%</span>
              </div>
              <div class="mt-1 h-1 overflow-hidden rounded-full bg-white/[0.07]">
                <div class="h-full rounded-full bg-[#38bdf8]" :style="{ width: Math.min(100, stats.avgKpPct) + '%' }" />
              </div>
            </div>
            <div class="rounded-lg border border-white/[0.06] bg-white/[0.025] px-2.5 py-1.5">
              <div class="flex items-center justify-between text-[10.5px]">
                <span class="text-[#8d98ab]">伤害占比</span>
                <span class="num font-semibold text-[#fca5a5]">{{ stats.avgDmgSharePct.toFixed(1) }}%</span>
              </div>
              <div class="mt-1 h-1 overflow-hidden rounded-full bg-white/[0.07]">
                <div class="h-full rounded-full bg-[#f87171]" :style="{ width: Math.min(100, stats.avgDmgSharePct * 2.5) + '%' }" />
              </div>
            </div>
            <div class="rounded-lg border border-white/[0.06] bg-white/[0.025] px-2.5 py-1.5">
              <div class="flex items-center justify-between text-[10.5px]">
                <span class="text-[#8d98ab]">承伤占比</span>
                <span class="num font-semibold text-[#7dd3fc]">{{ stats.avgTankSharePct.toFixed(1) }}%</span>
              </div>
              <div class="mt-1 h-1 overflow-hidden rounded-full bg-white/[0.07]">
                <div class="h-full rounded-full bg-[#60a5fa]" :style="{ width: Math.min(100, stats.avgTankSharePct * 2.5) + '%' }" />
              </div>
            </div>
            <div class="rounded-lg border border-white/[0.06] bg-white/[0.025] px-2.5 py-1.5">
              <div class="flex items-center justify-between text-[10.5px]">
                <span class="text-[#8d98ab]">经济占比</span>
                <span class="num font-semibold text-[#f5c97a]">{{ stats.avgGoldSharePct.toFixed(1) }}%</span>
              </div>
              <div class="mt-1 h-1 overflow-hidden rounded-full bg-white/[0.07]">
                <div class="h-full rounded-full bg-[#f5c97a]" :style="{ width: Math.min(100, stats.avgGoldSharePct * 2.8) + '%' }" />
              </div>
            </div>
          </div>

          <!-- Ranked Summoner's Rift Extra Metrics: CS/min & Vision/min -->
          <div v-if="isRankedView" class="mt-2 grid grid-cols-2 gap-2">
            <div class="rounded-lg border border-[#5eead4]/20 bg-[#5eead4]/[0.05] px-2.5 py-1.5">
              <div class="flex items-center justify-between text-[10.5px]">
                <span class="text-[#9aa5b8]">场均补刀</span>
                <span class="num font-semibold text-[#5eead4]">{{ stats.avgCsPerMin.toFixed(1) }} /分</span>
              </div>
            </div>
            <div class="rounded-lg border border-[#c084fc]/20 bg-[#c084fc]/[0.05] px-2.5 py-1.5">
              <div class="flex items-center justify-between text-[10.5px]">
                <span class="text-[#9aa5b8]">场均视野</span>
                <span class="num font-semibold text-[#e9d5ff]">{{ stats.avgVisionPerMin.toFixed(2) }} /分</span>
              </div>
            </div>
          </div>

          <!-- Blue / Red Side Split -->
          <div class="mt-3">
            <div class="mb-1 flex items-center justify-between text-[10.5px]">
              <span class="num text-[#7dd3fc]">
                蓝方 {{ stats.blueWins }}胜{{ stats.blueLosses }}负
                <span v-if="sideSplit.blueWr !== null" class="text-[#6d788b]">({{ sideSplit.blueWr }}%)</span>
              </span>
              <span class="num text-[#ff8a80]">
                红方 {{ stats.redWins }}胜{{ stats.redLosses }}负
                <span v-if="sideSplit.redWr !== null" class="text-[#6d788b]">({{ sideSplit.redWr }}%)</span>
              </span>
            </div>
            <div class="flex h-1.5 overflow-hidden rounded-full bg-white/[0.08]">
              <div class="bg-[#38bdf8]" :style="{ width: sideSplit.bluePct + '%' }" />
              <div class="flex-1 bg-[#ff6961]" />
            </div>
          </div>
        </div>

        <!-- SQLite Local Note -->
        <div v-if="player" class="mt-3.5 border-t border-white/[0.06] pt-3">
          <div class="mb-1.5 flex items-center justify-between text-[10.5px] text-[#8d98ab]">
            <span class="inline-flex items-center gap-1">
              <StickyNote class="h-3 w-3 text-[#7dd3fc]" />
              本地玩家备注 (SQLite)
            </span>
            <span v-if="noteSavedFlash" class="text-[#6ee7b7]">已保存</span>
          </div>
          <input
            v-model="noteDraft"
            type="text"
            placeholder="记录该玩家打法特征，回车保存..."
            class="h-8 w-full rounded-lg border border-white/[0.08] bg-black/30 px-2.5 text-[11.5px] text-white placeholder-[#6b7689] outline-none transition-colors focus:border-[#38bdf8]/50"
            @keydown.enter="commitNote"
            @blur="commitNote"
          />
        </div>
      </section>

      <!-- Recent Top Champions Card -->
      <section v-if="stats && stats.topChampions.length > 0" class="mac-card p-4">
        <div class="mb-2.5 flex items-center justify-between">
          <div class="flex items-center gap-1.5 text-[12px] font-semibold text-white">
            <Swords class="h-3.5 w-3.5 text-[#5eead4]" />
            <span>常用英雄（近 {{ stats.sampleGames }} 场）</span>
          </div>
          <span class="text-[10px] text-[#6d788b]">场次 / 胜率 / NGA</span>
        </div>
        <div class="flex flex-col gap-1.5">
          <div
            v-for="ch in stats.topChampions"
            :key="ch.championId"
            class="flex items-center gap-2.5 rounded-lg border border-white/[0.05] bg-white/[0.025] px-2.5 py-1.5"
          >
            <img
              v-if="matchesStore.championMeta(ch.championId)?.iconUrl"
              :src="matchesStore.championMeta(ch.championId)!.iconUrl"
              class="h-7 w-7 shrink-0 rounded-lg border border-white/10 object-cover"
            />
            <div class="min-w-0 flex-1">
              <div class="truncate text-[12px] font-medium text-[#e5ebf5]">
                {{ matchesStore.championMeta(ch.championId)?.name ?? ("#" + ch.championId) }}
              </div>
              <div class="num text-[10px] text-[#7c879b]">
                {{ ch.avgKills.toFixed(1) }}/{{ ch.avgDeaths.toFixed(1) }}/{{ ch.avgAssists.toFixed(1) }}
              </div>
            </div>
            <div class="num text-right">
              <div class="text-[11px] font-semibold" :class="ch.wins / ch.games >= 0.55 ? 'text-[#6ee7b7]' : ch.wins / ch.games <= 0.45 ? 'text-[#ff8a80]' : 'text-[#dbe3ef]'">
                {{ Math.round((ch.wins / ch.games) * 100) }}%
              </div>
              <div class="text-[9.5px] text-[#7c879b]">{{ ch.wins }}胜{{ ch.losses }}负</div>
            </div>
            <div
              class="num w-9 text-right text-[11.5px] font-bold"
              :class="!ch.avgScore ? 'text-[#707b8f]' : ch.avgScore >= 76 ? 'text-[#f5c97a]' : ch.avgScore >= 65 ? 'text-[#5eead4]' : 'text-[#ff8a80]'"
            >
              {{ ch.avgScore ? ch.avgScore.toFixed(1) : "—" }}
            </div>
          </div>
        </div>
      </section>

      <!-- Recent Teammates W/L Card -->
      <section v-if="stats && stats.recentTeammates.length > 0" class="mac-card p-4">
        <div class="mb-2.5 flex items-center justify-between">
          <div class="flex items-center gap-1.5 text-[12px] font-semibold text-white">
            <Users class="h-3.5 w-3.5 text-[#7dd3fc]" />
            <span>近期同队战绩</span>
          </div>
          <span class="text-[10px] text-[#6d788b]">同模式 ≥2 场</span>
        </div>
        <div class="flex flex-col gap-1.5">
          <button
            v-for="mate in stats.recentTeammates"
            :key="mate.puuid"
            type="button"
            class="flex cursor-pointer items-center justify-between gap-2 rounded-lg border border-white/[0.05] bg-white/[0.025] px-2.5 py-1.5 text-left transition-colors hover:border-[#38bdf8]/35 hover:bg-white/[0.05]"
            @click="matchesStore.openPlayerTab(mate)"
          >
            <div class="min-w-0 flex-1">
              <div class="truncate text-[12px] font-medium text-[#e5ebf5]">
                {{ mate.gameName || mate.puuid.slice(0, 8) }}
                <span v-if="mate.tagLine" class="text-[10px] text-[#6d788b]">#{{ mate.tagLine }}</span>
              </div>
              <div class="num text-[10px] text-[#7c879b]">同队 {{ mate.games }} 场</div>
            </div>
            <div class="num text-right">
              <div
                class="text-[11.5px] font-semibold"
                :class="mate.wins / mate.games >= 0.55 ? 'text-[#6ee7b7]' : mate.wins / mate.games <= 0.45 ? 'text-[#ff8a80]' : 'text-[#e5ebf5]'"
              >
                {{ Math.round((mate.wins / mate.games) * 100) }}%
              </div>
              <div class="text-[9.5px] text-[#7c879b]">{{ mate.wins }}胜 {{ mate.losses }}负</div>
            </div>
          </button>
        </div>
      </section>

      <!-- Estimated Haidou MMR (KIWI Only) -->
      <section v-if="matchesStore.queueFilter === 'kiwi' && overview?.haidouMmr" class="mac-card p-4">
        <div class="flex items-center justify-between gap-2">
          <div class="flex items-center gap-1.5 text-[12.5px] font-semibold text-white">
            <Sparkles class="h-3.5 w-3.5 text-[#7dd3fc]" />
            <span>预估海斗隐藏分</span>
          </div>
          <span
            class="rounded-md border border-[#38bdf8]/25 bg-[#38bdf8]/10 px-1.5 py-0.5 text-[9.5px] font-medium text-[#7dd3fc]"
          >
            非官方 · 本地反推
          </span>
        </div>

        <div v-if="overview.haidouMmr.available" class="mt-3">
          <div class="flex items-baseline justify-between">
            <div class="flex items-baseline gap-1.5">
              <span class="num text-[24px] font-bold tracking-tight text-white">
                {{ overview.haidouMmr.estimatedScore }}
              </span>
              <span class="num text-[11.5px] text-[#8d98ab]">
                ± {{ overview.haidouMmr.confidenceHalfWidth }}
              </span>
            </div>
            <span
              class="rounded-md border border-[#f5c97a]/35 bg-[#f5c97a]/12 px-2 py-0.5 text-[11px] font-semibold text-[#f5c97a]"
            >
              {{ overview.haidouMmr.tierLabel }}
            </span>
          </div>

          <div class="mt-2.5 grid grid-cols-3 gap-2 text-center">
            <div class="mac-well px-2 py-1.5">
              <div class="text-[9.5px] text-[#7c879b]">有效海斗</div>
              <div class="num text-[12px] font-semibold text-white">
                {{ overview.haidouMmr.validKiwiGames }} 场
              </div>
            </div>
            <div class="mac-well px-2 py-1.5">
              <div class="text-[9.5px] text-[#7c879b]">排位锚点</div>
              <div class="num text-[12px] font-semibold text-[#7dd3fc]">
                {{ overview.haidouMmr.rankedAnchors }} 人
              </div>
            </div>
            <div class="mac-well px-2 py-1.5">
              <div class="text-[9.5px] text-[#7c879b]">覆盖率</div>
              <div class="num text-[12px] font-semibold text-[#5eead4]">
                {{ overview.haidouMmr.coveragePct.toFixed(1) }}%
              </div>
            </div>
          </div>
        </div>

        <p class="mt-2.5 text-[11px] leading-relaxed text-[#8d98ab]">
          {{ overview.haidouMmr.reason }}
        </p>
      </section>
    </div>

    <!-- Right Column: Queue Filter + Match List + Akari 5v5 Detail + Pagination -->
    <section class="flex min-w-0 flex-col gap-3">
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

        <div class="flex items-center gap-2 text-[11px]">
          <span
            v-if="overview"
            class="num rounded-lg border border-white/[0.08] bg-white/[0.04] px-2.5 py-1 text-[#9aa5b8]"
          >
            SQLite 已存 {{ overview.totalStoredInQueue }} 场
          </span>
          <span
            v-if="overview"
            class="rounded-lg border px-2 py-1 text-[10.5px] font-medium"
            :class="
              overview.channelUsed === 'sgp'
                ? 'border-[#38bdf8]/30 bg-[#38bdf8]/10 text-[#7dd3fc]'
                : overview.channelUsed === 'lcu-fallback'
                  ? 'border-[#ffd60a]/30 bg-[#ffd60a]/10 text-[#ffe57f]'
                  : 'border-white/10 bg-white/[0.04] text-[#9aa5b8]'
            "
          >
            {{ overview.channelUsed === "sgp" ? "SGP 全量" : overview.channelUsed === "lcu-fallback" ? "LCU 降级" : "本地缓存" }}
          </span>
          <button
            v-if="player"
            type="button"
            class="inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-lg border border-white/[0.08] bg-white/[0.05] px-2.5 text-[11px] font-medium text-[#d5dce8] transition-colors hover:bg-white/[0.1] hover:text-white disabled:opacity-50"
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
        class="rounded-xl border border-[#ff453a]/35 bg-[#ff453a]/12 px-3.5 py-2.5 text-[12px] text-[#ff8a80]"
      >
        同步战绩失败：{{ matchesStore.currentError }}
      </div>

      <div
        v-if="matchesStore.isCurrentLoading && (!overview || overview.matches.length === 0)"
        class="mac-well flex flex-col items-center justify-center py-16 text-center"
      >
        <RefreshCw class="mb-3 h-6 w-6 animate-spin text-[#5eead4]" />
        <div class="text-[13.5px] font-medium text-white">正在通过 SGP / LCU 同步历史战绩...</div>
        <div class="mt-1 text-[11.5px] text-[#7c879b]">首次同步将自动增量落库至本地 SQLite</div>
      </div>

      <!-- Match History List -->
      <div v-else-if="overview && overview.matches.length > 0" class="flex flex-col gap-2.5">
        <div
          v-for="m in overview.matches"
          :key="m.gameId"
          class="mac-card overflow-hidden transition-colors"
          :class="
            m.isRemake
              ? 'border-white/[0.08]'
              : m.me.win
                ? 'border-[#30d158]/22'
                : 'border-[#ff453a]/22'
          "
        >
          <!-- Compact Match Row -->
          <div
            class="flex cursor-pointer items-center gap-3 px-3.5 py-2.5 transition-colors hover:bg-white/[0.025]"
            @click="toggleExpand(m.gameId)"
          >
            <div
              class="h-11 w-1 shrink-0 rounded-full"
              :class="m.isRemake ? 'bg-[#707b8f]' : m.me.win ? 'bg-[#30d158]' : 'bg-[#ff453a]'"
            />

            <!-- Champion Portrait -->
            <div class="relative h-11 w-11 shrink-0">
              <img
                v-if="matchesStore.championMeta(m.me.championId)?.iconUrl"
                :src="matchesStore.championMeta(m.me.championId)!.iconUrl"
                :alt="matchesStore.championMeta(m.me.championId)!.name"
                class="h-11 w-11 rounded-xl border border-white/12 object-cover"
              />
              <div
                v-else
                class="grid h-11 w-11 place-items-center rounded-xl border border-white/12 bg-white/[0.05] text-[11px] font-semibold text-[#9aa5b8]"
              >
                #{{ m.me.championId }}
              </div>
              <span
                class="num absolute -bottom-1 -right-1 rounded bg-[#0e121a] px-1 text-[9.5px] font-semibold text-[#dbe3ef] ring-1 ring-white/15"
              >
                {{ m.me.champLevel }}
              </span>
            </div>

            <!-- Result + Queue + Time -->
            <div class="w-[144px] shrink-0">
              <div class="flex items-center gap-1.5">
                <span
                  class="text-[12.5px] font-semibold"
                  :class="m.isRemake ? 'text-[#9aa5b8]' : m.me.win ? 'text-[#6ee7b7]' : 'text-[#ff8a80]'"
                >
                  {{ m.isRemake ? "重开" : m.me.win ? "胜利" : "失败" }}
                </span>
                <span class="truncate text-[12px] font-medium text-white">
                  {{ matchesStore.championMeta(m.me.championId)?.name ?? ("英雄 #" + m.me.championId) }}
                </span>
              </div>
              <div class="mt-0.5 text-[10.5px] text-[#8d98ab]">
                {{ queueLabel(m.queueId, m.gameMode) }} · {{ formatDuration(m.gameDurationSec) }}
              </div>
              <div class="mt-0.5 text-[10px] text-[#6d788b]">
                {{ formatRelativeTime(m.gameCreationMs) }}
              </div>
            </div>

            <!-- KDA + KP -->
            <div class="w-[96px] shrink-0 text-center">
              <div class="num text-[13.5px] font-semibold text-white">
                {{ m.me.kills }} / <span class="text-[#ff8a80]">{{ m.me.deaths }}</span> / {{ m.me.assists }}
              </div>
              <div class="num mt-0.5 text-[10.5px] text-[#8d98ab]">
                参团 {{ m.me.score ? Math.round(m.me.score.killParticipation * 100) + "%" : "—" }}
              </div>
            </div>

            <!-- 6 Items + KIWI Augments Preview + Key Stats -->
            <div class="min-w-0 flex-1">
              <div class="flex flex-wrap items-center gap-1">
                <div
                  v-for="(itemId, idx) in m.me.items.slice(0, 6)"
                  :key="idx"
                  class="h-6 w-6 overflow-hidden rounded-md border border-white/10 bg-black/35"
                  :title="matchesStore.itemMeta(itemId)?.name ?? (itemId ? '装备 #' + itemId : '空栏位')"
                >
                  <img
                    v-if="itemId && matchesStore.itemMeta(itemId)?.iconUrl"
                    :src="matchesStore.itemMeta(itemId)!.iconUrl"
                    class="h-full w-full object-cover"
                  />
                </div>
                <template v-if="isKiwiMatch(m) && m.me.augments.length > 0">
                  <span class="mx-0.5 h-4 w-px bg-white/10" />
                  <div
                    v-for="augId in m.me.augments"
                    :key="augId"
                    class="grid h-6 w-6 place-items-center overflow-hidden rounded-md border p-0.5"
                    :class="augmentBorderClass(augId)"
                    :title="augmentTooltip(augId)"
                  >
                    <img
                      v-if="matchesStore.augmentMeta(augId)?.iconUrl"
                      :src="matchesStore.augmentMeta(augId)!.iconUrl"
                      class="h-full w-full rounded-sm object-contain"
                    />
                    <Sparkles v-else class="h-3 w-3 text-[#d8b4fe]" />
                  </div>
                </template>
              </div>
              <div class="num mt-1 flex flex-wrap items-center gap-2.5 text-[10.5px] text-[#8d98ab]">
                <span>伤害 {{ formatK(m.me.damageToChampions) }}</span>
                <span>承伤 {{ formatK(m.me.damageTaken + m.me.damageSelfMitigated) }}</span>
                <template v-if="isSrMatch(m)">
                  <span class="text-[#5eead4]">补刀 {{ m.me.cs }} ({{ formatCsPerMin(m.me.cs, m.gameDurationSec) }}/m)</span>
                  <span class="text-[#e9d5ff]">视野 {{ Math.round(m.me.visionScore) }}</span>
                </template>
                <template v-else>
                  <span v-if="m.me.healsOnTeammates !== null">
                    治盾 {{ formatK((m.me.healsOnTeammates ?? 0) + (m.me.shieldedOnTeammates ?? 0)) }}
                  </span>
                  <span v-else class="text-[#ffd60a]">治盾 —</span>
                </template>
              </div>
            </div>

            <!-- NGA Single Match Score + Role -->
            <div class="flex shrink-0 items-center gap-2.5">
              <div class="text-right">
                <div
                  class="num text-[15px] font-bold"
                  :class="
                    !m.me.score
                      ? 'text-[#7c879b]'
                      : m.me.score.finalScore >= 79
                        ? 'text-[#f5c97a]'
                        : m.me.score.finalScore >= 64
                          ? 'text-[#5eead4]'
                          : 'text-[#ff8a80]'
                  "
                >
                  {{ m.me.score ? m.me.score.finalScore.toFixed(1) : "—" }}
                </div>
                <div class="mt-0.5 text-[10px] text-[#8d98ab]">
                  {{ m.me.score ? m.me.score.dominantRole : "不计分" }}
                </div>
              </div>
              <ChevronDown
                class="h-4 w-4 text-[#7c879b] transition-transform duration-150"
                :class="expandedGameId === m.gameId ? 'rotate-180 text-white' : ''"
              />
            </div>
          </div>

          <!-- LeagueAkari-Style Full-Width 5v5 Match Breakdown -->
          <div v-if="expandedGameId === m.gameId" class="border-t border-white/[0.06] bg-black/30 px-3.5 py-3">
            <div class="flex flex-col gap-3">
              <div
                v-for="teamId in [100, 200]"
                :key="teamId"
                class="overflow-hidden rounded-xl border border-white/[0.06] bg-white/[0.02]"
              >
                <!-- Team Header -->
                <div
                  class="flex items-center justify-between border-b border-white/[0.06] px-3 py-1.5 text-[11px]"
                  :class="teamId === 100 ? 'bg-[#38bdf8]/[0.07]' : 'bg-[#ff453a]/[0.07]'"
                >
                  <div class="flex items-center gap-2">
                    <span class="font-semibold" :class="teamId === 100 ? 'text-[#7dd3fc]' : 'text-[#ff8a80]'">
                      {{ teamId === 100 ? "蓝方阵营" : "红方阵营" }}
                    </span>
                    <span
                      class="rounded px-1.5 py-0.2 text-[10px] font-semibold"
                      :class="teamSummary(m, teamId).win ? 'bg-[#30d158]/15 text-[#6ee7b7]' : 'bg-[#ff453a]/15 text-[#ff8a80]'"
                    >
                      {{ m.isRemake ? "重开" : teamSummary(m, teamId).win ? "胜利" : "失败" }}
                    </span>
                  </div>
                  <div class="num flex items-center gap-3 text-[10.5px] text-[#9aa5b8]">
                    <span>总 KDA {{ teamSummary(m, teamId).kills }}/{{ teamSummary(m, teamId).deaths }}/{{ teamSummary(m, teamId).assists }}</span>
                    <span>总输出 {{ formatK(teamSummary(m, teamId).dmg) }}</span>
                    <span class="text-[#f5c97a]">总经济 {{ formatK(teamSummary(m, teamId).gold) }}</span>
                  </div>
                </div>

                <!-- Column Subheaders -->
                <div
                  class="grid grid-cols-[minmax(150px,1.25fr)_74px_minmax(175px,1.35fr)_minmax(145px,1.15fr)_84px_48px] items-center gap-2 border-b border-white/[0.04] px-3 py-1 text-[9.5px] font-medium text-[#6d788b]"
                >
                  <div>玩家（点击查战绩）</div>
                  <div class="text-center">KDA / 参团</div>
                  <div>{{ isKiwiMatch(m) ? "六神装 & 海克斯强化" : "六神装" }}</div>
                  <div>输出 / 承伤</div>
                  <div class="text-right">{{ isSrMatch(m) ? "经济 / 补刀" : "经济 / 治盾" }}</div>
                  <div class="text-right">NGA</div>
                </div>

                <!-- 5 Player Rows -->
                <div class="divide-y divide-white/[0.04]">
                  <div
                    v-for="p in teamParticipants(m, teamId)"
                    :key="p.puuid || p.championId + p.gameName"
                    class="grid grid-cols-[minmax(150px,1.25fr)_74px_minmax(175px,1.35fr)_minmax(145px,1.15fr)_84px_48px] items-center gap-2 px-3 py-2 text-[11px]"
                    :class="p.puuid === overview.puuid ? 'bg-[#5eead4]/[0.08]' : ''"
                  >
                    <!-- Portrait + Name + Role -->
                    <div class="flex min-w-0 items-center gap-2">
                      <div class="relative h-8 w-8 shrink-0">
                        <img
                          v-if="matchesStore.championMeta(p.championId)?.iconUrl"
                          :src="matchesStore.championMeta(p.championId)!.iconUrl"
                          class="h-8 w-8 rounded-lg border border-white/10 object-cover"
                        />
                        <span
                          class="num absolute -bottom-0.5 -right-0.5 rounded bg-[#0c1017] px-1 text-[8.5px] text-[#cfd7e6] ring-1 ring-white/15"
                        >
                          {{ p.champLevel }}
                        </span>
                      </div>
                      <div class="min-w-0">
                        <button
                          type="button"
                          class="block max-w-full cursor-pointer truncate text-left text-[11.5px] font-medium text-[#e8eef7] hover:text-[#7dd3fc] hover:underline"
                          :title="p.gameName + (p.tagLine ? '#' + p.tagLine : '')"
                          @click="matchesStore.openPlayerTab(p)"
                        >
                          {{ p.gameName || "未知召唤师" }}
                        </button>
                        <div class="mt-0.5 flex items-center gap-1 text-[9.5px] text-[#7c879b]">
                          <span>{{ matchesStore.championMeta(p.championId)?.name ?? ("#" + p.championId) }}</span>
                          <span v-if="p.score">· {{ p.score.dominantRole }}</span>
                        </div>
                      </div>
                    </div>

                    <!-- KDA + KP -->
                    <div class="num text-center">
                      <div class="text-[11.5px] font-semibold text-[#e5ebf5]">
                        {{ p.kills }}/<span class="text-[#ff8a80]">{{ p.deaths }}</span>/{{ p.assists }}
                      </div>
                      <div class="text-[9.5px] text-[#7c879b]">
                        {{ p.score ? Math.round(p.score.killParticipation * 100) + "% 参团" : "—" }}
                      </div>
                    </div>

                    <!-- 6 Items + KIWI Selected Augments -->
                    <div class="flex flex-col gap-1">
                      <div class="flex items-center gap-0.5">
                        <div
                          v-for="(itemId, idx) in p.items.slice(0, 6)"
                          :key="idx"
                          class="h-5 w-5 overflow-hidden rounded border border-white/10 bg-black/40"
                          :title="matchesStore.itemMeta(itemId)?.name ?? (itemId ? '装备 #' + itemId : '空栏位')"
                        >
                          <img
                            v-if="itemId && matchesStore.itemMeta(itemId)?.iconUrl"
                            :src="matchesStore.itemMeta(itemId)!.iconUrl"
                            class="h-full w-full object-cover"
                          />
                        </div>
                      </div>
                      <div v-if="p.augments.length > 0" class="flex flex-wrap items-center gap-1">
                        <span
                          v-for="augId in p.augments"
                          :key="augId"
                          class="inline-flex items-center gap-1 rounded border px-1 py-0.2 text-[9.5px] text-[#e5ebf5]"
                          :class="augmentBorderClass(augId)"
                          :title="augmentTooltip(augId)"
                        >
                          <img
                            v-if="matchesStore.augmentMeta(augId)?.iconUrl"
                            :src="matchesStore.augmentMeta(augId)!.iconUrl"
                            class="h-3.5 w-3.5 rounded-sm object-contain"
                          />
                          <span class="max-w-[74px] truncate">
                            {{ matchesStore.augmentMeta(augId)?.name ?? ("#" + augId) }}
                          </span>
                        </span>
                      </div>
                    </div>

                    <!-- Akari Dual Progress Bars: Damage Dealt & Damage Taken+Mitigated -->
                    <div class="flex flex-col gap-1.5">
                      <div class="flex items-center gap-1.5" :title="'对英雄造成伤害：' + Math.round(p.damageToChampions)">
                        <div class="h-1.5 flex-1 overflow-hidden rounded-full bg-white/[0.08]">
                          <div
                            class="h-full rounded-full bg-gradient-to-r from-[#f87171] to-[#fb923c]"
                            :style="{ width: Math.max(4, Math.round((p.damageToChampions / maxMatchDmg(m)) * 100)) + '%' }"
                          />
                        </div>
                        <span class="num w-10 text-right text-[10px] font-medium text-[#fca5a5]">
                          {{ formatK(p.damageToChampions) }}
                        </span>
                      </div>
                      <div
                        class="flex items-center gap-1.5"
                        :title="'承受伤害 + 减免：' + Math.round(p.damageTaken + p.damageSelfMitigated)"
                      >
                        <div class="h-1.5 flex-1 overflow-hidden rounded-full bg-white/[0.08]">
                          <div
                            class="h-full rounded-full bg-gradient-to-r from-[#38bdf8] to-[#818cf8]"
                            :style="{ width: Math.max(4, Math.round(((p.damageTaken + p.damageSelfMitigated) / maxMatchTank(m)) * 100)) + '%' }"
                          />
                        </div>
                        <span class="num w-10 text-right text-[10px] text-[#93c5fd]">
                          {{ formatK(p.damageTaken + p.damageSelfMitigated) }}
                        </span>
                      </div>
                    </div>

                    <!-- Gold + Mode Stat -->
                    <div class="num text-right">
                      <div class="text-[10.5px] font-medium text-[#f5c97a]">{{ formatK(p.goldEarned) }}</div>
                      <div v-if="isSrMatch(m)" class="text-[9.5px] text-[#8d98ab]">
                        {{ p.cs }}刀 · {{ Math.round(p.visionScore) }}视
                      </div>
                      <div v-else class="text-[9.5px] text-[#8d98ab]">
                        {{ p.healsOnTeammates !== null ? "盾" + formatK((p.healsOnTeammates ?? 0) + (p.shieldedOnTeammates ?? 0)) : "治盾 —" }}
                      </div>
                    </div>

                    <!-- NGA Score -->
                    <div
                      class="num text-right text-[12.5px] font-bold"
                      :class="
                        !p.score
                          ? 'text-[#707b8f]'
                          : p.score.finalScore >= 79
                            ? 'text-[#f5c97a]'
                            : p.score.finalScore >= 64
                              ? 'text-[#5eead4]'
                              : 'text-[#ff8a80]'
                      "
                    >
                      {{ p.score ? p.score.finalScore.toFixed(1) : "—" }}
                    </div>
                  </div>
                </div>
              </div>
            </div>
          </div>
        </div>

        <!-- Load More Historical Matches Footer -->
        <div class="mac-well flex flex-wrap items-center justify-between gap-2 px-4 py-2.5 text-[11.5px]">
          <span class="num text-[#8d98ab]">
            已展示 {{ overview.matches.length }} 场 · 本地已存 {{ overview.totalStoredInQueue }} 场
            <template v-if="overview.channelUsed === 'lcu-fallback'">
              （当前为 LCU 降级通道，约限近 20 场）
            </template>
          </span>
          <button
            v-if="overview.canLoadMore || overview.matches.length < overview.totalStoredInQueue || appStore.connection.sgpReady"
            type="button"
            class="inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-lg border border-white/12 bg-white/[0.06] px-3 text-[11.5px] font-medium text-white transition-colors hover:bg-white/[0.12] disabled:opacity-50"
            :disabled="matchesStore.isCurrentLoadingMore || matchesStore.isCurrentLoading"
            @click="matchesStore.loadMoreMatches()"
          >
            <RefreshCw v-if="matchesStore.isCurrentLoadingMore" class="h-3.5 w-3.5 animate-spin text-[#5eead4]" />
            <Download v-else class="h-3.5 w-3.5 text-[#5eead4]" />
            <span>{{ matchesStore.isCurrentLoadingMore ? "正在拉取更早对局..." : "加载更多历史对局 (+40 场)" }}</span>
          </button>
        </div>
      </div>

      <!-- Honest Empty State -->
      <div
        v-else
        class="mac-well flex flex-1 flex-col items-center justify-center border-dashed border-white/[0.09] px-6 py-16 text-center"
      >
        <div
          class="mb-3.5 grid h-12 w-12 place-items-center rounded-2xl border border-white/10 bg-white/[0.05] text-[#5eead4] shadow-[inset_0_1px_0_rgba(255,255,255,0.1)]"
        >
          <Database class="h-5 w-5" />
        </div>
        <h3 class="text-[14.5px] font-semibold text-white">
          {{ appStore.connection.connected ? "该模式下暂无已同步战绩" : "未检测到英雄联盟客户端" }}
        </h3>
        <p class="mt-2 max-w-md text-[12px] leading-relaxed text-[#9aa5b8]">
          {{
            appStore.connection.connected
              ? "点击右上角「增量同步」从 SGP / LCU 拉取该玩家的真实历史战绩并自动写入本地 SQLite。"
              : "请先启动英雄联盟客户端（支持 WeGame 管理员启动）。连接后会自动加载当前召唤师并支持顶部搜索任意玩家。"
          }}
        </p>
      </div>
    </section>
  </div>
</template>
