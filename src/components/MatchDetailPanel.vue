<script setup lang="ts">
import { ownedAugments } from "@/lib/augmentLoadout";
import { computed, ref, watch } from "vue";
import { matchKey, useMatchesStore, type DetailSubTab } from "@/stores/matches";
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

type EventFilterId =
  | "all"
  | "CHAMPION_KILL"
  | "CHAMPION_SPECIAL_KILL"
  | "BUILDING_KILL"
  | "ELITE_MONSTER_KILL";

const eventFilterOptions: { id: EventFilterId; label: string }[] = [
  { id: "all", label: "全部事件" },
  { id: "CHAMPION_KILL", label: "击杀" },
  { id: "CHAMPION_SPECIAL_KILL", label: "多杀/一血" },
  { id: "BUILDING_KILL", label: "推塔/水晶" },
  { id: "ELITE_MONSTER_KILL", label: "史诗野怪" },
];

const eventFilter = ref<EventFilterId>("all");

// Isolated sub-tab state -> switching tabs ONLY updates MatchDetailPanel, NEVER re-renders MatchHistoryView!
const activeSubTab = computed<DetailSubTab>({
  get: () => matchesStore.getDetailSubTab(props.activePuuid),
  set: (v) => matchesStore.setDetailSubTab(props.activePuuid, v),
});

const timelineKey = computed(() => matchKey(props.match));
const timeline = computed(() => matchesStore.timelines[timelineKey.value] ?? null);
const isTlLoading = computed(() => Boolean(matchesStore.timelineLoading[timelineKey.value]));
const tlError = computed(() => matchesStore.timelineErrors[timelineKey.value] ?? null);

function retryTimeline() {
  const { gameId, platformMatchId, gameCreationMs } = props.match;
  void matchesStore.loadMatchTimeline(gameId, platformMatchId, gameCreationMs);
}

watch(
  [activeSubTab, timelineKey],
  ([tab]) => {
    if (tab === "events" || tab === "builds" || tab === "timeline") {
      retryTimeline();
    }
  },
  { immediate: true }
);

const isKiwi = computed(() => isKiwiQueue(props.match.queueId));
const durMins = computed(() => Math.max(1, props.match.gameDurationSec / 60));

const maxDmg = computed(() =>
  Math.max(1, ...props.match.participants.map((p) => (Number.isFinite(p.damageToChampions) ? Math.max(0, p.damageToChampions) : 0)))
);
const maxTaken = computed(() =>
  Math.max(1, ...props.match.participants.map((p) => (Number.isFinite(p.damageTaken) ? Math.max(0, p.damageTaken) : 0)))
);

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
  if (slot === 1) return "bg-[#12263a] text-[#93c5fd] border-[#7aa2f7]/50";
  if (slot === 2) return "bg-[#0f2922] text-[#52e0a8] border-[#52e0a8]/50";
  if (slot === 3) return "bg-[#291f0e] text-[#f0d9a0] border-[#d8b46a]/55";
  if (slot === 4) return "bg-[#2d131a] text-[#fda4af] border-[#d9778a]/55";
  return "bg-[#191613] text-[#f5efe6] border-[#9a7b42]/35";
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
    makeRow(
      "伤害转化率",
      (p) => (p.goldEarned > 0 ? (p.damageToChampions / p.goldEarned) * 100 : 0),
      (v) => v.toFixed(0) + "%"
    ),
    makeRow("承受伤害", (p) => p.damageTaken, fmtNum),
    makeRow("自我减免", (p) => p.damageSelfMitigated, fmtNum),
    makeRow("总治疗量", (p) => p.totalHeal, fmtNum),
    makeRow(
      "队友治疗+护盾",
      (p) => (p.healsOnTeammates ?? 0) + (p.shieldedOnTeammates ?? 0),
      (v) => (v > 0 ? fmtNum(v) : "—")
    ),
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
    return {
      x,
      y,
      diff: f.goldDiff,
      min: Math.round(f.timestampMs / 60000),
      blue: f.blueGold,
      red: f.redGold,
    };
  });
  const linePath = pts
    .map((p, i) => (i === 0 ? "M" : "L") + p.x.toFixed(1) + "," + p.y.toFixed(1))
    .join(" ");
  const areaPath =
    linePath +
    " L" +
    pts[pts.length - 1].x.toFixed(1) +
    "," +
    midY +
    " L" +
    pts[0].x.toFixed(1) +
    "," +
    midY +
    " Z";
  const maxBlue = Math.max(0, ...frames.map((f) => f.goldDiff));
  const maxRed = Math.max(0, ...frames.map((f) => -f.goldDiff));
  const last = frames[frames.length - 1];
  return { W, H, padX, midY, maxAbs, pts, linePath, areaPath, maxBlue, maxRed, last };
});

const goldGradId = computed(() => "lkGoldGrad-" + props.match.gameId);
</script>

<template>
  <div class="border-t border-[#9a7b42]/30 bg-[#0e0c0a]">
    <!-- Obsidian Gilded 5-Tab Bar -->
    <div class="flex items-center justify-between gap-2 border-b border-[#9a7b42]/25 bg-[#13110f] px-3.5 py-1.5">
      <div role="tablist" aria-label="对局详情视图" class="flex items-center gap-1">
        <button
          v-for="tab in subTabs"
          :key="tab.id"
          type="button"
          role="tab"
          :aria-selected="activeSubTab === tab.id"
          class="chamfer-sm cursor-pointer whitespace-nowrap border px-3 py-1 text-[12px] font-medium transition-colors duration-100"
          :class="
            activeSubTab === tab.id
              ? 'border-[#d8b46a]/60 bg-[#241d13] font-semibold text-[#f0d9a0]'
              : 'border-transparent text-[#a99e8e] hover:border-[#9a7b42]/30 hover:bg-[#191613] hover:text-[#f5efe6]'
          "
          @click="activeSubTab = tab.id"
        >
          {{ tab.label }}
        </button>
      </div>
      <div class="font-tech whitespace-nowrap text-[12px] text-[#a99e8e]">
        Game #{{ match.gameId }} · 点击玩家名新开标签
      </div>
    </div>

    <!-- TAB 1: OVERVIEW -->
    <div v-if="activeSubTab === 'overview'" class="flex flex-col gap-2.5 overflow-x-auto p-2.5 pb-3.5">
      <div
        v-for="teamId in [100, 200]"
        :key="teamId"
        class="overflow-hidden border border-[#9a7b42]/30 bg-[#13110f]"
        :class="isKiwi ? 'min-w-[800px]' : 'min-w-[704px]'"
      >
        <!-- Team Banner -->
        <div
          class="flex items-center gap-2 border-b px-3 py-1.5 text-[12px]"
          :class="
            teamId === 100
              ? 'border-[#7aa2f7]/25 bg-[#7aa2f7]/12'
              : 'border-[#d9778a]/25 bg-[#d9778a]/12'
          "
        >
          <div class="flex min-w-[140px] flex-1 items-center gap-2">
            <span
              class="whitespace-nowrap font-bold"
              :class="teamId === 100 ? 'text-[#93c5fd]' : 'text-[#fda4af]'"
            >
              {{ match.isRemake ? "重开" : teamStats(teamId).win ? "胜利" : "失败" }}
              {{ teamId === 100 ? "蓝队" : "红队" }}
            </span>
            <span class="font-tech font-semibold text-[#f5efe6]">
              {{ teamStats(teamId).kills }}/{{ teamStats(teamId).deaths }}/{{ teamStats(teamId).assists }}
            </span>
            <span class="font-tech text-[#f0d9a0]">{{ fmtK(teamStats(teamId).gold) }}</span>
          </div>
          <div class="w-[92px] shrink-0 whitespace-nowrap text-center text-[12px] text-[#a99e8e]">KDA / 参团率</div>
          <div v-if="isKiwi" class="w-[96px] shrink-0 whitespace-nowrap text-center text-[12px] text-[#a99e8e]">
            海克斯强化
          </div>
          <div class="w-[124px] shrink-0 whitespace-nowrap text-center text-[12px] text-[#a99e8e]">
            伤害 / 承伤
          </div>
          <div class="w-[60px] shrink-0 whitespace-nowrap text-right text-[12px] text-[#a99e8e]">经济</div>
          <div class="w-[168px] shrink-0 whitespace-nowrap text-center text-[12px] text-[#a99e8e]">装备</div>
          <div class="w-[46px] shrink-0 whitespace-nowrap text-right text-[12px] text-[#a99e8e]">评分</div>
        </div>

        <!-- Compact 5 Player Rows (Strict Fixed Column Widths) -->
        <div class="divide-y divide-[#9a7b42]/15">
          <div
            v-for="p in teamList(teamId)"
            :key="p.puuid || p.championId + p.gameName"
            class="flex items-center gap-2 px-3 py-1.5 text-[12px] transition-colors duration-100 hover:bg-[#191613]/85"
            :class="p.puuid === activePuuid ? 'bg-[#241d13]/85' : ''"
          >
            <!-- Champ + Spells + Name (flex-1) -->
            <div class="flex min-w-[140px] flex-1 items-center gap-1.5">
              <div class="relative h-7 w-7 shrink-0">
                <img
                  v-if="matchesStore.championMeta(p.championId)?.iconUrl"
                  :src="matchesStore.championMeta(p.championId)!.iconUrl"
                  loading="lazy"
                  decoding="async"
                  class="h-7 w-7 border bg-[#191613] object-cover"
                  :class="
                    p.puuid === activePuuid
                      ? 'border-[#d8b46a]'
                      : teamId === 100
                        ? 'border-[#7aa2f7]/55'
                        : 'border-[#d9778a]/55'
                  "
                />
                <div v-else class="h-7 w-7 border border-[#9a7b42]/30 bg-[#191613]" />
                <span
                  class="font-tech absolute -bottom-0.5 -right-0.5 border border-[#9a7b42]/50 bg-[#0b0a09] px-1 text-[12px] font-bold leading-tight text-[#f5efe6]"
                >
                  {{ p.champLevel }}
                </span>
              </div>
              <div class="flex w-[15px] shrink-0 flex-col gap-0.5">
                <img
                  v-if="matchesStore.summonerSpellIconUrl(p.spell1Id)"
                  :src="matchesStore.summonerSpellIconUrl(p.spell1Id)!"
                  loading="lazy"
                  decoding="async"
                  class="h-[14px] w-[14px] border border-[#9a7b42]/35 bg-[#191613] object-cover"
                />
                <div v-else class="h-[14px] w-[14px] border border-[#9a7b42]/20 bg-[#191613]" />
                <img
                  v-if="matchesStore.summonerSpellIconUrl(p.spell2Id)"
                  :src="matchesStore.summonerSpellIconUrl(p.spell2Id)!"
                  loading="lazy"
                  decoding="async"
                  class="h-[14px] w-[14px] border border-[#9a7b42]/35 bg-[#191613] object-cover"
                />
                <div v-else class="h-[14px] w-[14px] border border-[#9a7b42]/20 bg-[#191613]" />
              </div>
              <button
                type="button"
                :disabled="!p.puuid"
                class="min-w-0 flex-1 cursor-pointer truncate text-left text-[13px] transition-colors duration-100 hover:text-[#f0d9a0] hover:underline disabled:cursor-default disabled:hover:no-underline"
                :class="p.puuid === activePuuid ? 'font-bold text-[#f0d9a0]' : 'font-medium text-[#f5efe6]'"
                :title="p.gameName + (p.tagLine ? '#' + p.tagLine : '')"
                :aria-label="p.gameName + (p.tagLine ? '#' + p.tagLine : '') + ' 的战绩'"
                @click="p.puuid && matchesStore.openPlayerTab(p)"
              >
                {{ p.gameName || "未知玩家" }}
              </button>
            </div>

            <!-- KDA + KP (Fixed 92px) -->
            <div class="font-tech w-[92px] shrink-0 text-center leading-tight">
              <div class="whitespace-nowrap text-[12px] font-semibold text-[#f5efe6]">
                {{ p.kills }}/<span class="text-[#d9778a]">{{ p.deaths }}</span>/{{ p.assists }}
              </div>
              <div class="flex justify-center gap-2 text-[12px] text-[#a99e8e]">
                <span title="KDA">{{ kdaRatio(p) }}</span>
                <span title="参团率">{{ kpPct(p) }}%</span>
              </div>
            </div>

            <!-- Keep damage and gear aligned even when only one player has a bonus. -->
            <div v-if="isKiwi" data-match-augments class="grid w-[96px] shrink-0 justify-center gap-0.5"
              :class="p.augments.length > 4 ? 'grid-cols-[repeat(3,22px)]' : 'grid-cols-4'">
              <template v-for="id in ownedAugments(p.augments)" :key="id">
                <div
                  class="grid h-[22px] w-[22px] place-items-center overflow-hidden border p-0.5"
                  :class="augBorder(id)"
                  :title="augTitle(id)"
                >
                  <img
                    v-if="matchesStore.augmentMeta(id)?.iconUrl"
                    :src="matchesStore.augmentMeta(id)!.iconUrl"
                    loading="lazy"
                    decoding="async"
                    class="h-full w-full object-contain"
                  />
                  <Sparkles v-else class="h-3 w-3 text-[#e9d5ff]" />
                </div>
              </template>
              <div v-for="n in Math.max(0, 4 - p.augments.length)" :key="'empty-' + n"
                class="h-[22px] w-[22px] border border-[#9a7b42]/20 bg-[#191613]" />
            </div>

            <!-- Side-by-Side Damage Dealt & Taken Bars (Preserved 124px Dual Progress Bars) -->
            <div class="grid w-[124px] shrink-0 grid-cols-2 gap-1.5">
              <div class="flex flex-col gap-0.5" :title="'对英雄伤害：' + fmtNum(p.damageToChampions)">
                <div class="font-tech text-center text-[12px] font-medium text-[#f5efe6]">
                  {{ fmtNum(p.damageToChampions) }}
                </div>
                <div class="h-1.5 w-full overflow-hidden bg-[#221e19]">
                  <div
                    class="h-full bg-gradient-to-r from-[#d9778a] via-[#d8b46a] to-[#f0d9a0]"
                    :style="{
                      width:
                        (p.damageToChampions > 0
                          ? Math.max(4, Math.min(100, Math.round((p.damageToChampions / maxDmg) * 100)))
                          : 0) + '%',
                    }"
                  />
                </div>
              </div>
              <div class="flex flex-col gap-0.5" :title="'承受伤害：' + fmtNum(p.damageTaken)">
                <div class="font-tech text-center text-[12px] text-[#a99e8e]">
                  {{ fmtNum(p.damageTaken) }}
                </div>
                <div class="h-1.5 w-full overflow-hidden bg-[#221e19]">
                  <div
                    class="h-full bg-gradient-to-r from-[#7aa2f7] to-[#93c5fd]"
                    :style="{
                      width:
                        (p.damageTaken > 0
                          ? Math.max(4, Math.min(100, Math.round((p.damageTaken / maxTaken) * 100)))
                          : 0) + '%',
                    }"
                  />
                </div>
              </div>
            </div>

            <!-- Gold + Gold/min (Fixed 60px) -->
            <div class="font-tech w-[60px] shrink-0 text-right leading-tight">
              <div class="text-[12px] font-medium text-[#f0d9a0]">{{ fmtK(p.goldEarned) }}</div>
              <div class="text-[12px] text-[#a99e8e]">{{ (p.goldEarned / durMins).toFixed(0) }}/分</div>
            </div>

            <!-- 6 Items + Gilded Square Trinket Inline (Fixed 168px) -->
            <div class="flex w-[168px] shrink-0 items-center gap-0.5">
              <div
                v-for="(itemId, idx) in p.items.slice(0, 7)"
                :key="idx"
                class="h-[22px] w-[22px] shrink-0 overflow-hidden border bg-[#191613]"
                :class="
                  idx === 6
                    ? 'ml-0.5 border-[#d8b46a]/60 bg-[#191613]'
                    : itemId
                      ? 'border-[#9a7b42]/45'
                      : 'border-[#9a7b42]/20'
                "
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
                class="font-display text-[13.5px] font-bold leading-none"
                :class="singleMatchScoreColor(p.score?.finalScore)"
              >
                {{ formatSingleScore(p.score?.finalScore) }}
              </div>
              <span
                v-if="p.score?.isMvp"
                class="font-tech mt-0.5 bg-[#d8b46a] px-1 text-[12px] font-bold leading-[14px] text-[#0b0a09]"
              >
                MVP
              </span>
              <span
                v-else-if="p.score?.isSvp"
                class="font-tech mt-0.5 bg-[#c084fc] px-1 text-[12px] font-bold leading-[14px] text-[#0b0a09]"
              >
                SVP
              </span>
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- TAB 2: DETAILED COMPARISON TABLE (详尽表格: 21 Metrics × 10 Players) -->
    <div v-else-if="activeSubTab === 'table'" class="overflow-x-auto p-2.5 pb-3.5">
      <div class="overflow-hidden border border-[#9a7b42]/30 bg-[#13110f]">
        <table class="w-full border-collapse text-[12px]">
          <thead>
            <tr class="border-b border-[#9a7b42]/30 bg-[#191613]">
              <th class="w-32 px-2.5 py-2 text-left font-semibold text-[#a99e8e]">指标</th>
              <th
                v-for="p in match.participants"
                :key="p.puuid || p.championId + p.gameName"
                class="px-1.5 py-2 text-center"
                :class="p.puuid === activePuuid ? 'bg-[#241d13]' : ''"
              >
                <div class="flex flex-col items-center gap-1">
                  <img
                    v-if="matchesStore.championMeta(p.championId)?.iconUrl"
                    :src="matchesStore.championMeta(p.championId)!.iconUrl"
                    loading="lazy"
                    decoding="async"
                    class="h-6 w-6 border bg-[#191613] object-cover"
                    :class="p.teamId === 100 ? 'border-[#7aa2f7]/80' : 'border-[#d9778a]/80'"
                  />
                  <span
                    class="max-w-[70px] truncate text-[11px] font-medium"
                    :class="p.puuid === activePuuid ? 'font-bold text-[#f0d9a0]' : 'text-[#f5efe6]'"
                  >
                    {{ p.gameName }}
                  </span>
                </div>
              </th>
            </tr>
          </thead>
          <tbody class="divide-y divide-[#9a7b42]/15">
            <tr v-for="row in tableRows" :key="row.label" class="hover:bg-[#191613]/75">
              <td class="whitespace-nowrap px-2.5 py-1.5 text-[#a99e8e]">{{ row.label }}</td>
              <td
                v-for="(val, idx) in row.vals"
                :key="idx"
                class="font-tech px-1.5 py-1.5 text-center"
                :class="[
                  match.participants[idx]?.puuid === activePuuid ? 'bg-[#241d13]/70' : '',
                  row.highlight !== 'none' && val > 0 && val === row.bestV
                    ? 'font-bold text-[#f0d9a0]'
                    : 'text-[#f5efe6]/90',
                ]"
              >
                {{ row.fmt(val) }}
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </div>

    <!-- TAB 3: EVENTS TIMELINE (事件) -->
    <div v-else-if="activeSubTab === 'events'" class="p-3 pb-3.5">
      <div v-if="isTlLoading" class="flex items-center justify-center gap-2 py-8 text-[12.5px] text-[#a99e8e]">
        <RefreshCw class="h-4 w-4 animate-spin text-[#d8b46a]" />
        <span>正在加载本局事件时间线...</span>
      </div>
      <div v-else-if="tlError" class="flex flex-col items-center justify-center gap-2 py-6 text-center text-[12.5px] text-[#fda4af]">
        <span>{{ tlError }}</span>
        <button
          type="button"
          class="chamfer-sm inline-flex cursor-pointer items-center gap-1.5 whitespace-nowrap border border-[#d9778a]/55 bg-[#191613] px-3 py-1 text-[11.5px] font-semibold text-[#fda4af] transition-colors hover:bg-[#d9778a]/20"
          @click="retryTimeline"
        >
          <RefreshCw class="h-3 w-3" />
          重试
        </button>
      </div>
      <div v-else-if="timeline">
        <div class="mb-2.5 flex flex-wrap items-center justify-between gap-2">
          <div class="flex flex-wrap items-center gap-1">
            <button
              v-for="f in eventFilterOptions"
              :key="f.id"
              type="button"
              class="chamfer-sm cursor-pointer whitespace-nowrap border px-2.5 py-0.5 text-[11.5px] transition-colors duration-100"
              :class="
                eventFilter === f.id
                  ? 'border-[#d8b46a]/60 bg-[#241d13] font-semibold text-[#f0d9a0]'
                  : 'border-[#9a7b42]/25 bg-[#13110f] text-[#a99e8e] hover:border-[#9a7b42]/50 hover:text-[#f5efe6]'
              "
              @click="eventFilter = f.id"
            >
              {{ f.label }}
            </button>
          </div>
          <span class="font-tech whitespace-nowrap text-[11px] text-[#a99e8e]">
            来源：{{ timeline.source.toUpperCase() }} · 共 {{ filteredEvents.length }} 条
          </span>
        </div>
        <div class="max-h-[300px] divide-y divide-[#9a7b42]/15 overflow-y-auto border border-[#9a7b42]/30 bg-[#13110f]">
          <div v-if="filteredEvents.length === 0" class="py-8 text-center text-[12px] text-[#a99e8e]">
            当前筛选分类下暂无事件记录
          </div>
          <div
            v-for="(ev, idx) in filteredEvents"
            :key="idx"
            class="flex items-center gap-2.5 px-3 py-1.5 text-[12px] hover:bg-[#191613]/65"
          >
            <span class="font-tech w-11 shrink-0 text-[11.5px] text-[#a99e8e]">{{ fmtMinSec(ev.timestampMs) }}</span>
            <template v-if="ev.eventType === 'CHAMPION_KILL'">
              <img
                v-if="participantById(ev.killerId) && matchesStore.championMeta(participantById(ev.killerId)!.championId)?.iconUrl"
                :src="matchesStore.championMeta(participantById(ev.killerId)!.championId)!.iconUrl"
                loading="lazy"
                decoding="async"
                class="h-5 w-5 border border-[#9a7b42]/40 bg-[#191613] object-cover"
              />
              <span class="font-medium text-[#f5efe6]">
                {{ participantById(ev.killerId)?.gameName ?? "防御塔/小兵" }}
              </span>
              <span class="text-[#a99e8e]">击杀</span>
              <img
                v-if="participantById(ev.victimId) && matchesStore.championMeta(participantById(ev.victimId)!.championId)?.iconUrl"
                :src="matchesStore.championMeta(participantById(ev.victimId)!.championId)!.iconUrl"
                loading="lazy"
                decoding="async"
                class="h-5 w-5 border border-[#d9778a]/50 bg-[#191613] object-cover"
              />
              <span class="font-medium text-[#fda4af]">
                {{ participantById(ev.victimId)?.gameName ?? ("#" + ev.victimId) }}
              </span>
              <div v-if="ev.assistingIds.length > 0" class="ml-auto flex items-center gap-1">
                <span class="text-[11px] text-[#a99e8e]">助攻</span>
                <template v-for="aid in ev.assistingIds" :key="aid">
                  <img
                    v-if="participantById(aid) && matchesStore.championMeta(participantById(aid)!.championId)?.iconUrl"
                    :src="matchesStore.championMeta(participantById(aid)!.championId)!.iconUrl"
                    :title="participantById(aid)?.gameName"
                    loading="lazy"
                    decoding="async"
                    class="h-4.5 w-4.5 border border-[#9a7b42]/35 bg-[#191613] object-cover"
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
                class="h-5 w-5 border border-[#d8b46a]/45 bg-[#191613] object-cover"
              />
              <span class="font-medium text-[#f0d9a0]">{{ ev.detail || ev.eventType }}</span>
              <span v-if="participantById(ev.killerId)" class="text-[#a99e8e]">
                · {{ participantById(ev.killerId)?.gameName }}
              </span>
            </template>
          </div>
        </div>
      </div>
      <div v-else class="py-8 text-center text-[12px] text-[#a99e8e]">暂无本局事件时间线数据</div>
    </div>

    <!-- TAB 4: BUILDS (构建: 10 Players QWER Skill Order + Item Build Path) -->
    <div v-else-if="activeSubTab === 'builds'" class="p-3 pb-3.5">
      <div v-if="isTlLoading" class="flex items-center justify-center gap-2 py-8 text-[12.5px] text-[#a99e8e]">
        <RefreshCw class="h-4 w-4 animate-spin text-[#d8b46a]" />
        <span>正在加载技能加点与出装顺序...</span>
      </div>
      <div v-else-if="tlError" class="flex flex-col items-center justify-center gap-2 py-6 text-center text-[12.5px] text-[#fda4af]">
        <span>{{ tlError }}</span>
        <button
          type="button"
          class="chamfer-sm inline-flex cursor-pointer items-center gap-1.5 whitespace-nowrap border border-[#d9778a]/55 bg-[#191613] px-3 py-1 text-[11.5px] font-semibold text-[#fda4af] transition-colors hover:bg-[#d9778a]/20"
          @click="retryTimeline"
        >
          <RefreshCw class="h-3 w-3" />
          重试
        </button>
      </div>
      <div v-else-if="timeline && timeline.builds.length === 0" class="py-8 text-center text-[12px] text-[#a99e8e]">
        该对局暂无技能加点与出装时间线数据
      </div>
      <div v-else-if="timeline" class="flex max-h-[340px] flex-col gap-2 overflow-y-auto">
        <div
          v-for="b in timeline.builds"
          :key="b.participantId"
          class="border p-2.5"
          :class="
            participantById(b.participantId)?.puuid === activePuuid
              ? 'border-[#d8b46a]/60 bg-[#241d13]/70'
              : 'border-[#9a7b42]/25 bg-[#13110f]'
          "
        >
          <div class="mb-2 flex items-center gap-2">
            <img
              v-if="participantById(b.participantId) && matchesStore.championMeta(participantById(b.participantId)!.championId)?.iconUrl"
              :src="matchesStore.championMeta(participantById(b.participantId)!.championId)!.iconUrl"
              loading="lazy"
              decoding="async"
              class="h-6 w-6 border bg-[#191613] object-cover"
              :class="b.participantId <= 5 ? 'border-[#7aa2f7]/80' : 'border-[#d9778a]/80'"
            />
            <span
              class="text-[12px] font-semibold"
              :class="participantById(b.participantId)?.puuid === activePuuid ? 'text-[#f0d9a0]' : 'text-[#f5efe6]'"
            >
              {{ participantById(b.participantId)?.gameName ?? ("玩家 #" + b.participantId) }}
            </span>
          </div>
          <div v-if="b.skillOrder.length > 0" class="mb-2 flex flex-wrap items-center gap-1">
            <span class="mr-1 whitespace-nowrap text-[11px] text-[#a99e8e]">加点</span>
            <span
              v-for="(sk, idx) in b.skillOrder"
              :key="idx"
              class="font-tech inline-flex h-5 w-5 items-center justify-center border text-[11px] font-bold"
              :class="skillClass(sk.skillSlot)"
              :title="'Lv.' + (idx + 1) + ' ' + skillLetter(sk.skillSlot) + ' (' + fmtMinSec(sk.timestampMs) + ')'"
            >
              {{ skillLetter(sk.skillSlot) }}
            </span>
          </div>
          <div v-if="b.itemGroups.length > 0" class="flex flex-wrap items-center gap-1">
            <span class="mr-1 whitespace-nowrap text-[11px] text-[#a99e8e]">出装</span>
            <template v-for="(grp, gIdx) in b.itemGroups" :key="gIdx">
              <div class="inline-flex items-center gap-0.5 border border-[#9a7b42]/25 bg-[#191613] px-1.5 py-0.5">
                <span class="font-tech mr-1 text-[10.5px] text-[#a99e8e]">{{ fmtMinSec(grp.timestampMs) }}</span>
                <template v-for="(iid, iIdx) in grp.itemIds" :key="iIdx">
                  <img
                    v-if="matchesStore.itemMeta(iid)?.iconUrl"
                    :src="matchesStore.itemMeta(iid)!.iconUrl"
                    :title="matchesStore.itemMeta(iid)!.name"
                    loading="lazy"
                    decoding="async"
                    class="h-5 w-5 border border-[#9a7b42]/35 bg-[#13110f] object-cover"
                  />
                </template>
              </div>
              <ArrowRight v-if="gIdx < b.itemGroups.length - 1" class="h-3 w-3 text-[#d8b46a]/65" />
            </template>
          </div>
        </div>
      </div>
      <div v-else class="py-8 text-center text-[12px] text-[#a99e8e]">暂无技能加点与出装时间线数据</div>
    </div>

    <!-- TAB 5: TIMELINE GOLD-DIFF CHART (时间线) -->
    <div v-else class="p-3 pb-3.5">
      <div v-if="isTlLoading" class="flex items-center justify-center gap-2 py-8 text-[12.5px] text-[#a99e8e]">
        <RefreshCw class="h-4 w-4 animate-spin text-[#d8b46a]" />
        <span>正在加载经济差时间线...</span>
      </div>
      <div v-else-if="tlError" class="flex flex-col items-center justify-center gap-2 py-6 text-center text-[12.5px] text-[#fda4af]">
        <span>{{ tlError }}</span>
        <button
          type="button"
          class="chamfer-sm inline-flex cursor-pointer items-center gap-1.5 whitespace-nowrap border border-[#d9778a]/55 bg-[#191613] px-3 py-1 text-[11.5px] font-semibold text-[#fda4af] transition-colors hover:bg-[#d9778a]/20"
          @click="retryTimeline"
        >
          <RefreshCw class="h-3 w-3" />
          重试
        </button>
      </div>
      <div v-else-if="chartData" class="border border-[#9a7b42]/30 bg-[#13110f] p-3">
        <div class="mb-2 flex flex-wrap items-center justify-between gap-2 text-[12px]">
          <span class="font-semibold text-[#f5efe6]">蓝/红团队经济差走势（蓝方正值 · 红方负值）</span>
          <div class="font-tech flex flex-wrap items-center gap-3 text-[11.5px]">
            <span class="text-[#93c5fd]">蓝方最大领先 +{{ fmtK(chartData.maxBlue) }}</span>
            <span class="text-[#fda4af]">红方最大领先 +{{ fmtK(chartData.maxRed) }}</span>
            <span class="text-[#a99e8e]">
              终局 {{ fmtK(chartData.last.blueGold) }} vs {{ fmtK(chartData.last.redGold) }}
            </span>
          </div>
        </div>
        <svg :viewBox="'0 0 ' + chartData.W + ' ' + chartData.H" class="h-[180px] w-full">
          <defs>
            <linearGradient :id="goldGradId" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stop-color="#7aa2f7" stop-opacity="0.45" />
              <stop offset="50%" stop-color="#7aa2f7" stop-opacity="0.06" />
              <stop offset="50%" stop-color="#d9778a" stop-opacity="0.06" />
              <stop offset="100%" stop-color="#d9778a" stop-opacity="0.45" />
            </linearGradient>
          </defs>
          <line
            :x1="chartData.padX"
            :y1="chartData.midY"
            :x2="chartData.W - chartData.padX"
            :y2="chartData.midY"
            stroke="rgba(154,123,66,0.42)"
            stroke-dasharray="4 4"
          />
          <path :d="chartData.areaPath" :fill="'url(#' + goldGradId + ')'" />
          <path :d="chartData.linePath" fill="none" stroke="#f0d9a0" stroke-width="2" />
          <g v-for="(pt, idx) in chartData.pts" :key="idx">
            <circle :cx="pt.x" :cy="pt.y" r="2.6" :fill="pt.diff >= 0 ? '#7aa2f7' : '#d9778a'">
              <title>{{ pt.min }} 分钟：{{ pt.diff >= 0 ? "蓝方领先 +" : "红方领先 +" }}{{ fmtNum(Math.abs(pt.diff)) }}</title>
            </circle>
            <text
              v-if="idx === 0 || idx === chartData.pts.length - 1 || idx % Math.max(1, Math.floor(chartData.pts.length / 6)) === 0"
              :x="pt.x"
              :y="chartData.H - 2"
              text-anchor="middle"
              fill="#a99e8e"
              font-size="10"
            >
              {{ pt.min }}m
            </text>
          </g>
        </svg>
      </div>
      <div v-else class="py-6 text-center text-[12px] text-[#a99e8e]">暂无时间线帧数据</div>
    </div>
  </div>
</template>
