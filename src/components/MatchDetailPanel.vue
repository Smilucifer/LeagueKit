<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { useMatchesStore, type DetailSubTab } from "@/stores/matches";
import {
  augmentBorderClass,
  augmentTooltip,
  formatSingleScore,
  isKiwiQueue,
  singleMatchScoreColor,
} from "@/lib/scoreTheme";
import type { ScoredMatchItem, ScoredParticipant } from "@/types/ipc";
import { Sparkles, RefreshCw, ArrowRight } from "lucide-vue-next";

const props = defineProps<{
  match: ScoredMatchItem;
  activePuuid: string;
}>();

const matchesStore = useMatchesStore();

const subTabs: { id: DetailSubTab; label: string }[] = [
  { id: "overview", label: "总览" },
  { id: "table", label: "详尽表格" },
  { id: "events", label: "事件" },
  { id: "builds", label: "构建" },
  { id: "timeline", label: "时间线" },
];

const eventFilter = ref<"all" | "CHAMPION_KILL" | "CHAMPION_SPECIAL_KILL" | "BUILDING_KILL" | "ELITE_MONSTER_KILL">("all");

// Isolated sub-tab state -> switching tabs ONLY updates MatchDetailPanel, NEVER re-renders MatchHistoryView!
const activeSubTab = computed<DetailSubTab>({
  get: () => matchesStore.getDetailSubTab(props.activePuuid),
  set: (v) => matchesStore.setDetailSubTab(props.activePuuid, v),
});

const timeline = computed(() => matchesStore.timelines[props.match.gameId] ?? null);
const isTlLoading = computed(() => Boolean(matchesStore.timelineLoading[props.match.gameId]));
const tlError = computed(() => matchesStore.timelineErrors[props.match.gameId] ?? null);

watch(
  [activeSubTab, () => props.match.gameId],
  ([tab]) => {
    if (tab === "events" || tab === "builds" || tab === "timeline") {
      void matchesStore.loadMatchTimeline(props.match.gameId, props.match.platformMatchId);
    }
  },
  { immediate: true }
);

const isKiwi = computed(() => isKiwiQueue(props.match.queueId));
const durMins = computed(() => Math.max(1, props.match.gameDurationSec / 60));

const maxDmg = computed(() => Math.max(1, ...props.match.participants.map((p) => p.damageToChampions)));
const maxTaken = computed(() => Math.max(1, ...props.match.participants.map((p) => p.damageTaken)));

const bluePlayers = computed(() => props.match.participants.filter((p) => p.teamId === 100));
const redPlayers = computed(() => props.match.participants.filter((p) => p.teamId === 200));

function teamList(teamId: number): ScoredParticipant[] {
  return teamId === 100 ? bluePlayers.value : redPlayers.value;
}

function teamStats(teamId: number) {
  const ps = teamList(teamId);
  const kills = ps.reduce((s, p) => s + p.kills, 0);
  const deaths = ps.reduce((s, p) => s + p.deaths, 0);
  const assists = ps.reduce((s, p) => s + p.assists, 0);
  const gold = ps.reduce((s, p) => s + p.goldEarned, 0);
  const win = ps[0]?.win ?? false;
  return { kills, deaths, assists, gold, win };
}

function kdaRatio(p: ScoredParticipant): string {
  return ((p.kills + p.assists) / Math.max(1, p.deaths)).toFixed(2);
}

function kpPct(p: ScoredParticipant): number {
  const tk = Math.max(1, teamList(p.teamId).reduce((s, x) => s + x.kills, 0));
  return Math.round(((p.kills + p.assists) / tk) * 100);
}

function fmtNum(v: number): string {
  return Math.round(v).toLocaleString();
}

function fmtK(v: number): string {
  return (v / 1000).toFixed(2) + "k";
}

function fmtMinSec(ms: number): string {
  const totalSec = Math.max(0, Math.floor(ms / 1000));
  const m = Math.floor(totalSec / 60);
  const s = totalSec % 60;
  return String(m).padStart(2, "0") + ":" + String(s).padStart(2, "0");
}

function augBorder(augId: number): string {
  return augmentBorderClass(matchesStore.augmentMeta(augId));
}

function augTitle(augId: number): string {
  return augmentTooltip(augId, matchesStore.augmentMeta(augId));
}

function participantById(pid: number): ScoredParticipant | null {
  if (pid <= 0 || pid > props.match.participants.length) return null;
  return props.match.participants[pid - 1] ?? null;
}

function skillLetter(slot: number): string {
  return ["?", "Q", "W", "E", "R"][slot] ?? "?";
}

function skillClass(slot: number): string {
  if (slot === 1) return "bg-[#0284c7]/30 text-[#7dd3fc] border-[#38bdf8]/40";
  if (slot === 2) return "bg-[#059669]/30 text-[#6ee7b7] border-[#34d399]/40";
  if (slot === 3) return "bg-[#d97706]/30 text-[#fcd34d] border-[#fbbf24]/40";
  if (slot === 4) return "bg-[#be123c]/35 text-[#fda4af] border-[#fb7185]/45";
  return "bg-white/10 text-white border-white/15";
}

const filteredEvents = computed(() => {
  const list = timeline.value?.events ?? [];
  if (eventFilter.value === "all") return list;
  return list.filter((e) => e.eventType === eventFilter.value);
});

const tableRows = computed(() => {
  if (activeSubTab.value !== "table") return [];
  const ps = props.match.participants;
  const makeRow = (
    label: string,
    fn: (p: ScoredParticipant) => number,
    fmt: (v: number) => string,
    highlight: "max" | "min" | "none" = "max"
  ) => {
    const vals = ps.map(fn);
    const bestV =
      highlight === "max"
        ? Math.max(...vals)
        : highlight === "min"
          ? Math.min(...vals)
          : Number.NaN;
    return { label, vals, bestV, highlight, fmt };
  };
  return [
    makeRow("单局评分", (p) => p.score?.finalScore ?? 0, (v) => (v > 0 ? v.toFixed(1) : "—")),
    makeRow("纯表现分", (p) => p.score?.performanceScore ?? 0, (v) => (v > 0 ? v.toFixed(2) : "—")),
    makeRow("击杀", (p) => p.kills, (v) => String(v)),
    makeRow("阵亡", (p) => p.deaths, (v) => String(v), "none"),
    makeRow("助攻", (p) => p.assists, (v) => String(v)),
    makeRow("参团率", (p) => kpPct(p), (v) => v + "%"),
    makeRow("对英雄总伤害", (p) => p.damageToChampions, fmtNum),
    makeRow("物理伤害", (p) => p.physicalDamageToChampions, fmtNum),
    makeRow("魔法伤害", (p) => p.magicDamageToChampions, fmtNum),
    makeRow("真实伤害", (p) => p.trueDamageToChampions, fmtNum),
    makeRow("伤害转化率", (p) => (p.goldEarned > 0 ? (p.damageToChampions / p.goldEarned) * 100 : 0), (v) => v.toFixed(0) + "%"),
    makeRow("承受伤害", (p) => p.damageTaken, fmtNum),
    makeRow("自我减免", (p) => p.damageSelfMitigated, fmtNum),
    makeRow("总治疗量", (p) => p.totalHeal, fmtNum),
    makeRow("队友治疗+护盾", (p) => (p.healsOnTeammates ?? 0) + (p.shieldedOnTeammates ?? 0), (v) => (v > 0 ? fmtNum(v) : "—")),
    makeRow("控制时长 (秒)", (p) => p.timeCcingOthers, (v) => Math.round(v) + "s"),
    makeRow("对防御塔伤害", (p) => p.damageToTurrets, fmtNum),
    makeRow("总经济", (p) => p.goldEarned, fmtNum),
    makeRow("分均经济", (p) => p.goldEarned / durMins.value, (v) => v.toFixed(0)),
    makeRow("补刀数 (CS)", (p) => p.cs, (v) => String(v)),
    makeRow("视野得分", (p) => p.visionScore, (v) => (v > 0 ? String(Math.round(v)) : "—")),
  ];
});

const chartData = computed(() => {
  if (activeSubTab.value !== "timeline") return null;
  const frames = timeline.value?.frames ?? [];
  if (frames.length < 2) return null;
  const W = 720;
  const H = 180;
  const padX = 28;
  const padY = 18;
  const midY = H / 2;
  const maxAbs = Math.max(2000, ...frames.map((f) => Math.abs(f.goldDiff)));
  const pts = frames.map((f, idx) => {
    const x = padX + (idx / Math.max(1, frames.length - 1)) * (W - padX * 2);
    const y = midY - (f.goldDiff / maxAbs) * (midY - padY);
    return { x, y, diff: f.goldDiff, min: Math.round(f.timestampMs / 60000), blue: f.blueGold, red: f.redGold };
  });
  const linePath = pts.map((p, i) => (i === 0 ? "M" : "L") + p.x.toFixed(1) + "," + p.y.toFixed(1)).join(" ");
  const areaPath = linePath + " L" + pts[pts.length - 1].x.toFixed(1) + "," + midY + " L" + pts[0].x.toFixed(1) + "," + midY + " Z";
  const maxBlue = Math.max(0, ...frames.map((f) => f.goldDiff));
  const maxRed = Math.max(0, ...frames.map((f) => -f.goldDiff));
  const last = frames[frames.length - 1];
  return { W, H, padX, midY, maxAbs, pts, linePath, areaPath, maxBlue, maxRed, last };
});
</script>

<template>
  <div class="border-t border-white/[0.08] bg-[#141418]">
    <!-- Akari-style 5-Tab Bar -->
    <div class="flex items-center justify-between border-b border-white/[0.07] bg-[#18181d] px-3 py-1.5">
      <div class="flex items-center gap-1">
        <button
          v-for="tab in subTabs"
          :key="tab.id"
          type="button"
          class="cursor-pointer rounded-md px-3 py-1 text-[12px] font-medium transition-colors"
          :class="
            activeSubTab === tab.id
              ? 'bg-white/[0.13] text-white font-semibold'
              : 'text-white/65 hover:bg-white/[0.06] hover:text-white'
          "
          @click="activeSubTab = tab.id"
        >
          {{ tab.label }}
        </button>
      </div>
      <div class="num text-[11px] text-white/45">
        Game #{{ match.gameId }} · 点击玩家名新开标签
      </div>
    </div>

    <!-- TAB 1: OVERVIEW (Fixed-Width Aligned Flex Rows — 2/3/4 Augments Always Line Up!) -->
    <div v-if="activeSubTab === 'overview'" class="flex flex-col gap-2 overflow-x-auto p-2.5">
      <div
        v-for="teamId in [100, 200]"
        :key="teamId"
        class="overflow-hidden rounded-lg border border-white/[0.07] bg-[#19191e]"
        :class="isKiwi ? 'min-w-[832px]' : 'min-w-[728px]'"
      >
        <!-- Team Banner -->
        <div
          class="flex items-center gap-2 px-3 py-1.5 text-[12px]"
          :class="teamId === 100 ? 'bg-[#1d4ed8]/20' : 'bg-[#be123c]/20'"
        >
          <div class="flex min-w-[148px] flex-1 items-center gap-2.5">
            <span class="font-bold" :class="teamId === 100 ? 'text-[#93c5fd]' : 'text-[#fda4af]'">
              {{ match.isRemake ? "重开" : teamStats(teamId).win ? "胜利" : "失败" }}
              {{ teamId === 100 ? "蓝队" : "红队" }}
            </span>
            <span class="num text-white/85">
              {{ teamStats(teamId).kills }}/{{ teamStats(teamId).deaths }}/{{ teamStats(teamId).assists }}
            </span>
            <span class="num text-white/65">{{ fmtK(teamStats(teamId).gold) }}</span>
          </div>
          <div class="w-[100px] shrink-0 text-center text-[12px] text-white/60">KDA</div>
          <div v-if="isKiwi" class="w-[96px] shrink-0 text-center text-[12px] text-white/60">海克斯强化</div>
          <div class="w-[132px] shrink-0 text-center text-[12px] text-white/60">伤害 / 承伤</div>
          <div class="w-[64px] shrink-0 text-right text-[12px] text-white/60">经济</div>
          <div class="w-[162px] shrink-0 text-center text-[12px] text-white/60">装备</div>
          <div class="w-[46px] shrink-0 text-right text-[12px] text-white/60">评分</div>
        </div>

        <!-- Compact 5 Player Rows (Every Non-Name Column Has Strict Fixed Width!) -->
        <div class="divide-y divide-white/[0.045]">
          <div
            v-for="p in teamList(teamId)"
            :key="p.puuid || p.championId + p.gameName"
            class="flex items-center gap-2 px-3 py-1.5 text-[12px] hover:bg-white/[0.025]"
            :class="p.puuid === activePuuid ? 'bg-[#3b82f6]/[0.12]' : ''"
          >
            <!-- Champ + Spells + Name (flex-1) -->
            <div class="flex min-w-[148px] flex-1 items-center gap-1.5">
              <div class="relative h-7 w-7 shrink-0">
                <img
                  v-if="matchesStore.championMeta(p.championId)?.iconUrl"
                  :src="matchesStore.championMeta(p.championId)!.iconUrl"
                  loading="lazy"
                  decoding="async"
                  class="h-7 w-7 rounded-full border border-white/15 object-cover"
                />
                <span class="num absolute -bottom-0.5 -right-0.5 rounded bg-black/90 px-1 text-[9px] leading-tight text-white">
                  {{ p.champLevel }}
                </span>
              </div>
              <div class="flex w-[15px] shrink-0 flex-col gap-0.5">
                <img
                  v-if="matchesStore.summonerSpellIconUrl(p.spell1Id)"
                  :src="matchesStore.summonerSpellIconUrl(p.spell1Id)!"
                  loading="lazy"
                  decoding="async"
                  class="h-[14px] w-[14px] rounded-[2px] object-cover"
                />
                <div v-else class="h-[14px] w-[14px] rounded-[2px] bg-black/30" />
                <img
                  v-if="matchesStore.summonerSpellIconUrl(p.spell2Id)"
                  :src="matchesStore.summonerSpellIconUrl(p.spell2Id)!"
                  loading="lazy"
                  decoding="async"
                  class="h-[14px] w-[14px] rounded-[2px] object-cover"
                />
                <div v-else class="h-[14px] w-[14px] rounded-[2px] bg-black/30" />
              </div>
              <button
                type="button"
                class="min-w-0 flex-1 cursor-pointer truncate text-left text-[12px] hover:text-[#7dd3fc] hover:underline"
                :class="p.puuid === activePuuid ? 'font-bold text-white' : 'font-medium text-white/85'"
                :title="p.gameName + (p.tagLine ? '#' + p.tagLine : '')"
                @click="matchesStore.openPlayerTab(p)"
              >
                {{ p.gameName || "未知玩家" }}
                <span v-if="p.tagLine" class="text-[11px] font-normal text-white/45">#{{ p.tagLine }}</span>
              </button>
            </div>

            <!-- KDA + KP (Fixed 100px to prevent ARAM high-kill wrap) -->
            <div class="num w-[100px] shrink-0 text-center leading-tight">
              <div class="whitespace-nowrap text-[12px] font-semibold text-white">
                {{ p.kills }}/{{ p.deaths }}/{{ p.assists }}
                <span class="text-[11px] font-normal text-white/60">({{ kpPct(p) }}%)</span>
              </div>
              <div class="text-[11px] text-white/55">{{ kdaRatio(p) }} KDA</div>
            </div>

            <!-- KIWI Augments (STRICT Fixed 96px 4-slot grid -> 100% column alignment!) -->
            <div v-if="isKiwi" class="grid w-[96px] shrink-0 grid-cols-4 gap-0.5">
              <template v-for="slot in 4" :key="slot">
                <div
                  v-if="p.augments[slot - 1]"
                  class="grid h-[22px] w-[22px] place-items-center overflow-hidden rounded border p-0.5"
                  :class="augBorder(p.augments[slot - 1])"
                  :title="augTitle(p.augments[slot - 1])"
                >
                  <img
                    v-if="matchesStore.augmentMeta(p.augments[slot - 1])?.iconUrl"
                    :src="matchesStore.augmentMeta(p.augments[slot - 1])!.iconUrl"
                    loading="lazy"
                    decoding="async"
                    class="h-full w-full object-contain"
                  />
                  <Sparkles v-else class="h-3 w-3 text-[#d8b4fe]" />
                </div>
                <div v-else class="h-[22px] w-[22px] rounded border border-white/[0.05] bg-black/20" />
              </template>
            </div>

            <!-- Side-by-Side Damage Dealt & Taken Bars (Fixed 132px) -->
            <div class="grid w-[132px] shrink-0 grid-cols-2 gap-1.5">
              <div class="flex flex-col gap-0.5" :title="'对英雄伤害：' + fmtNum(p.damageToChampions)">
                <div class="num text-center text-[11px] text-white/90">{{ fmtNum(p.damageToChampions) }}</div>
                <div class="h-1.5 w-full overflow-hidden rounded-full bg-white/[0.08]">
                  <div
                    class="h-full rounded-full bg-gradient-to-r from-[#fb923c] to-[#ef4444]"
                    :style="{ width: Math.max(4, Math.round((p.damageToChampions / maxDmg) * 100)) + '%' }"
                  />
                </div>
              </div>
              <div class="flex flex-col gap-0.5" :title="'承受伤害：' + fmtNum(p.damageTaken)">
                <div class="num text-center text-[11px] text-white/65">{{ fmtNum(p.damageTaken) }}</div>
                <div class="h-1.5 w-full overflow-hidden rounded-full bg-white/[0.08]">
                  <div
                    class="h-full rounded-full bg-gradient-to-r from-[#38bdf8] to-[#6366f1]"
                    :style="{ width: Math.max(4, Math.round((p.damageTaken / maxTaken) * 100)) + '%' }"
                  />
                </div>
              </div>
            </div>

            <!-- Gold + Gold/min (Fixed 64px) -->
            <div class="num w-[64px] shrink-0 text-right leading-tight">
              <div class="text-[11.5px] font-medium text-white/90">{{ fmtK(p.goldEarned) }}</div>
              <div class="text-[10.5px] text-white/50">{{ (p.goldEarned / durMins).toFixed(0) }}/分</div>
            </div>

            <!-- 6 Items + Trinket Inline (Fixed 162px) -->
            <div class="flex w-[162px] shrink-0 items-center gap-0.5">
              <div
                v-for="(itemId, idx) in p.items.slice(0, 7)"
                :key="idx"
                class="h-[22px] w-[22px] overflow-hidden border border-white/10 bg-black/45"
                :class="idx === 6 ? 'ml-0.5 rounded-full' : 'rounded-[4px]'"
                :title="matchesStore.itemMeta(itemId)?.name ?? (itemId ? '装备 #' + itemId : '空栏位')"
              >
                <img
                  v-if="itemId && matchesStore.itemMeta(itemId)?.iconUrl"
                  :src="matchesStore.itemMeta(itemId)!.iconUrl"
                  loading="lazy"
                  decoding="async"
                  class="h-full w-full object-cover"
                />
              </div>
            </div>

            <!-- OP.GG 10-Point Single Score + MVP/SVP (Fixed 46px) -->
            <div
              class="num flex w-[46px] shrink-0 flex-col items-end justify-center leading-tight"
              :title="
                p.score
                  ? p.score.dominantRole + ' · 评级 ' + p.score.matchGrade + '（纯表现 ' + p.score.performanceScore.toFixed(2) + '）'
                  : '不计分'
              "
            >
              <div
                class="text-[12.5px] font-bold"
                :class="singleMatchScoreColor(p.score?.finalScore)"
              >
                {{ formatSingleScore(p.score?.finalScore) }}
              </div>
              <span
                v-if="p.score?.isMvp"
                class="mt-0.5 rounded bg-[#f5c97a] px-1 text-[9.5px] font-bold leading-[14px] text-[#141418]"
              >
                MVP
              </span>
              <span
                v-else-if="p.score?.isSvp"
                class="mt-0.5 rounded bg-[#7c3aed] px-1 text-[9.5px] font-bold leading-[14px] text-white"
              >
                SVP
              </span>
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- TAB 2: DETAILED COMPARISON TABLE (详尽表格) -->
    <div v-else-if="activeSubTab === 'table'" class="overflow-x-auto p-2.5">
      <table class="w-full border-collapse text-[12px]">
        <thead>
          <tr class="border-b border-white/[0.08] bg-[#1a1a20]">
            <th class="w-32 px-2.5 py-2 text-left font-medium text-white/65">指标</th>
            <th
              v-for="p in match.participants"
              :key="p.puuid || p.championId + p.gameName"
              class="px-1.5 py-2 text-center"
              :class="p.puuid === activePuuid ? 'bg-[#3b82f6]/15' : ''"
            >
              <div class="flex flex-col items-center gap-1">
                <img
                  v-if="matchesStore.championMeta(p.championId)?.iconUrl"
                  :src="matchesStore.championMeta(p.championId)!.iconUrl"
                  loading="lazy"
                  decoding="async"
                  class="h-6 w-6 rounded-full border object-cover"
                  :class="p.teamId === 100 ? 'border-[#3b82f6]/75' : 'border-[#f43f5e]/75'"
                />
                <span class="max-w-[70px] truncate text-[11px] font-medium text-white/85">
                  {{ p.gameName }}
                </span>
              </div>
            </th>
          </tr>
        </thead>
        <tbody class="divide-y divide-white/[0.045]">
          <tr v-for="row in tableRows" :key="row.label" class="hover:bg-white/[0.025]">
            <td class="px-2.5 py-1.5 text-white/65">{{ row.label }}</td>
            <td
              v-for="(val, idx) in row.vals"
              :key="idx"
              class="num px-1.5 py-1.5 text-center"
              :class="[
                match.participants[idx]?.puuid === activePuuid ? 'bg-[#3b82f6]/[0.08]' : '',
                row.highlight !== 'none' && val > 0 && val === row.bestV ? 'font-bold text-[#fcd34d]' : 'text-white/85',
              ]"
            >
              {{ row.fmt(val) }}
            </td>
          </tr>
        </tbody>
      </table>
    </div>

    <!-- TAB 3: EVENTS TIMELINE (事件) -->
    <div v-else-if="activeSubTab === 'events'" class="p-3">
      <div v-if="isTlLoading" class="flex items-center justify-center gap-2 py-8 text-[12.5px] text-white/65">
        <RefreshCw class="h-4 w-4 animate-spin text-[#5eead4]" />
        <span>正在加载本局事件时间线...</span>
      </div>
      <div v-else-if="tlError" class="py-6 text-center text-[12.5px] text-[#fb7185]">
        {{ tlError }}
      </div>
      <div v-else-if="timeline">
        <div class="mb-2.5 flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-1">
            <button
              v-for="f in [
                { id: 'all', label: '全部事件' },
                { id: 'CHAMPION_KILL', label: '击杀' },
                { id: 'CHAMPION_SPECIAL_KILL', label: '多杀/一血' },
                { id: 'BUILDING_KILL', label: '推塔/水晶' },
                { id: 'ELITE_MONSTER_KILL', label: '史诗野怪' },
              ]"
              :key="f.id"
              type="button"
              class="cursor-pointer rounded-md border px-2.5 py-0.5 text-[11.5px] transition-colors"
              :class="
                eventFilter === f.id
                  ? 'border-white/20 bg-white/[0.12] text-white'
                  : 'border-white/[0.06] bg-white/[0.02] text-white/65 hover:text-white'
              "
              @click="eventFilter = f.id as any"
            >
              {{ f.label }}
            </button>
          </div>
          <span class="num text-[11px] text-white/50">
            来源：{{ timeline.source.toUpperCase() }} · 共 {{ filteredEvents.length }} 条
          </span>
        </div>
        <div class="max-h-[300px] divide-y divide-white/[0.045] overflow-y-auto rounded-lg border border-white/[0.07] bg-[#18181d]">
          <div v-if="filteredEvents.length === 0" class="py-8 text-center text-[12px] text-white/55">
            当前筛选分类下暂无事件记录
          </div>
          <div
            v-for="(ev, idx) in filteredEvents"
            :key="idx"
            class="flex items-center gap-2.5 px-3 py-1.5 text-[12px]"
          >
            <span class="num w-11 shrink-0 text-[11.5px] text-white/50">{{ fmtMinSec(ev.timestampMs) }}</span>
            <template v-if="ev.eventType === 'CHAMPION_KILL'">
              <img
                v-if="participantById(ev.killerId) && matchesStore.championMeta(participantById(ev.killerId)!.championId)?.iconUrl"
                :src="matchesStore.championMeta(participantById(ev.killerId)!.championId)!.iconUrl"
                loading="lazy"
                decoding="async"
                class="h-5 w-5 rounded object-cover"
              />
              <span class="font-medium text-white/90">
                {{ participantById(ev.killerId)?.gameName ?? "防御塔/小兵" }}
              </span>
              <span class="text-white/45">击杀</span>
              <img
                v-if="participantById(ev.victimId) && matchesStore.championMeta(participantById(ev.victimId)!.championId)?.iconUrl"
                :src="matchesStore.championMeta(participantById(ev.victimId)!.championId)!.iconUrl"
                loading="lazy"
                decoding="async"
                class="h-5 w-5 rounded object-cover"
              />
              <span class="font-medium text-[#fda4af]">
                {{ participantById(ev.victimId)?.gameName ?? ("#" + ev.victimId) }}
              </span>
              <div v-if="ev.assistingIds.length > 0" class="ml-auto flex items-center gap-1">
                <span class="text-[11px] text-white/45">助攻</span>
                <template v-for="aid in ev.assistingIds" :key="aid">
                  <img
                    v-if="participantById(aid) && matchesStore.championMeta(participantById(aid)!.championId)?.iconUrl"
                    :src="matchesStore.championMeta(participantById(aid)!.championId)!.iconUrl"
                    :title="participantById(aid)?.gameName"
                    loading="lazy"
                    decoding="async"
                    class="h-4.5 w-4.5 rounded object-cover"
                  />
                </template>
              </div>
            </template>
            <template v-else>
              <img
                v-if="participantById(ev.killerId) && matchesStore.championMeta(participantById(ev.killerId)!.championId)?.iconUrl"
                :src="matchesStore.championMeta(participantById(ev.killerId)!.championId)!.iconUrl"
                loading="lazy"
                decoding="async"
                class="h-5 w-5 rounded object-cover"
              />
              <span class="font-medium text-[#fcd34d]">{{ ev.detail || ev.eventType }}</span>
              <span v-if="participantById(ev.killerId)" class="text-white/65">
                · {{ participantById(ev.killerId)?.gameName }}
              </span>
            </template>
          </div>
        </div>
      </div>
    </div>

    <!-- TAB 4: BUILDS (构建) -->
    <div v-else-if="activeSubTab === 'builds'" class="p-3">
      <div v-if="isTlLoading" class="flex items-center justify-center gap-2 py-8 text-[12.5px] text-white/65">
        <RefreshCw class="h-4 w-4 animate-spin text-[#5eead4]" />
        <span>正在加载技能加点与出装顺序...</span>
      </div>
      <div v-else-if="tlError" class="py-6 text-center text-[12.5px] text-[#fb7185]">{{ tlError }}</div>
      <div v-else-if="timeline && timeline.builds.length === 0" class="py-8 text-center text-[12px] text-white/55">
        该对局暂无技能加点与出装时间线数据
      </div>
      <div v-else-if="timeline" class="flex max-h-[340px] flex-col gap-2 overflow-y-auto">
        <div
          v-for="b in timeline.builds"
          :key="b.participantId"
          class="rounded-lg border border-white/[0.07] bg-[#18181d] p-2.5"
          :class="participantById(b.participantId)?.puuid === activePuuid ? 'border-[#3b82f6]/45 bg-[#3b82f6]/[0.08]' : ''"
        >
          <div class="mb-2 flex items-center gap-2">
            <img
              v-if="participantById(b.participantId) && matchesStore.championMeta(participantById(b.participantId)!.championId)?.iconUrl"
              :src="matchesStore.championMeta(participantById(b.participantId)!.championId)!.iconUrl"
              loading="lazy"
              decoding="async"
              class="h-6 w-6 rounded-full border object-cover"
              :class="b.participantId <= 5 ? 'border-[#3b82f6]/75' : 'border-[#f43f5e]/75'"
            />
            <span class="text-[12px] font-semibold text-white">
              {{ participantById(b.participantId)?.gameName ?? ("玩家 #" + b.participantId) }}
            </span>
          </div>
          <div v-if="b.skillOrder.length > 0" class="mb-2 flex flex-wrap items-center gap-1">
            <span class="mr-1 text-[11px] text-white/50">加点</span>
            <span
              v-for="(sk, idx) in b.skillOrder"
              :key="idx"
              class="num inline-flex h-5 w-5 items-center justify-center rounded border text-[11px] font-bold"
              :class="skillClass(sk.skillSlot)"
              :title="'Lv.' + (idx + 1) + ' ' + skillLetter(sk.skillSlot) + ' (' + fmtMinSec(sk.timestampMs) + ')'"
            >
              {{ skillLetter(sk.skillSlot) }}
            </span>
          </div>
          <div v-if="b.itemGroups.length > 0" class="flex flex-wrap items-center gap-1">
            <span class="mr-1 text-[11px] text-white/50">出装</span>
            <template v-for="(grp, gIdx) in b.itemGroups" :key="gIdx">
              <div class="inline-flex items-center gap-0.5 rounded bg-black/35 px-1.5 py-0.5">
                <span class="num mr-1 text-[10.5px] text-white/50">{{ fmtMinSec(grp.timestampMs) }}</span>
                <template v-for="(iid, iIdx) in grp.itemIds" :key="iIdx">
                  <img
                    v-if="matchesStore.itemMeta(iid)?.iconUrl"
                    :src="matchesStore.itemMeta(iid)!.iconUrl"
                    :title="matchesStore.itemMeta(iid)!.name"
                    loading="lazy"
                    decoding="async"
                    class="h-5 w-5 rounded-[3px] object-cover"
                  />
                </template>
              </div>
              <ArrowRight v-if="gIdx < b.itemGroups.length - 1" class="h-3 w-3 text-white/35" />
            </template>
          </div>
        </div>
      </div>
    </div>

    <!-- TAB 5: TIMELINE GOLD-DIFF CHART (时间线) -->
    <div v-else class="p-3">
      <div v-if="isTlLoading" class="flex items-center justify-center gap-2 py-8 text-[12.5px] text-white/65">
        <RefreshCw class="h-4 w-4 animate-spin text-[#5eead4]" />
        <span>正在加载经济差时间线...</span>
      </div>
      <div v-else-if="tlError" class="py-6 text-center text-[12.5px] text-[#fb7185]">{{ tlError }}</div>
      <div v-else-if="chartData" class="rounded-lg border border-white/[0.07] bg-[#18181d] p-3">
        <div class="mb-2 flex flex-wrap items-center justify-between gap-2 text-[12px]">
          <span class="font-semibold text-white">蓝/红团队经济差走势（蓝方正值 · 红方负值）</span>
          <div class="num flex items-center gap-3 text-[11.5px]">
            <span class="text-[#93c5fd]">蓝方最大领先 +{{ fmtK(chartData.maxBlue) }}</span>
            <span class="text-[#fda4af]">红方最大领先 +{{ fmtK(chartData.maxRed) }}</span>
            <span class="text-white/65">终局 {{ fmtK(chartData.last.blueGold) }} vs {{ fmtK(chartData.last.redGold) }}</span>
          </div>
        </div>
        <svg :viewBox="'0 0 ' + chartData.W + ' ' + chartData.H" class="h-[180px] w-full">
          <defs>
            <linearGradient id="lkGoldGrad" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stop-color="#3b82f6" stop-opacity="0.45" />
              <stop offset="50%" stop-color="#3b82f6" stop-opacity="0.06" />
              <stop offset="50%" stop-color="#f43f5e" stop-opacity="0.06" />
              <stop offset="100%" stop-color="#f43f5e" stop-opacity="0.45" />
            </linearGradient>
          </defs>
          <line
            :x1="chartData.padX"
            :y1="chartData.midY"
            :x2="chartData.W - chartData.padX"
            :y2="chartData.midY"
            stroke="rgba(255,255,255,0.22)"
            stroke-dasharray="4 4"
          />
          <path :d="chartData.areaPath" fill="url(#lkGoldGrad)" />
          <path :d="chartData.linePath" fill="none" stroke="#f4f4f6" stroke-width="2" />
          <g v-for="(pt, idx) in chartData.pts" :key="idx">
            <circle :cx="pt.x" :cy="pt.y" r="2.6" :fill="pt.diff >= 0 ? '#60a5fa' : '#fb7185'">
              <title>{{ pt.min }} 分钟：{{ pt.diff >= 0 ? "蓝方领先 +" : "红方领先 +" }}{{ fmtNum(Math.abs(pt.diff)) }}</title>
            </circle>
            <text
              v-if="idx === 0 || idx === chartData.pts.length - 1 || idx % Math.max(1, Math.floor(chartData.pts.length / 6)) === 0"
              :x="pt.x"
              :y="chartData.H - 2"
              text-anchor="middle"
              fill="rgba(255,255,255,0.5)"
              font-size="10"
            >
              {{ pt.min }}m
            </text>
          </g>
        </svg>
      </div>
      <div v-else class="py-6 text-center text-[12px] text-white/50">暂无时间线帧数据</div>
    </div>
  </div>
</template>
