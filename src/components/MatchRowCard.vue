<script setup lang="ts">
import { computed } from "vue";
import { useMatchesStore } from "@/stores/matches";
import { computeSingleMatchPills } from "@/lib/matchTags";
import {
  augmentBorderClass,
  augmentTooltip,
  formatSingleScore,
  isKiwiQueue,
  singleMatchScoreColor,
} from "@/lib/scoreTheme";
import MatchDetailPanel from "@/components/MatchDetailPanel.vue";
import type { ScoredMatchItem, ScoredParticipant } from "@/types/ipc";
import { Sparkles, ChevronDown } from "lucide-vue-next";

const props = defineProps<{
  match: ScoredMatchItem;
  activePuuid: string;
  expanded: boolean;
}>();

const emit = defineEmits<{
  (e: "toggle", gameId: number): void;
}>();

const matchesStore = useMatchesStore();

const isKiwi = computed(() => isKiwiQueue(props.match.queueId));
const blueTeam = computed<ScoredParticipant[]>(() => props.match.participants.filter((p) => p.teamId === 100));
const redTeam = computed<ScoredParticipant[]>(() => props.match.participants.filter((p) => p.teamId === 200));
const pills = computed(() => computeSingleMatchPills(props.match, props.match.me, 5));

const myDamageSharePct = computed(() => {
  const team = props.match.me.teamId === 100 ? blueTeam.value : redTeam.value;
  const total = Math.max(1, team.reduce((s, p) => s + p.damageToChampions, 0));
  return Math.round((props.match.me.damageToChampions / total) * 100);
});

const myKpPct = computed(() => {
  const team = props.match.me.teamId === 100 ? blueTeam.value : redTeam.value;
  const tk = Math.max(1, team.reduce((s, p) => s + p.kills, 0));
  return Math.round(((props.match.me.kills + props.match.me.assists) / tk) * 100);
});

const myKdaRatio = computed(() =>
  ((props.match.me.kills + props.match.me.assists) / Math.max(1, props.match.me.deaths)).toFixed(2)
);

const durationText = computed(() => {
  const m = Math.floor(props.match.gameDurationSec / 60);
  const s = props.match.gameDurationSec % 60;
  return String(m).padStart(2, "0") + ":" + String(s).padStart(2, "0");
});

const relTimeText = computed(() => {
  const diffSec = Math.max(0, Math.floor((Date.now() - props.match.gameCreationMs) / 1000));
  if (diffSec < 60) return "刚刚";
  if (diffSec < 3600) return Math.floor(diffSec / 60) + "分钟前";
  if (diffSec < 86400) return Math.floor(diffSec / 3600) + "小时前";
  const days = Math.floor(diffSec / 86400);
  if (days < 30) return days + "天前";
  const d = new Date(props.match.gameCreationMs);
  return d.getMonth() + 1 + "/" + d.getDate();
});

const queueText = computed(() => {
  const q = props.match.queueId;
  if (q === 2400 || q === 3270) return "海克斯大乱斗";
  if (q === 450) return "极地大乱斗";
  if (q === 420) return "单双排位";
  if (q === 440) return "灵活排位";
  return props.match.gameMode || "队列 " + q;
});

function augBorder(augId: number): string {
  return augmentBorderClass(matchesStore.augmentMeta(augId));
}

function augTitle(augId: number): string {
  return augmentTooltip(augId, matchesStore.augmentMeta(augId));
}

function insightChipCls(tone: string): string {
  switch (tone) {
    case "danger":
      return "border-[#fb7185]/50 bg-[#4c1020]/80 text-[#fda4af]";
    case "warn":
      return "border-[#f5c97a]/45 bg-[#453112]/80 text-[#fde68a]";
    case "positive":
      return "border-[#34d399]/45 bg-[#0b3d2e]/80 text-[#6ee7b7]";
    default:
      return "border-[#c084fc]/45 bg-[#3b1a5c]/75 text-[#e9d5ff]";
  }
}

function openPlayer(p: ScoredParticipant) {
  if (!p.puuid) return;
  matchesStore.openPlayerTab(p);
}
</script>

<template>
  <div
    class="@container overflow-hidden rounded-[9px] border"
    :class="match.isRemake ? 'match-card-remake' : match.me.win ? 'match-card-win' : 'match-card-loss'"
  >
    <!-- Collapsed Akari-Style Row: Hero | Spells·Augments·KDA·Damage / Items·Pills | 10-Player Roster | Score | Chevron -->
    <div
      class="flex cursor-pointer items-center gap-2.5 px-3 py-2 hover:bg-white/[0.025]"
      @click="emit('toggle', match.gameId)"
    >
      <!-- Left: Champ + Outcome + Mode/Time -->
      <div class="flex w-[142px] shrink-0 flex-col justify-between gap-1">
        <div class="flex items-center gap-2">
          <div class="relative h-11 w-11 shrink-0">
            <img
              v-if="matchesStore.championMeta(match.me.championId)?.iconUrl"
              :src="matchesStore.championMeta(match.me.championId)!.iconUrl"
              :alt="matchesStore.championMeta(match.me.championId)!.name"
              loading="lazy"
              decoding="async"
              class="h-11 w-11 rounded-lg border-2 object-cover"
              :class="match.isRemake ? 'border-white/50' : match.me.win ? 'border-[#60a5fa]/85' : 'border-[#fb7185]/85'"
            />
            <span class="num absolute -bottom-1 -right-1 rounded bg-black/90 px-1 text-[10px] font-semibold leading-tight text-white ring-1 ring-white/15">
              {{ match.me.champLevel }}
            </span>
          </div>
          <div class="min-w-0">
            <div
              class="text-[13.5px] font-bold leading-tight"
              :class="match.isRemake ? 'text-white/70' : match.me.win ? 'text-[#60a5fa]' : 'text-[#fb7185]'"
            >
              {{ match.isRemake ? "重开" : match.me.win ? "胜利" : "失败" }}
            </div>
            <div class="mt-0.5 truncate text-[12px] font-medium text-white/90">
              {{ matchesStore.championMeta(match.me.championId)?.name ?? ("#" + match.me.championId) }}
            </div>
          </div>
        </div>
        <div class="num truncate text-[11px] text-white/60">
          {{ queueText }} · {{ durationText }} · {{ relTimeText }}
        </div>
      </div>

      <!-- Middle-Left: Top (Spells + Fixed 4-Slot Augments + KDA + Damage) / Bottom (Items + Akari Match Pills) -->
      <div class="flex min-w-0 flex-1 flex-col gap-2">
        <div class="flex items-center gap-2.5">
          <!-- 2 Stacked Summoner Spells (Fixed 20px width) -->
          <div class="flex w-[20px] shrink-0 flex-col gap-0.5">
            <img
              v-if="matchesStore.summonerSpellIconUrl(match.me.spell1Id)"
              :src="matchesStore.summonerSpellIconUrl(match.me.spell1Id)!"
              loading="lazy"
              decoding="async"
              class="h-[19px] w-[19px] rounded-[4px] border border-white/15 object-cover"
            />
            <div v-else class="h-[19px] w-[19px] rounded-[4px] border border-white/10 bg-black/30" />
            <img
              v-if="matchesStore.summonerSpellIconUrl(match.me.spell2Id)"
              :src="matchesStore.summonerSpellIconUrl(match.me.spell2Id)!"
              loading="lazy"
              decoding="async"
              class="h-[19px] w-[19px] rounded-[4px] border border-white/15 object-cover"
            />
            <div v-else class="h-[19px] w-[19px] rounded-[4px] border border-white/10 bg-black/30" />
          </div>

          <!-- KIWI Augments (Fixed 4-slot 104px grid for vertical alignment across all cards!) -->
          <div v-if="isKiwi" class="grid w-[104px] shrink-0 grid-cols-4 gap-1">
            <template v-for="slot in 4" :key="slot">
              <div
                v-if="match.me.augments[slot - 1]"
                class="grid h-6 w-6 place-items-center overflow-hidden rounded border p-0.5"
                :class="augBorder(match.me.augments[slot - 1])"
                :title="augTitle(match.me.augments[slot - 1])"
              >
                <img
                  v-if="matchesStore.augmentMeta(match.me.augments[slot - 1])?.iconUrl"
                  :src="matchesStore.augmentMeta(match.me.augments[slot - 1])!.iconUrl"
                  loading="lazy"
                  decoding="async"
                  class="h-full w-full object-contain"
                />
                <Sparkles v-else class="h-3 w-3 text-[#d8b4fe]" />
              </div>
              <div v-else class="h-6 w-6 rounded border border-white/[0.06] bg-black/20" />
            </template>
          </div>

          <!-- KDA + KP -->
          <div class="num w-[88px] shrink-0 text-center leading-tight">
            <div class="text-[13.5px] font-bold text-white">
              {{ match.me.kills }} / <span class="text-[#fb7185]">{{ match.me.deaths }}</span> / {{ match.me.assists }}
            </div>
            <div class="mt-0.5 text-[11.5px] text-white/65">
              {{ myKdaRatio }} ({{ myKpPct }}%)
            </div>
          </div>

          <!-- Damage Share + Total -->
          <div class="num w-[90px] shrink-0 text-center leading-tight">
            <div class="text-[13.5px] font-bold text-white">{{ myDamageSharePct }}%</div>
            <div class="mt-0.5 text-[11.5px] text-white/65">
              {{ Math.round(match.me.damageToChampions).toLocaleString() }} 伤害
            </div>
          </div>
        </div>

        <!-- Bottom Half: 6 Items + Trinket + Akari Highlight Pills -->
        <div class="flex flex-wrap items-center gap-1.5">
          <div class="flex shrink-0 items-center gap-0.5">
            <div
              v-for="(itemId, idx) in match.me.items.slice(0, 7)"
              :key="idx"
              class="h-6 w-6 overflow-hidden border border-white/10 bg-black/45"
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
          <div class="flex flex-wrap items-center gap-1">
            <span
              v-for="pill in pills"
              :key="pill.key"
              class="cursor-help rounded px-1.5 py-0.5 text-[11px] font-semibold leading-none"
              :class="pill.cls"
              :title="pill.title"
            >
              {{ pill.label }}
            </span>
          </div>
        </div>
      </div>

      <!-- Between Damage and Score: Akari 2-Column Compact 5v5 Roster (click name to open player search) -->
      <div
        class="hidden w-[212px] shrink-0 grid-cols-2 gap-x-2 border-x border-white/[0.08] px-2.5 @[720px]:grid @[880px]:w-[240px]"
        @click.stop
      >
        <div
          v-for="(team, tIdx) in [blueTeam, redTeam]"
          :key="tIdx"
          class="flex min-w-0 flex-col gap-[2px]"
        >
          <button
            v-for="p in team.slice(0, 5)"
            :key="p.puuid || `${tIdx}-${p.championId}-${p.gameName}`"
            type="button"
            :disabled="!p.puuid"
            class="group flex min-w-0 items-center gap-1 text-left text-[11px] leading-[1.3] transition-colors disabled:cursor-default"
            :class="[
              p.puuid ? 'cursor-pointer hover:text-[#7dd3fc]' : '',
              p.puuid === activePuuid ? 'font-bold text-white' : 'text-white/68',
            ]"
            :title="
              (p.gameName || '未知') +
              (p.tagLine ? '#' + p.tagLine : '') +
              (matchesStore.championMeta(p.championId)?.name ? ' · ' + matchesStore.championMeta(p.championId)!.name : '') +
              (p.puuid ? '（点击查战绩）' : '')
            "
            @click="openPlayer(p)"
          >
            <img
              v-if="matchesStore.championMeta(p.championId)?.iconUrl"
              :src="matchesStore.championMeta(p.championId)!.iconUrl"
              loading="lazy"
              decoding="async"
              class="h-4 w-4 shrink-0 rounded-[3px] object-cover"
              :class="
                p.puuid === activePuuid
                  ? 'ring-1 ring-[#5eead4]'
                  : tIdx === 0
                    ? 'ring-1 ring-[#60a5fa]/35'
                    : 'ring-1 ring-[#fb7185]/35'
              "
            />
            <span class="truncate group-hover:underline">{{ p.gameName || "未知" }}</span>
          </button>
        </div>
      </div>

      <!-- Right of 10-Player Roster: OP.GG 10-Point Single-Match Score -->
      <div
        class="num w-[84px] shrink-0 text-right leading-tight"
        :title="
          match.me.score
            ? '单局评分 ' + formatSingleScore(match.me.score.finalScore) + '（纯表现 ' + match.me.score.performanceScore.toFixed(2) + ' · 评级 ' + match.me.score.matchGrade + '）'
            : '重开局不计分'
        "
      >
        <div
          class="text-[14.5px] font-bold"
          :class="singleMatchScoreColor(match.me.score?.finalScore)"
        >
          {{ formatSingleScore(match.me.score?.finalScore) }}
        </div>
        <div class="mt-0.5 text-[11.5px] text-white/65">
          {{ match.me.score ? match.me.score.matchGrade + " · " + match.me.score.dominantRole : "不计分" }}
        </div>
      </div>

      <ChevronDown
        class="h-4 w-4 shrink-0 text-white/50 transition-transform duration-150"
        :class="expanded ? 'rotate-180 text-white' : ''"
      />
    </div>

    <!-- Compact Deterministic 10-Second Post-Game Insight Strip (up to 2 hard facts, zero extra latency) -->
    <div
      v-if="match.insights && match.insights.length > 0"
      class="flex flex-wrap items-center gap-1.5 border-t border-white/[0.06] bg-black/25 px-3 py-1.5 text-[11px]"
    >
      <span class="shrink-0 font-bold text-white/50">10秒复盘</span>
      <span
        v-for="(ins, idx) in match.insights.slice(0, expanded ? 3 : 2)"
        :key="idx"
        class="num rounded border px-1.5 py-[1.5px] font-semibold leading-tight"
        :class="insightChipCls(ins.tone)"
      >
        {{ ins.text }}
      </span>
    </div>

    <!-- Expanded Akari 5-Tab Detail Panel -->
    <MatchDetailPanel
      v-if="expanded"
      :match="match"
      :active-puuid="activePuuid"
    />
  </div>
</template>
