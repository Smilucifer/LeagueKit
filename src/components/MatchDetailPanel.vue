<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { useMatchesStore, type DetailSubTab } from "@/stores/matches";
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

const activeSubTab = computed<DetailSubTab>({
  get: () => matchesStore.currentUiState.expandedSubTab,
  set: (v) => matchesStore.setExpandedSubTab(v),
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

const isKiwi = computed(() => props.match.queueId === 2400 || props.match.queueId === 3270);
const durMins = computed(() => Math.max(1, props.match.gameDurationSec / 60));

const maxDmg = computed(() => Math.max(1, ...props.match.participants.map((p) => p.damageToChampions)));
const maxTaken = computed(() => Math.max(1, ...props.match.participants.map((p) => p.damageTaken)));

function teamPlayers(teamId: number): ScoredParticipant[] {
  return props.match.participants.filter((p) => p.teamId === teamId);
}

function teamStats(teamId: number) {
  const ps = teamPlayers(teamId);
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
  const tk = Math.max(1, teamPlayers(p.teamId).reduce((s, x) => s + x.kills, 0));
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

// Detailed comparison table metrics (Akari-style 10-column matrix)
const tableRows = computed(() => {
  const ps = props.match.participants;
  const makeRow = (label: string, fn: (p: ScoredParticipant) => number, fmt: (v: number) => string) => {
    const vals = ps.map(fn);
    const maxV = Math.max(...vals);
    return { label, vals, maxV, fmt };
  };
  return [
    makeRow("NGA Score", (p) => p.score?.finalScore ?? 0, (v) => (v > 0 ? v.toFixed(1) : "—")),
    makeRow("击杀", (p) => p.kills, (v) => String(v)),
    makeRow("阵亡", (p) => p.deaths, (v) => String(v)),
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

// SVG Gold Difference Chart geometry
const chartData = computed(() => {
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
    <!-- Akari-style Compact 5-Tab Bar -->
    <div class="flex items-center justify-between border-b border-white/[0.07] bg-[#18181d] px-3 py-1.5">
      <div class="flex items-center gap-1">
        <button
          v-for="tab in subTabs"
          :key="tab.id"
          type="button"
          class="cursor-pointer rounded-md px-3 py-1 text-[11.5px] font-medium transition-colors"
          :class="
            activeSubTab === tab.id
              ? 'bg-white/[0.12] text-white font-semibold'
              : 'text-[#a1a1aa] hover:bg-white/[0.05] hover:text-white'
          "
          @click="activeSubTab = tab.id"
        >
          {{ tab.label }}
        </button>
      </div>
      <div class="num text-[10px] text-[#71717a]">
        Game #{{ match.gameId }} · 点击玩家名新开标签查询
      </div>
    </div>

    <!-- TAB 1: OVERVIEW (Ultra-Compact Akari 5v5 Rows) -->
    <div v-if="activeSubTab === 'overview'" class="flex flex-col gap-2 p-2.5">
      <div
        v-for="teamId in [100, 200]"
        :key="teamId"
        class="overflow-hidden rounded-lg border border-white/[0.06] bg-[#19191e]"
      >
        <!-- Team Banner -->
        <div
          class="flex items-center justify-between px-3 py-1 text-[11px]"
          :class="teamId === 100 ? 'bg-[#1d4ed8]/18' : 'bg-[#be123c]/18'"
        >
          <div class="flex items-center gap-2.5">
            <span class="font-semibold" :class="teamId === 100 ? 'text-[#93c5fd]' : 'text-[#fda4af]'">
              {{ match.isRemake ? "重开" : teamStats(teamId).win ? "胜利" : "失败" }}
              {{ teamId === 100 ? "蓝队" : "红队" }}
            </span>
            <span class="num text-[#d4d4d8]">
              {{ teamStats(teamId).kills }}/{{ teamStats(teamId).deaths }}/{{ teamStats(teamId).assists }}
            </span>
            <span class="num text-[#a1a1aa]">{{ fmtK(teamStats(teamId).gold) }}</span>
          </div>
          <div class="text-[10px] text-[#71717a]">伤害 / 承伤 · 经济 · 装备 · NGA</div>
        </div>

        <!-- Compact 5 Player Rows (Single-line ~38px height, zero bloat) -->
        <div class="divide-y divide-white/[0.04]">
          <div
            v-for="p in teamPlayers(teamId)"
            :key="p.puuid || p.championId + p.gameName"
            class="grid grid-cols-[minmax(152px,1.25fr)_78px_auto_136px_70px_162px_40px] items-center gap-2 px-2.5 py-1.5 text-[11px] transition-colors hover:bg-white/[0.025]"
            :class="p.puuid === activePuuid ? 'bg-[#3b82f6]/[0.11]' : ''"
          >
            <!-- Champ + Spells + Name -->
            <div class="flex min-w-0 items-center gap-1.5">
              <div class="relative h-7 w-7 shrink-0">
                <img
                  v-if="matchesStore.championMeta(p.championId)?.iconUrl"
                  :src="matchesStore.championMeta(p.championId)!.iconUrl"
                  class="h-7 w-7 rounded-full border border-white/15 object-cover"
                />
                <span class="num absolute -bottom-0.5 -right-0.5 rounded bg-black/85 px-1 text-[8.5px] leading-tight text-[#e4e4e7]">
                  {{ p.champLevel }}
                </span>
              </div>
              <div class="flex shrink-0 flex-col gap-0.5">
                <img
                  v-if="matchesStore.summonerSpellIconUrl(p.spell1Id)"
                  :src="matchesStore.summonerSpellIconUrl(p.spell1Id)!"
                  class="h-3.5 w-3.5 rounded-[3px] object-cover"
                />
                <img
                  v-if="matchesStore.summonerSpellIconUrl(p.spell2Id)"
                  :src="matchesStore.summonerSpellIconUrl(p.spell2Id)!"
                  class="h-3.5 w-3.5 rounded-[3px] object-cover"
                />
              </div>
              <button
                type="button"
                class="min-w-0 flex-1 cursor-pointer truncate text-left text-[11.5px] hover:text-[#7dd3fc] hover:underline"
                :class="p.puuid === activePuuid ? 'font-bold text-white' : 'font-medium text-[#d4d4d8]'"
                :title="p.gameName + (p.tagLine ? '#' + p.tagLine : '')"
                @click="matchesStore.openPlayerTab(p)"
              >
                {{ p.gameName || "未知玩家" }}
                <span v-if="p.tagLine" class="text-[10px] font-normal text-[#71717a]">#{{ p.tagLine }}</span>
              </button>
            </div>

            <!-- KDA + KP -->
            <div class="num text-center leading-tight">
              <div class="text-[11px] font-semibold text-[#f4f4f6]">
                {{ p.kills }}/{{ p.deaths }}/{{ p.assists }}
                <span class="text-[9.5px] font-normal text-[#a1a1aa]">({{ kpPct(p) }}%)</span>
              </div>
              <div class="text-[9.5px] text-[#71717a]">{{ kdaRatio(p) }} KDA</div>
            </div>

            <!-- KIWI Compact Square Augment Icons (Tooltip only -> zero vertical bloat!) -->
            <div v-if="isKiwi" class="flex items-center gap-0.5">
              <div
                v-for="augId in p.augments.slice(0, 4)"
                :key="augId"
                class="grid h-5.5 w-5.5 place-items-center overflow-hidden rounded border p-0.5"
                :class="augBorder(augId)"
                :title="augTitle(augId)"
              >
                <img
                  v-if="matchesStore.augmentMeta(augId)?.iconUrl"
                  :src="matchesStore.augmentMeta(augId)!.iconUrl"
                  class="h-full w-full object-contain"
                />
                <Sparkles v-else class="h-2.5 w-2.5 text-[#d8b4fe]" />
              </div>
            </div>
            <div v-else class="w-1" />

            <!-- Akari Side-by-Side Compact Damage Dealt & Taken Bars -->
            <div class="grid grid-cols-2 gap-1.5">
              <div class="flex flex-col gap-0.5" :title="'对英雄伤害：' + fmtNum(p.damageToChampions)">
                <div class="num text-center text-[10px] text-[#e4e4e7]">{{ fmtNum(p.damageToChampions) }}</div>
                <div class="h-1.5 w-full overflow-hidden rounded-full bg-white/[0.08]">
                  <div
                    class="h-full rounded-full bg-gradient-to-r from-[#fb923c] to-[#ef4444]"
                    :style="{ width: Math.max(4, Math.round((p.damageToChampions / maxDmg) * 100)) + '%' }"
                  />
                </div>
              </div>
              <div class="flex flex-col gap-0.5" :title="'承受伤害：' + fmtNum(p.damageTaken)">
                <div class="num text-center text-[10px] text-[#a1a1aa]">{{ fmtNum(p.damageTaken) }}</div>
                <div class="h-1.5 w-full overflow-hidden rounded-full bg-white/[0.08]">
                  <div
                    class="h-full rounded-full bg-gradient-to-r from-[#38bdf8] to-[#6366f1]"
                    :style="{ width: Math.max(4, Math.round((p.damageTaken / maxTaken) * 100)) + '%' }"
                  />
                </div>
              </div>
            </div>

            <!-- Gold + Gold/min -->
            <div class="num text-right leading-tight">
              <div class="text-[11px] font-medium text-[#f4f4f6]">{{ fmtK(p.goldEarned) }}</div>
              <div class="text-[9.5px] text-[#71717a]">{{ (p.goldEarned / durMins).toFixed(0) }}/分</div>
            </div>

            <!-- 6 Items + Trinket Inline -->
            <div class="flex items-center gap-0.5">
              <div
                v-for="(itemId, idx) in p.items.slice(0, 7)"
                :key="idx"
                class="h-5.5 w-5.5 overflow-hidden border border-white/10 bg-black/45"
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

            <!-- NGA Single Score -->
            <div
              class="num text-right text-[11.5px] font-bold"
              :class="
                !p.score
                  ? 'text-[#71717a]'
                  : p.score.finalScore >= 79
                    ? 'text-[#f5c97a]'
                    : p.score.finalScore >= 64
                      ? 'text-[#5eead4]'
                      : 'text-[#fb7185]'
              "
            >
              {{ p.score ? p.score.finalScore.toFixed(0) : "—" }}
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- TAB 2: DETAILED COMPARISON TABLE (详尽表格) -->
    <div v-else-if="activeSubTab === 'table'" class="overflow-x-auto p-2.5">
      <table class="w-full border-collapse text-[11px]">
        <thead>
          <tr class="border-b border-white/[0.08] bg-[#1a1a20]">
            <th class="w-28 px-2.5 py-2 text-left font-medium text-[#a1a1aa]">指标</th>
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
                  class="h-6 w-6 rounded-full border object-cover"
                  :class="p.teamId === 100 ? 'border-[#3b82f6]/70' : 'border-[#f43f5e]/70'"
                />
                <span class="max-w-[64px] truncate text-[10px] font-medium text-[#d4d4d8]">
                  {{ p.gameName }}
                </span>
              </div>
            </th>
          </tr>
        </thead>
        <tbody class="divide-y divide-white/[0.04]">
          <tr v-for="row in tableRows" :key="row.label" class="hover:bg-white/[0.02]">
            <td class="px-2.5 py-1.5 text-[#a1a1aa]">{{ row.label }}</td>
            <td
              v-for="(val, idx) in row.vals"
              :key="idx"
              class="num px-1.5 py-1.5 text-center"
              :class="[
                match.participants[idx]?.puuid === activePuuid ? 'bg-[#3b82f6]/[0.08]' : '',
                val > 0 && val === row.maxV ? 'font-bold text-[#fcd34d]' : 'text-[#d4d4d8]',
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
      <div v-if="isTlLoading" class="flex items-center justify-center gap-2 py-8 text-[12px] text-[#a1a1aa]">
        <RefreshCw class="h-4 w-4 animate-spin text-[#5eead4]" />
        <span>正在加载本局事件时间线...</span>
      </div>
      <div v-else-if="tlError" class="py-6 text-center text-[12px] text-[#fb7185]">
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
              class="cursor-pointer rounded-md border px-2 py-0.5 text-[10.5px] transition-colors"
              :class="
                eventFilter === f.id
                  ? 'border-white/20 bg-white/[0.12] text-white'
                  : 'border-white/[0.06] bg-white/[0.02] text-[#a1a1aa] hover:text-white'
              "
              @click="eventFilter = f.id as any"
            >
              {{ f.label }}
            </button>
          </div>
          <span class="num text-[10px] text-[#71717a]">
            来源：{{ timeline.source.toUpperCase() }} · 共 {{ filteredEvents.length }} 条
          </span>
        </div>
        <div class="max-h-[300px] divide-y divide-white/[0.04] overflow-y-auto rounded-lg border border-white/[0.06] bg-[#18181d]">
          <div
            v-for="(ev, idx) in filteredEvents"
            :key="idx"
            class="flex items-center gap-2.5 px-3 py-1.5 text-[11px]"
          >
            <span class="num w-11 shrink-0 text-[10.5px] text-[#71717a]">{{ fmtMinSec(ev.timestampMs) }}</span>
            <template v-if="ev.eventType === 'CHAMPION_KILL'">
              <img
                v-if="participantById(ev.killerId) && matchesStore.championMeta(participantById(ev.killerId)!.championId)?.iconUrl"
                :src="matchesStore.championMeta(participantById(ev.killerId)!.championId)!.iconUrl"
                class="h-5 w-5 rounded object-cover"
              />
              <span class="font-medium text-[#e4e4e7]">
                {{ participantById(ev.killerId)?.gameName ?? "防御塔/小兵" }}
              </span>
              <span class="text-[#71717a]">击杀</span>
              <img
                v-if="participantById(ev.victimId) && matchesStore.championMeta(participantById(ev.victimId)!.championId)?.iconUrl"
                :src="matchesStore.championMeta(participantById(ev.victimId)!.championId)!.iconUrl"
                class="h-5 w-5 rounded object-cover"
              />
              <span class="font-medium text-[#fda4af]">
                {{ participantById(ev.victimId)?.gameName ?? ("#" + ev.victimId) }}
              </span>
              <div v-if="ev.assistingIds.length > 0" class="ml-auto flex items-center gap-1">
                <span class="text-[10px] text-[#71717a]">助攻</span>
                <template v-for="aid in ev.assistingIds" :key="aid">
                  <img
                    v-if="participantById(aid) && matchesStore.championMeta(participantById(aid)!.championId)?.iconUrl"
                    :src="matchesStore.championMeta(participantById(aid)!.championId)!.iconUrl"
                    :title="participantById(aid)?.gameName"
                    class="h-4 w-4 rounded object-cover"
                  />
                </template>
              </div>
            </template>
            <template v-else>
              <img
                v-if="participantById(ev.killerId) && matchesStore.championMeta(participantById(ev.killerId)!.championId)?.iconUrl"
                :src="matchesStore.championMeta(participantById(ev.killerId)!.championId)!.iconUrl"
                class="h-5 w-5 rounded object-cover"
              />
              <span class="font-medium text-[#fcd34d]">{{ ev.detail || ev.eventType }}</span>
              <span v-if="participantById(ev.killerId)" class="text-[#a1a1aa]">
                · {{ participantById(ev.killerId)?.gameName }}
              </span>
            </template>
          </div>
        </div>
      </div>
    </div>

    <!-- TAB 4: BUILDS (技能加点 & 出装顺序) -->
    <div v-else-if="activeSubTab === 'builds'" class="p-3">
      <div v-if="isTlLoading" class="flex items-center justify-center gap-2 py-8 text-[12px] text-[#a1a1aa]">
        <RefreshCw class="h-4 w-4 animate-spin text-[#5eead4]" />
        <span>正在加载技能加点与出装顺序...</span>
      </div>
      <div v-else-if="tlError" class="py-6 text-center text-[12px] text-[#fb7185]">{{ tlError }}</div>
      <div v-else-if="timeline" class="flex max-h-[340px] flex-col gap-2 overflow-y-auto">
        <div
          v-for="b in timeline.builds"
          :key="b.participantId"
          class="rounded-lg border border-white/[0.06] bg-[#18181d] p-2.5"
          :class="participantById(b.participantId)?.puuid === activePuuid ? 'border-[#3b82f6]/40 bg-[#3b82f6]/[0.07]' : ''"
        >
          <div class="mb-2 flex items-center gap-2">
            <img
              v-if="participantById(b.participantId) && matchesStore.championMeta(participantById(b.participantId)!.championId)?.iconUrl"
              :src="matchesStore.championMeta(participantById(b.participantId)!.championId)!.iconUrl"
              class="h-6 w-6 rounded-full border object-cover"
              :class="b.participantId <= 5 ? 'border-[#3b82f6]/70' : 'border-[#f43f5e]/70'"
            />
            <span class="text-[11.5px] font-semibold text-white">
              {{ participantById(b.participantId)?.gameName ?? ("玩家 #" + b.participantId) }}
            </span>
          </div>
          <!-- Skill Order -->
          <div v-if="b.skillOrder.length > 0" class="mb-2 flex flex-wrap items-center gap-1">
            <span class="mr-1 text-[10px] text-[#71717a]">加点</span>
            <span
              v-for="(sk, idx) in b.skillOrder"
              :key="idx"
              class="num inline-flex h-5 w-5 items-center justify-center rounded border text-[10px] font-bold"
              :class="skillClass(sk.skillSlot)"
              :title="'Lv.' + (idx + 1) + ' ' + skillLetter(sk.skillSlot) + ' (' + fmtMinSec(sk.timestampMs) + ')'"
            >
              {{ skillLetter(sk.skillSlot) }}
            </span>
          </div>
          <!-- Item Purchase Groups -->
          <div v-if="b.itemGroups.length > 0" class="flex flex-wrap items-center gap-1">
            <span class="mr-1 text-[10px] text-[#71717a]">出装</span>
            <template v-for="(grp, gIdx) in b.itemGroups" :key="gIdx">
              <div class="inline-flex items-center gap-0.5 rounded bg-black/35 px-1 py-0.5">
                <span class="num mr-0.5 text-[9px] text-[#71717a]">{{ fmtMinSec(grp.timestampMs) }}</span>
                <template v-for="(iid, iIdx) in grp.itemIds" :key="iIdx">
                  <img
                    v-if="matchesStore.itemMeta(iid)?.iconUrl"
                    :src="matchesStore.itemMeta(iid)!.iconUrl"
                    :title="matchesStore.itemMeta(iid)!.name"
                    class="h-4.5 w-4.5 rounded-[3px] object-cover"
                  />
                </template>
              </div>
              <ArrowRight v-if="gIdx < b.itemGroups.length - 1" class="h-3 w-3 text-[#52525b]" />
            </template>
          </div>
        </div>
      </div>
    </div>

    <!-- TAB 5: TIMELINE GOLD-DIFF CHART (时间线) -->
    <div v-else class="p-3">
      <div v-if="isTlLoading" class="flex items-center justify-center gap-2 py-8 text-[12px] text-[#a1a1aa]">
        <RefreshCw class="h-4 w-4 animate-spin text-[#5eead4]" />
        <span>正在加载经济差时间线...</span>
      </div>
      <div v-else-if="tlError" class="py-6 text-center text-[12px] text-[#fb7185]">{{ tlError }}</div>
      <div v-else-if="chartData" class="rounded-lg border border-white/[0.06] bg-[#18181d] p-3">
        <div class="mb-2 flex flex-wrap items-center justify-between gap-2 text-[11px]">
          <span class="font-semibold text-white">蓝/红团队经济差走势（蓝方正值 · 红方负值）</span>
          <div class="num flex items-center gap-3 text-[10.5px]">
            <span class="text-[#93c5fd]">蓝方最大领先 +{{ fmtK(chartData.maxBlue) }}</span>
            <span class="text-[#fda4af]">红方最大领先 +{{ fmtK(chartData.maxRed) }}</span>
            <span class="text-[#a1a1aa]">终局 {{ fmtK(chartData.last.blueGold) }} vs {{ fmtK(chartData.last.redGold) }}</span>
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
          <path :d="chartData.linePath" fill="none" stroke="#e4e4e7" stroke-width="2" />
          <g v-for="(pt, idx) in chartData.pts" :key="idx">
            <circle :cx="pt.x" :cy="pt.y" r="2.6" :fill="pt.diff >= 0 ? '#60a5fa' : '#fb7185'">
              <title>{{ pt.min }} 分钟：{{ pt.diff >= 0 ? "蓝方领先 +" : "红方领先 +" }}{{ fmtNum(Math.abs(pt.diff)) }}</title>
            </circle>
            <text
              v-if="idx === 0 || idx === chartData.pts.length - 1 || idx % Math.max(1, Math.floor(chartData.pts.length / 6)) === 0"
              :x="pt.x"
              :y="chartData.H - 2"
              text-anchor="middle"
              fill="#71717a"
              font-size="9.5"
            >
              {{ pt.min }}m
            </text>
          </g>
        </svg>
      </div>
      <div v-else class="py-6 text-center text-[12px] text-[#71717a]">暂无时间线帧数据</div>
    </div>
  </div>
</template>
