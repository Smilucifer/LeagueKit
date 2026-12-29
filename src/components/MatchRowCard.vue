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
const blueTeam = computed<ScoredParticipant[]>(() =>
  props.match.participants.filter((p) => p.teamId === 100)
);
const redTeam = computed<ScoredParticipant[]>(() =>
  props.match.participants.filter((p) => p.teamId === 200)
);
const myTeam = computed<ScoredParticipant[]>(() =>
  props.match.me.teamId === 100 ? blueTeam.value : redTeam.value
);
const pills = computed(() => computeSingleMatchPills(props.match, props.match.me, 5));

function safeNonNeg(v: number): number {
  return Number.isFinite(v) ? Math.max(0, v) : 0;
}

const myDamageSharePct = computed(() => {
  const total = myTeam.value.reduce((s, p) => s + safeNonNeg(p.damageToChampions), 0);
  if (!Number.isFinite(total) || total <= 0) return 0;
  const mine = safeNonNeg(props.match.me.damageToChampions);
  const pct = Math.round((mine / total) * 100);
  return Number.isFinite(pct) ? Math.min(100, Math.max(0, pct)) : 0;
});

const myTakenSharePct = computed(() => {
  const total = myTeam.value.reduce((s, p) => s + safeNonNeg(p.damageTaken), 0);
  if (!Number.isFinite(total) || total <= 0) return 0;
  const mine = safeNonNeg(props.match.me.damageTaken);
  const pct = Math.round((mine / total) * 100);
  return Number.isFinite(pct) ? Math.min(100, Math.max(0, pct)) : 0;
});

const myKpPct = computed(() => {
  const tk = myTeam.value.reduce((s, p) => s + safeNonNeg(p.kills), 0);
  if (!Number.isFinite(tk) || tk <= 0) return 0;
  const mine = safeNonNeg(props.match.me.kills) + safeNonNeg(props.match.me.assists);
  const pct = Math.round((mine / tk) * 100);
  return Number.isFinite(pct) ? Math.min(100, Math.max(0, pct)) : 0;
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

function fmtCompact(v: number): string {
  const safe = safeNonNeg(v);
  if (safe >= 1000) return (safe / 1000).toFixed(1) + "k";
  return String(Math.round(safe));
}

function augBorder(augId: number): string {
  return augmentBorderClass(matchesStore.augmentMeta(augId));
}

function augTitle(augId: number): string {
  return augmentTooltip(augId, matchesStore.augmentMeta(augId));
}

function augShortName(augId: number): string {
  const meta = matchesStore.augmentMeta(augId);
  const name = meta?.name?.trim();
  if (name) return name;
  const levelZh = meta?.levelZh?.trim();
  if (levelZh) return levelZh;
  return "—";
}

function augRarityTextCls(augId: number): string {
  const meta = matchesStore.augmentMeta(augId);
  if (!meta) return "text-[#a99e8e]";
  if (meta.level === "kPrismatic") return "text-[#e9d5ff]";
  if (meta.level === "kGold") return "text-[#f0d9a0]";
  return "text-[#a99e8e]";
}

function insightChipCls(tone: string): string {
  switch (tone) {
    case "danger":
      return "border-[#d9778a]/50 bg-[#2a1218] text-[#fda4af]";
    case "warn":
      return "border-[#d8b46a]/50 bg-[#261d0e] text-[#f0d9a0]";
    case "positive":
      return "border-[#52e0a8]/45 bg-[#0f261e] text-[#52e0a8]";
    default:
      return "border-[#c084fc]/45 bg-[#1e132b] text-[#e9d5ff]";
  }
}

function openPlayer(p: ScoredParticipant) {
  if (!p.puuid) return;
  matchesStore.openPlayerTab(p);
}
</script>

<template>
  <article
    class="@container contain-match-card"
    :class="[
      expanded ? 'chamfer-md-top' : 'chamfer-md',
      match.isRemake
        ? 'gilded-frame'
        : match.me.win
          ? 'gilded-frame-victory'
          : 'gilded-frame-defeat',
    ]"
  >
    <div
      class="relative overflow-hidden"
      :class="[
        expanded ? 'chamfer-md-top' : 'chamfer-md',
        match.isRemake ? 'bg-[#13110f]' : match.me.win ? 'bg-[#13110f]' : 'bg-[#141111]',
      ]"
    >
      <!-- Left 4px Solid Outcome Accent Bar -->
      <div
        class="pointer-events-none absolute bottom-0 left-0 top-0 z-10 w-1"
        :class="match.isRemake ? 'bg-[#94a3b8]' : match.me.win ? 'bg-[#7aa2f7]' : 'bg-[#d9778a]'"
      />

      <!-- Collapsed Match Row: Hero | Spells·Augments·KDA·Damage/Taken Bars / Items·Pills | 10-Player Roster | Score | Chevron -->
      <div
        role="button"
        tabindex="0"
        :aria-expanded="expanded"
        class="flex cursor-pointer items-center gap-1 py-2 pl-2.5 pr-1.5 transition-colors duration-100 hover:bg-[#191613]/65 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-[#d8b46a]/70 @[840px]:gap-1.5 @[840px]:pl-3 @[840px]:pr-2"
        @click="emit('toggle', match.gameId)"
        @keydown.enter.space.prevent="emit('toggle', match.gameId)"
      >
        <!-- Left: Champ Portrait + Outcome Badge + Champion Name + Queue/Time -->
        <div class="flex w-[128px] shrink-0 flex-col justify-between gap-1 @[840px]:w-[154px]">
          <div class="flex items-center gap-1.5 @[840px]:gap-2">
            <div class="relative h-11 w-11 shrink-0">
              <img
                v-if="matchesStore.championMeta(match.me.championId)?.iconUrl"
                :src="matchesStore.championMeta(match.me.championId)!.iconUrl"
                :alt="matchesStore.championMeta(match.me.championId)!.name"
                loading="lazy"
                decoding="async"
                class="chamfer-sm h-11 w-11 border object-cover"
                :class="
                  match.isRemake
                    ? 'border-[#94a3b8]/65'
                    : match.me.win
                      ? 'border-[#7aa2f7]/80'
                      : 'border-[#d9778a]/80'
                "
              />
              <div
                v-else
                class="chamfer-sm h-11 w-11 border border-[#9a7b42]/40 bg-[#191613]"
              />
              <span
                class="font-tech absolute -bottom-1 -right-1 border border-[#9a7b42]/60 bg-[#0b0a09] px-1 py-[1px] text-[10px] font-bold leading-none text-[#f5efe6]"
              >
                {{ match.me.champLevel }}
              </span>
            </div>
            <div class="min-w-0 flex-1">
              <div class="flex items-center gap-1.5">
                <span
                  class="inline-block whitespace-nowrap border px-1.5 py-[1px] text-[10.5px] font-bold leading-tight"
                  :class="
                    match.isRemake
                      ? 'border-[#94a3b8]/45 bg-[#94a3b8]/15 text-[#94a3b8]'
                      : match.me.win
                        ? 'border-[#7aa2f7]/50 bg-[#7aa2f7]/15 text-[#93c5fd]'
                        : 'border-[#d9778a]/50 bg-[#d9778a]/15 text-[#fda4af]'
                  "
                >
                  {{ match.isRemake ? "重开" : match.me.win ? "胜利" : "失败" }}
                </span>
              </div>
              <div
                class="mt-1 truncate text-[13px] font-bold leading-tight text-[#f5efe6]"
                :title="matchesStore.championMeta(match.me.championId)?.name ?? ('#' + match.me.championId)"
              >
                {{ matchesStore.championMeta(match.me.championId)?.name ?? ("#" + match.me.championId) }}
              </div>
            </div>
          </div>
          <div
            class="num truncate whitespace-nowrap text-[10.5px] text-[#a99e8e]"
            :title="queueText + ' · ' + durationText + ' · ' + relTimeText"
          >
            {{ queueText }} · {{ durationText }} · {{ relTimeText }}
          </div>
        </div>

        <!-- Middle-Left: Top (Spells + Fixed 4-Slot Augments + KDA + Dual Damage/Taken Bars) / Bottom (Items + Highlight Pills) -->
        <div class="flex min-w-0 flex-1 flex-col gap-1.5">
          <div class="flex items-center gap-1">
            <!-- 2 Stacked Summoner Spells -->
            <div class="flex w-[20px] shrink-0 flex-col gap-0.5">
              <img
                v-if="matchesStore.summonerSpellIconUrl(match.me.spell1Id)"
                :src="matchesStore.summonerSpellIconUrl(match.me.spell1Id)!"
                loading="lazy"
                decoding="async"
                class="h-[19px] w-[19px] border border-[#9a7b42]/45 bg-[#191613] object-cover"
              />
              <div v-else class="h-[19px] w-[19px] border border-[#9a7b42]/25 bg-[#191613]" />
              <img
                v-if="matchesStore.summonerSpellIconUrl(match.me.spell2Id)"
                :src="matchesStore.summonerSpellIconUrl(match.me.spell2Id)!"
                loading="lazy"
                decoding="async"
                class="h-[19px] w-[19px] border border-[#9a7b42]/45 bg-[#191613] object-cover"
              />
              <div v-else class="h-[19px] w-[19px] border border-[#9a7b42]/25 bg-[#191613]" />
            </div>

            <!-- KIWI Augments (Fixed 4-Slot Grid with Sharp 1px Rarity Border & Official Simplified Chinese Name) -->
            <div
              v-if="isKiwi"
              class="grid w-[132px] shrink-0 grid-cols-4 gap-0.5 @[840px]:w-[176px] @[840px]:gap-1"
            >
              <template v-for="slot in 4" :key="slot">
                <div
                  v-if="match.me.augments[slot - 1]"
                  class="flex min-w-0 flex-col items-center gap-0.5"
                  :title="augTitle(match.me.augments[slot - 1])"
                >
                  <div
                    class="grid h-[26px] w-[26px] place-items-center overflow-hidden border p-0.5 @[840px]:h-[30px] @[840px]:w-[30px]"
                    :class="augBorder(match.me.augments[slot - 1])"
                  >
                    <img
                      v-if="matchesStore.augmentMeta(match.me.augments[slot - 1])?.iconUrl"
                      :src="matchesStore.augmentMeta(match.me.augments[slot - 1])!.iconUrl"
                      loading="lazy"
                      decoding="async"
                      class="h-full w-full object-contain"
                    />
                    <Sparkles v-else class="h-3 w-3 text-[#e9d5ff]" />
                  </div>
                  <span
                    class="w-full max-w-[42px] truncate whitespace-nowrap text-center text-[9px] font-medium leading-tight"
                    :class="augRarityTextCls(match.me.augments[slot - 1])"
                  >
                    {{ augShortName(match.me.augments[slot - 1]) }}
                  </span>
                </div>
                <div v-else class="flex min-w-0 flex-col items-center gap-0.5">
                  <div
                    class="h-[26px] w-[26px] border border-[#9a7b42]/20 bg-[#191613] @[840px]:h-[30px] @[840px]:w-[30px]"
                  />
                  <span class="w-full max-w-[42px] truncate whitespace-nowrap text-center text-[9px] leading-tight text-[#a99e8e]">—</span>
                </div>
              </template>
            </div>

            <!-- KDA + KP -->
            <div class="font-tech w-[68px] shrink-0 text-center leading-tight @[840px]:w-[78px]">
              <div class="whitespace-nowrap text-[13px] font-bold text-[#f5efe6] @[840px]:text-[14px]">
                {{ match.me.kills }}/<span class="text-[#d9778a]">{{ match.me.deaths }}</span>/{{ match.me.assists }}
              </div>
              <div class="mt-0.5 whitespace-nowrap text-[11px] text-[#a99e8e]">
                <span :class="match.me.win ? 'text-[#93c5fd]' : 'text-[#f5efe6]/80'">{{ myKdaRatio }}</span>
                · {{ myKpPct }}%
              </div>
            </div>

            <!-- Dual Damage & Damage-Taken Visual Bars (Preserved & Upgraded) -->
            <div class="flex min-w-[82px] max-w-[184px] flex-1 flex-col gap-1">
              <div
                class="flex flex-col gap-0.5"
                :title="'对英雄总伤害：' + Math.round(safeNonNeg(match.me.damageToChampions)).toLocaleString() + '（队内占比 ' + myDamageSharePct + '%）'"
              >
                <div class="num flex items-center justify-between gap-1 text-[10px] leading-none">
                  <span class="whitespace-nowrap text-[#a99e8e]">伤害 {{ myDamageSharePct }}%</span>
                  <span class="font-tech whitespace-nowrap font-semibold text-[#f0d9a0]">
                    {{ fmtCompact(match.me.damageToChampions) }}
                  </span>
                </div>
                <div class="h-[4px] w-full overflow-hidden bg-[#221e19]">
                  <div
                    class="h-full bg-gradient-to-r from-[#d9778a] via-[#d8b46a] to-[#f0d9a0]"
                    :style="{ width: (myDamageSharePct > 0 ? Math.max(4, myDamageSharePct) : 0) + '%' }"
                  />
                </div>
              </div>
              <div
                class="flex flex-col gap-0.5"
                :title="'承受总伤害：' + Math.round(safeNonNeg(match.me.damageTaken)).toLocaleString() + '（队内占比 ' + myTakenSharePct + '%）'"
              >
                <div class="num flex items-center justify-between gap-1 text-[10px] leading-none">
                  <span class="whitespace-nowrap text-[#a99e8e]">承伤 {{ myTakenSharePct }}%</span>
                  <span class="font-tech whitespace-nowrap font-medium text-[#93c5fd]">
                    {{ fmtCompact(match.me.damageTaken) }}
                  </span>
                </div>
                <div class="h-[4px] w-full overflow-hidden bg-[#221e19]">
                  <div
                    class="h-full bg-gradient-to-r from-[#7aa2f7] to-[#93c5fd]"
                    :style="{ width: (myTakenSharePct > 0 ? Math.max(4, myTakenSharePct) : 0) + '%' }"
                  />
                </div>
              </div>
            </div>
          </div>

          <!-- Bottom Half: 6 Items + Gilded Square Trinket + All Highlight Pills -->
          <div class="flex flex-wrap items-center gap-1.5">
            <div class="flex shrink-0 items-center gap-0.5">
              <div
                v-for="(itemId, idx) in match.me.items.slice(0, 7)"
                :key="idx"
                class="h-6 w-6 shrink-0 overflow-hidden border bg-[#191613]"
                :class="
                  idx === 6
                    ? 'ml-0.5 border-[#d8b46a]/60 bg-[#191613]'
                    : itemId
                      ? 'border-[#9a7b42]/50'
                      : 'border-[#9a7b42]/25'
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
            <div class="flex flex-wrap items-center gap-1">
              <span
                v-for="pill in pills"
                :key="pill.key"
                class="cursor-help whitespace-nowrap px-1.5 py-[2px] text-[10.5px] font-semibold leading-none"
                :class="pill.cls"
                :title="pill.title"
              >
                {{ pill.label }}
              </span>
            </div>
          </div>
        </div>

        <!-- 2-Column Compact 5v5 Roster (Click Name to Open Player Profile Without Toggling Card) -->
        <div
          class="hidden w-[154px] shrink-0 grid-cols-2 gap-x-1 border-x border-[#9a7b42]/25 px-1.5 @[720px]:grid @[840px]:w-[182px] @[840px]:gap-x-1.5 @[840px]:px-2"
          @click.stop
          @keydown.stop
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
              class="group flex min-w-0 items-center gap-1 text-left text-[11px] leading-[1.3] transition-colors duration-100 disabled:cursor-default"
              :class="[
                p.puuid ? 'cursor-pointer hover:text-[#f0d9a0]' : '',
                p.puuid === activePuuid ? 'font-bold text-[#f0d9a0]' : 'text-[#a99e8e]',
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
                class="h-4 w-4 shrink-0 object-cover"
                :class="
                  p.puuid === activePuuid
                    ? 'ring-1 ring-[#d8b46a]'
                    : tIdx === 0
                      ? 'ring-1 ring-[#7aa2f7]/45'
                      : 'ring-1 ring-[#d9778a]/45'
                "
              />
              <span class="truncate group-hover:underline">{{ p.gameName || "未知" }}</span>
            </button>
          </div>
        </div>

        <!-- Right: Cinzel Single-Match Score + Grade/Role -->
        <div
          class="num w-[68px] shrink-0 text-right leading-tight @[840px]:w-[74px]"
          :title="
            match.me.score
              ? '单局评分 ' +
                formatSingleScore(match.me.score.finalScore) +
                '（纯表现 ' +
                match.me.score.performanceScore.toFixed(2) +
                ' · 评级 ' +
                match.me.score.matchGrade +
                '）'
              : '重开局不计分'
          "
        >
          <div
            class="font-display text-[20px] font-bold leading-none"
            :class="singleMatchScoreColor(match.me.score?.finalScore)"
          >
            {{ formatSingleScore(match.me.score?.finalScore) }}
          </div>
          <div class="mt-1 whitespace-nowrap text-[11px] font-medium text-[#a99e8e]">
            {{ match.me.score ? match.me.score.matchGrade + " · " + match.me.score.dominantRole : "不计分" }}
          </div>
        </div>

        <ChevronDown
          class="h-4 w-4 shrink-0 text-[#a99e8e] transition-transform duration-150"
          :class="expanded ? 'rotate-180 text-[#f0d9a0]' : ''"
        />
      </div>

      <!-- Compact Deterministic 10-Second Post-Game Insight Strip -->
      <div
        v-if="match.insights && match.insights.length > 0"
        class="flex flex-wrap items-center gap-1.5 border-t border-[#9a7b42]/25 bg-[#0e0c0a]/85 py-1.5 pl-3.5 pr-3 text-[11px]"
      >
        <span
          class="shrink-0 whitespace-nowrap border border-[#9a7b42]/45 bg-[#191613] px-1.5 py-[1px] text-[10.5px] font-bold text-[#d8b46a]"
        >
          10秒复盘
        </span>
        <span
          v-for="(ins, idx) in match.insights.slice(0, expanded ? 3 : 2)"
          :key="idx"
          class="num border px-1.5 py-[1.5px] font-semibold leading-tight"
          :class="insightChipCls(ins.tone)"
        >
          {{ ins.text }}
        </span>
      </div>

      <!-- Expanded 5-Tab Detail Panel -->
      <MatchDetailPanel
        v-if="expanded"
        :match="match"
        :active-puuid="activePuuid"
      />
    </div>
  </article>
</template>
