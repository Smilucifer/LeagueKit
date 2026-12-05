<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { useAppStore } from "@/stores/app";
import { useMatchesStore } from "@/stores/matches";
import type { MainTier, QueueFilter, ScoredMatchItem } from "@/types/ipc";
import {
  ShieldCheck,
  Sparkles,
  Database,
  RefreshCw,
  ChevronDown,
  Zap,
  AlertTriangle,
  StickyNote,
} from "lucide-vue-next";

const appStore = useAppStore();
const matchesStore = useMatchesStore();

const expandedGameId = ref<number | null>(null);
const noteDraft = ref("");
const noteSavedFlash = ref(false);

const overview = computed(() => matchesStore.currentOverview);
const player = computed(() => matchesStore.activeTab);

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
  if (!overview.value) return null;
  const total = overview.value.recentWins + overview.value.recentLosses;
  if (total === 0) return null;
  return Math.round((overview.value.recentWins / total) * 100);
});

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

function toggleExpand(gameId: number) {
  expandedGameId.value = expandedGameId.value === gameId ? null : gameId;
}

function teamParticipants(m: ScoredMatchItem, teamId: number) {
  return m.participants.filter((p) => p.teamId === teamId);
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
  <div class="mx-auto grid max-w-[1280px] grid-cols-[318px_minmax(0,1fr)] gap-5">
    <!-- Left Column: Summoner Profile + v2 Scoring + Estimated Haidou MMR -->
    <div class="flex flex-col gap-4">
      <section class="mac-card p-4">
        <div class="flex items-center gap-3.5">
          <div
            class="relative grid h-13 w-13 shrink-0 place-items-center overflow-hidden rounded-2xl border border-white/12 bg-gradient-to-b from-[#2b3242] to-[#1a1f2b] text-[15px] font-semibold text-[#f5c97a] shadow-[inset_0_1px_0_rgba(255,255,255,0.14)]"
          >
            <img
              v-if="player && player.profileIconId > 0"
              :src="matchesStore.profileIconUrl(player.profileIconId)"
              :alt="player.gameName"
              class="h-full w-full object-cover"
            />
            <span v-else>{{ player ? player.gameName.slice(0, 2) : "未连" }}</span>
          </div>
          <div class="min-w-0">
            <h2 class="truncate text-[16px] font-semibold tracking-tight text-white">
              <template v-if="player">
                {{ player.gameName
                }}<span v-if="player.tagLine" class="ml-1 text-xs font-normal text-[#7c879b]">
                  #{{ player.tagLine }}
                </span>
              </template>
              <template v-else>等待英雄联盟客户端</template>
            </h2>
            <p class="mt-0.5 text-[11.5px] text-[#9aa5b8]">
              <template v-if="player">
                <span v-if="player.summonerLevel > 0">Lv.{{ player.summonerLevel }} · </span>
                {{ sourceLabel }}
                <span v-if="appStore.connection.sgpRegion" class="text-[#707b8f]">
                  · {{ appStore.connection.sgpRegion }}
                </span>
              </template>
              <template v-else>自动识别 WeGame 与 Riot 客户端，断连不展示假数据</template>
            </p>
          </div>
        </div>

        <!-- Near 10 Games WinRate & Scoring Engine v2 -->
        <div class="mt-4 grid grid-cols-2 gap-2.5">
          <div class="mac-well p-3">
            <div class="text-[10.5px] font-medium text-[#7c879b]">近期同模式胜率</div>
            <div
              class="num mt-1 text-xl font-semibold"
              :class="
                winRatePct === null
                  ? 'text-[#707b8f]'
                  : winRatePct >= 55
                    ? 'text-[#30d158]'
                    : winRatePct < 45
                      ? 'text-[#ff6961]'
                      : 'text-white'
              "
            >
              {{ winRatePct !== null ? winRatePct + "%" : "—" }}
            </div>
            <div class="num mt-0.5 text-[10px] text-[#7c879b]">
              <template v-if="overview && overview.recentWins + overview.recentLosses > 0">
                {{ overview.recentWins }} 胜 {{ overview.recentLosses }} 负（近 {{ overview.recentWins + overview.recentLosses }} 场）
              </template>
              <template v-else>{{ appStore.connection.connected ? "暂无有效对局" : "需先连接客户端" }}</template>
            </div>
          </div>

          <div class="mac-well p-3">
            <div class="flex items-center justify-between">
              <span class="text-[10.5px] font-medium text-[#7c879b]">评分引擎 v2</span>
              <span
                v-if="overview && overview.evaluation.lowConfidence && overview.evaluation.shrunkScore !== null"
                class="rounded bg-[#ffd60a]/12 px-1 py-0.5 text-[9px] text-[#ffd60a]"
              >
                初评
              </span>
            </div>
            <div class="num mt-1 text-xl font-semibold text-[#5eead4]">
              {{ overview?.evaluation.shrunkScore !== null && overview?.evaluation.shrunkScore !== undefined ? overview.evaluation.shrunkScore.toFixed(1) : "—" }}
            </div>
            <div class="mt-0.5 text-[10px] text-[#7c879b]">
              <template v-if="overview">
                有效 {{ overview.evaluation.sampleCount }} 场{{ overview.evaluation.sampleCount < 5 ? "（<5 留空）" : "" }}
              </template>
              <template v-else>样本 &lt;5 显式留空</template>
            </div>
          </div>
        </div>

        <!-- Tier Badges & Flash D/F Audit -->
        <div v-if="overview" class="mt-3 flex flex-wrap items-center gap-1.5">
          <span
            class="rounded-full border px-2.5 py-0.5 text-[11px] font-semibold"
            :class="tierBadge(overview.evaluation.mainTier).cls"
          >
            {{ tierBadge(overview.evaluation.mainTier).label }}
          </span>
          <span
            v-if="overview.evaluation.winContrastSuffix"
            class="rounded-full border border-white/12 bg-white/[0.06] px-2 py-0.5 text-[10.5px] text-[#d5dce8]"
          >
            {{ overview.evaluation.winContrastSuffix }}
          </span>
          <span
            v-if="overview.evaluation.isHunzi"
            class="rounded-full border border-[#ff6961]/35 bg-[#ff453a]/12 px-2 py-0.5 text-[10.5px] font-medium text-[#ff8a80]"
          >
            🐟 隐身混子
          </span>
          <span
            v-if="overview.evaluation.lcuDegradedGames > 0"
            class="rounded-full border border-[#ffd60a]/30 bg-[#ffd60a]/10 px-2 py-0.5 text-[10px] text-[#ffd60a]"
          >
            LCU口径·缺治盾 ({{ overview.evaluation.lcuDegradedGames }}场)
          </span>
        </div>

        <div
          v-if="overview && overview.evaluation.flashAudit.flashGames > 0"
          class="mt-2.5 flex items-center justify-between rounded-lg border px-2.5 py-1.5 text-[11px]"
          :class="
            overview.evaluation.flashAudit.suspicious
              ? 'border-[#ffd60a]/35 bg-[#ffd60a]/10 text-[#fde68a]'
              : 'border-white/[0.06] bg-white/[0.025] text-[#8d98ab]'
          "
        >
          <span class="inline-flex items-center gap-1 font-medium">
            <Zap class="h-3 w-3" />
            {{ overview.evaluation.flashAudit.suspicious ? "闪现异位告警" : "闪现键位稳定" }}
          </span>
          <span class="num text-[10.5px]">
            D: {{ overview.evaluation.flashAudit.flashOnD }} · F: {{ overview.evaluation.flashAudit.flashOnF }}
          </span>
        </div>

        <!-- SQLite Local Player Note -->
        <div v-if="player" class="mt-3 border-t border-white/[0.06] pt-3">
          <div class="mb-1.5 flex items-center justify-between text-[10.5px] text-[#7c879b]">
            <span class="inline-flex items-center gap-1">
              <StickyNote class="h-3 w-3" />
              本地玩家备注（SQLite）
            </span>
            <span v-if="noteSavedFlash" class="text-[#30d158]">已保存</span>
          </div>
          <input
            v-model="noteDraft"
            type="text"
            placeholder="记录该玩家打法特征，回车保存..."
            class="h-7.5 w-full rounded-lg border border-white/[0.07] bg-black/25 px-2.5 text-[11.5px] text-white placeholder-[#626d80] outline-none focus:border-[#5eead4]/45"
            @keydown.enter="commitNote"
            @blur="commitNote"
          />
        </div>
      </section>

      <!-- Estimated Haidou Hidden MMR Card (KIWI only) -->
      <section v-if="matchesStore.queueFilter === 'kiwi'" class="mac-card p-4">
        <div class="flex items-center justify-between">
          <div class="flex items-center gap-1.5 text-[13px] font-semibold text-white">
            <Sparkles class="h-3.5 w-3.5 text-[#38bdf8]" />
            <span>预估海斗隐藏分</span>
          </div>
          <span
            class="rounded-full border border-[#38bdf8]/25 bg-[#38bdf8]/10 px-2 py-0.5 text-[10px] font-medium text-[#7dd3fc]"
          >
            非官方 · 本地反推
          </span>
        </div>

        <template v-if="overview?.haidouMmr && overview.haidouMmr.available">
          <div class="my-3 flex items-baseline justify-between">
            <div class="num flex items-baseline gap-1.5">
              <span class="text-[26px] font-semibold tracking-tight text-white">
                {{ overview.haidouMmr.estimatedScore }}
              </span>
              <span class="text-xs text-[#7c879b]">± {{ overview.haidouMmr.confidenceHalfWidth }}</span>
            </div>
            <span class="rounded-full border border-[#f5c97a]/35 bg-[#f5c97a]/12 px-2.5 py-0.5 text-[11px] font-semibold text-[#f5c97a]">
              {{ overview.haidouMmr.tierLabel }}
            </span>
          </div>
          <div class="mac-well mb-2.5 grid grid-cols-3 gap-2 p-2 text-center">
            <div>
              <div class="text-[9.5px] text-[#7c879b]">有效海斗</div>
              <div class="num text-xs font-semibold text-white">{{ overview.haidouMmr.validKiwiGames }} 场</div>
            </div>
            <div>
              <div class="text-[9.5px] text-[#7c879b]">排位锚点</div>
              <div class="num text-xs font-semibold text-[#5eead4]">{{ overview.haidouMmr.rankedAnchors }} 人</div>
            </div>
            <div>
              <div class="text-[9.5px] text-[#7c879b]">覆盖率</div>
              <div class="num text-xs font-semibold text-[#7dd3fc]">{{ overview.haidouMmr.coveragePct }}%</div>
            </div>
          </div>
          <p class="text-[10.5px] leading-relaxed text-[#7c879b]">
            {{ overview.haidouMmr.reason }}。单局输赢不直接加减分，结果受同局玩家排位活跃度影响。
          </p>
        </template>

        <template v-else>
          <div class="my-3 flex items-baseline justify-between">
            <div class="num text-[26px] font-semibold tracking-tight text-[#707b8f]">—</div>
            <span class="rounded-full border border-white/[0.08] bg-white/[0.04] px-2.5 py-0.5 text-[10.5px] text-[#a8b2c3]">
              {{ overview?.haidouMmr ? "锚点 " + overview.haidouMmr.rankedAnchors + " 人" : "需 ≥5 场 KIWI" }}
            </span>
          </div>
          <p class="border-t border-white/[0.06] pt-2.5 text-[11px] leading-relaxed text-[#7c879b]">
            {{ overview?.haidouMmr?.reason || "Riot 未公开海斗真实 MMR，将按近 10 场同局非好友排位段位锚点去极值反推（SQLite 7 天缓存 + 4 req/s 限流）。" }}
          </p>
        </template>
      </section>
    </div>

    <!-- Right Column: Match History List + Expandable 5v5 10-Player Detail -->
    <section class="mac-card flex min-w-0 flex-col p-5">
      <div class="mb-4 flex flex-wrap items-center justify-between gap-3">
        <div class="mac-segmented">
          <button
            type="button"
            class="mac-seg-btn"
            :class="{ active: matchesStore.queueFilter === 'kiwi' }"
            @click="switchQueue('kiwi')"
          >
            海克斯大乱斗 · KIWI
          </button>
          <button
            type="button"
            class="mac-seg-btn"
            :class="{ active: matchesStore.queueFilter === 'ranked' }"
            @click="switchQueue('ranked')"
          >
            峡谷排位
          </button>
          <button
            type="button"
            class="mac-seg-btn"
            :class="{ active: matchesStore.queueFilter === 'aram' }"
            @click="switchQueue('aram')"
          >
            极地大乱斗
          </button>
        </div>

        <div class="flex items-center gap-2">
          <span v-if="overview" class="num rounded-full border border-white/[0.08] bg-white/[0.04] px-2.5 py-0.5 text-[10.5px] text-[#9aa5b8]">
            SQLite 已存 {{ overview.totalStoredInQueue }} 场
          </span>
          <span
            v-if="overview"
            class="rounded-full border px-2 py-0.5 text-[10.5px] font-medium"
            :class="
              overview.channelUsed === 'sgp'
                ? 'border-[#38bdf8]/30 bg-[#38bdf8]/12 text-[#7dd3fc]'
                : overview.channelUsed === 'lcu-fallback'
                  ? 'border-[#ffd60a]/30 bg-[#ffd60a]/10 text-[#ffd60a]'
                  : 'border-white/10 bg-white/[0.04] text-[#9aa5b8]'
            "
          >
            {{
              overview.channelUsed === "sgp"
                ? "SGP 主通道"
                : overview.channelUsed === "lcu-fallback"
                  ? "LCU 降级"
                  : "本地缓存"
            }}
          </span>
          <button
            v-if="player"
            type="button"
            :disabled="matchesStore.isCurrentLoading"
            class="inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-lg border border-white/[0.08] bg-white/[0.05] px-2.5 text-[11px] font-medium text-[#d5dce8] transition-colors hover:bg-white/[0.1] hover:text-white disabled:opacity-50"
            @click="matchesStore.refreshCurrent(true)"
          >
            <RefreshCw class="h-3 w-3" :class="matchesStore.isCurrentLoading ? 'animate-spin' : ''" />
            增量同步
          </button>
        </div>
      </div>

      <!-- Channel Fallback / Error Notice -->
      <div
        v-if="matchesStore.currentError || overview?.channelNotice"
        class="mb-3 flex items-center gap-2 rounded-lg border border-[#ffd60a]/25 bg-[#ffd60a]/[0.07] px-3 py-2 text-[11px] text-[#fde68a]"
      >
        <AlertTriangle class="h-3.5 w-3.5 shrink-0" />
        <span>{{ matchesStore.currentError || overview?.channelNotice }}</span>
      </div>

      <!-- Loading State -->
      <div
        v-if="matchesStore.isCurrentLoading && (!overview || overview.matches.length === 0)"
        class="mac-well flex flex-1 flex-col items-center justify-center py-16 text-center"
      >
        <RefreshCw class="mb-3 h-6 w-6 animate-spin text-[#38bdf8]" />
        <div class="text-sm font-medium text-white">正在通过 SGP / LCU 同步战绩并计算评分 v2...</div>
        <div class="mt-1 text-xs text-[#7c879b]">新拉取对局会自动增量写入本地 SQLite</div>
      </div>

      <!-- Real Match History Cards -->
      <div v-else-if="overview && overview.matches.length > 0" class="flex flex-col gap-2">
        <div
          v-for="m in overview.matches"
          :key="m.gameId"
          class="overflow-hidden rounded-xl border transition-colors"
          :class="
            m.isRemake
              ? 'border-white/[0.06] bg-white/[0.02] opacity-70'
              : m.me.win
                ? 'border-[#30d158]/20 bg-[#30d158]/[0.045] hover:border-[#30d158]/35'
                : 'border-[#ff453a]/20 bg-[#ff453a]/[0.045] hover:border-[#ff453a]/35'
          "
        >
          <!-- Match Summary Row -->
          <div
            class="flex cursor-pointer items-center gap-3.5 px-3.5 py-2.5"
            @click="toggleExpand(m.gameId)"
          >
            <!-- Win/Loss Bar + Champion Icon -->
            <div
              class="h-10 w-1 shrink-0 rounded-full"
              :class="m.isRemake ? 'bg-[#707b8f]' : m.me.win ? 'bg-[#30d158]' : 'bg-[#ff453a]'"
            />
            <div class="relative h-11 w-11 shrink-0 overflow-hidden rounded-xl border border-white/12 bg-black/40">
              <img
                v-if="matchesStore.championMeta(m.me.championId)?.iconUrl"
                :src="matchesStore.championMeta(m.me.championId)!.iconUrl"
                :alt="matchesStore.championMeta(m.me.championId)?.name || String(m.me.championId)"
                class="h-full w-full object-cover"
              />
              <div v-else class="grid h-full w-full place-items-center text-[10px] text-[#7c879b]">
                {{ m.me.championId }}
              </div>
              <span class="num absolute bottom-0 right-0 rounded-tl bg-black/75 px-1 text-[9px] font-semibold text-white">
                {{ m.me.champLevel }}
              </span>
            </div>

            <!-- Mode / Result / Time -->
            <div class="w-32 shrink-0">
              <div class="flex items-center gap-1.5">
                <span
                  class="text-xs font-semibold"
                  :class="m.isRemake ? 'text-[#9aa5b8]' : m.me.win ? 'text-[#4ade80]' : 'text-[#ff6961]'"
                >
                  {{ m.isRemake ? "重开 (<5分)" : m.me.win ? "胜利" : "失败" }}
                </span>
                <span class="truncate text-[11px] text-[#c7d0de]">
                  {{ matchesStore.championMeta(m.me.championId)?.name || "英雄#" + m.me.championId }}
                </span>
              </div>
              <div class="mt-0.5 text-[10.5px] text-[#7c879b]">
                {{ queueLabel(m.queueId, m.gameMode) }} · {{ formatDuration(m.gameDurationSec) }}
              </div>
              <div class="text-[10px] text-[#636e82]">{{ formatRelativeTime(m.gameCreationMs) }}</div>
            </div>

            <!-- KDA & KP -->
            <div class="w-24 shrink-0 text-center">
              <div class="num text-[13.5px] font-semibold text-white">
                {{ m.me.kills }} / <span class="text-[#ff6961]">{{ m.me.deaths }}</span> / {{ m.me.assists }}
              </div>
              <div class="num mt-0.5 text-[10.5px] text-[#8d98ab]">
                参团 {{ m.me.score ? Math.round(m.me.score.killParticipation * 100) + "%" : "—" }}
              </div>
            </div>

            <!-- Items (0..5) + Augments Count -->
            <div class="flex min-w-0 flex-1 flex-col gap-1">
              <div class="flex items-center gap-1">
                <div
                  v-for="(itemId, idx) in m.me.items.slice(0, 6)"
                  :key="idx"
                  class="h-6 w-6 overflow-hidden rounded-md border border-white/10 bg-black/35"
                  :title="matchesStore.itemMeta(itemId)?.name || (itemId ? '装备 #' + itemId : '空槽')"
                >
                  <img
                    v-if="itemId > 0 && matchesStore.itemMeta(itemId)?.iconUrl"
                    :src="matchesStore.itemMeta(itemId)!.iconUrl"
                    class="h-full w-full object-cover"
                  />
                </div>
                <span
                  v-if="m.me.augments.length > 0"
                  class="num ml-1 rounded border border-[#f5c97a]/30 bg-[#f5c97a]/10 px-1.5 py-0.5 text-[9.5px] text-[#f5c97a]"
                >
                  强化 ×{{ m.me.augments.length }}
                </span>
              </div>
              <div class="num flex items-center gap-2.5 text-[10px] text-[#8d98ab]">
                <span>伤害 {{ formatK(m.me.damageToChampions) }}</span>
                <span>承伤 {{ formatK(m.me.damageTaken + m.me.damageSelfMitigated) }}</span>
                <span v-if="m.me.healsOnTeammates !== null || m.me.shieldedOnTeammates !== null">
                  治盾 {{ formatK((m.me.healsOnTeammates || 0) + (m.me.shieldedOnTeammates || 0)) }}
                </span>
                <span v-else class="text-[#ffd60a]/80">治盾 — (LCU)</span>
              </div>
            </div>

            <!-- Single-Match Score v2 & Dominant Role -->
            <div class="flex shrink-0 items-center gap-2.5">
              <div class="text-right">
                <div
                  class="num text-[15px] font-bold"
                  :class="
                    !m.me.score
                      ? 'text-[#707b8f]'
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

          <!-- Expandable 10-Player 5v5 Match Breakdown -->
          <div v-if="expandedGameId === m.gameId" class="border-t border-white/[0.06] bg-black/25 px-3.5 py-3">
            <div class="grid grid-cols-2 gap-3">
              <div v-for="teamId in [100, 200]" :key="teamId" class="flex flex-col gap-1">
                <div class="mb-1 flex items-center justify-between text-[10.5px] font-semibold">
                  <span :class="teamId === 100 ? 'text-[#7dd3fc]' : 'text-[#ff8a80]'">
                    {{ teamId === 100 ? "蓝方阵营" : "红方阵营" }}
                  </span>
                  <span class="text-[#6d788b]">点击玩家名新开标签查询</span>
                </div>
                <div
                  v-for="p in teamParticipants(m, teamId)"
                  :key="p.puuid || p.championId + p.gameName"
                  class="flex items-center gap-2 rounded-lg border px-2 py-1.5 text-[11px]"
                  :class="
                    p.puuid === overview.puuid
                      ? 'border-[#5eead4]/35 bg-[#5eead4]/[0.08]'
                      : 'border-white/[0.05] bg-white/[0.02]'
                  "
                >
                  <img
                    v-if="matchesStore.championMeta(p.championId)?.iconUrl"
                    :src="matchesStore.championMeta(p.championId)!.iconUrl"
                    class="h-6 w-6 shrink-0 rounded-md object-cover"
                  />
                  <button
                    type="button"
                    class="min-w-0 flex-1 cursor-pointer truncate text-left font-medium text-[#e5ebf5] hover:text-[#7dd3fc] hover:underline"
                    :title="p.gameName + (p.tagLine ? '#' + p.tagLine : '')"
                    @click="matchesStore.openPlayerTab(p)"
                  >
                    {{ p.gameName }}
                  </button>
                  <span class="num w-14 shrink-0 text-center text-[10.5px] text-[#c7d0de]">
                    {{ p.kills }}/{{ p.deaths }}/{{ p.assists }}
                  </span>
                  <span class="num w-12 shrink-0 text-right text-[10px] text-[#8d98ab]">
                    {{ formatK(p.damageToChampions) }}
                  </span>
                  <span
                    class="num w-9 shrink-0 text-right text-[11px] font-semibold"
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
                    {{ p.score ? p.score.finalScore.toFixed(0) : "—" }}
                  </span>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>

      <!-- Honest Empty State (Disconnected or No Matches in Selected Queue) -->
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
          {{
            appStore.connection.connected
              ? "该模式下暂无已同步战绩"
              : "未检测到英雄联盟客户端"
          }}
        </h3>
        <p class="mt-2 max-w-md text-[12px] leading-relaxed text-[#9aa5b8]">
          {{
            appStore.connection.connected
              ? "点击右上角「增量同步」从 SGP / LCU 拉取该模式历史对局并落库到本地 SQLite。"
              : "遵循「宁可空态不伪造」准则。启动游戏客户端后，将自动通过 SGP 主通道（或 LCU 降级）拉取战绩并写入本地 SQLite。"
          }}
        </p>
        <div class="mt-5 flex flex-wrap justify-center gap-2 text-[11px] text-[#8d98ab]">
          <span class="inline-flex items-center gap-1.5 rounded-full border border-white/[0.08] bg-white/[0.04] px-3 py-1">
            <ShieldCheck class="h-3.5 w-3.5 text-[#5eead4]" />
            零内存读取 · 零进程注入
          </span>
          <span class="rounded-full border border-white/[0.08] bg-white/[0.04] px-3 py-1">
            SGP 主通道 + LCU 自动降级 + SQLite 增量库
          </span>
        </div>
      </div>
    </section>
  </div>
</template>
