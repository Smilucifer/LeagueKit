<script setup lang="ts">
import { computed } from "vue";
import { useMatchesStore } from "@/stores/matches";
import { computeSingleMatchPills } from "@/lib/matchTags";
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

const isKiwi = computed(() => props.match.queueId === 2400 || props.match.queueId === 3270);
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
  const meta = matchesStore.augmentMeta(augId);
  if (!meta) return "border-white/20 bg-[#27272d]";
  if (meta.level === "kPrismatic") return "border-[#d8b4fe]/75 bg-[#581c87]/35";
  if (meta.level === "kGold") return "border-[#f5c97a]/70 bg-[#78350f]/35";
  return "border-[#94a3b8]/60 bg-[#334155]/35";
}

function augTitle(augId: number): string {
  const meta = matchesStore.augmentMeta(augId);
  if (!meta) return "海克斯强化 #" + augId;
  return meta.name + " [" + meta.levelZh + "]\n" + (meta.tooltip || "");
}
</script>

<template>
  <div
    class="overflow-hidden rounded-[9px] border"
    :class="match.isRemake ? 'match-card-remake' : match.me.win ? 'match-card-win' : 'match-card-loss'"
  >
    <!-- Collapsed Akari-Style Row -->
    <div
      class="flex cursor-pointer items-center gap-3 px-3.5 py-2.5 hover:bg-white/[0.025]"
      @click="emit('toggle', match.gameId)"
    >
      <!-- Left: Champ + Outcome + Mode/Time -->
      <div class="flex w-[150px] shrink-0 flex-col justify-between gap-1">
        <div class="flex items-center gap-2.5">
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

      <!-- Middle: Top (Spells + Fixed 4-Slot Augments + KDA + Dmg + NGA) / Bottom (Items + Akari Match Pills) -->
      <div class="flex min-w-0 flex-1 flex-col gap-2">
        <div class="flex items-center gap-3">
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
          <div class="num w-[92px] shrink-0 text-center leading-tight">
            <div class="text-[14px] font-bold text-white">
              {{ match.me.kills }} / <span class="text-[#fb7185]">{{ match.me.deaths }}</span> / {{ match.me.assists }}
            </div>
            <div class="mt-0.5 text-[11.5px] text-white/65">
              {{ myKdaRatio }} ({{ myKpPct }}%)
            </div>
          </div>

          <!-- Damage Share + Total -->
          <div class="num w-[92px] shrink-0 text-center leading-tight">
            <div class="text-[14px] font-bold text-white">{{ myDamageSharePct }}%</div>
            <div class="mt-0.5 text-[11.5px] text-white/65">
              {{ Math.round(match.me.damageToChampions).toLocaleString() }} 伤害
            </div>
          </div>

          <!-- NGA Score -->
          <div class="num ml-auto shrink-0 text-right leading-tight">
            <div
              class="text-[14.5px] font-bold"
              :class="
                !match.me.score
                  ? 'text-white/45'
                  : match.me.score.finalScore >= 79
                    ? 'text-[#f5c97a]'
                    : match.me.score.finalScore >= 64
                      ? 'text-[#5eead4]'
                      : 'text-[#fb7185]'
              "
            >
              {{ match.me.score ? match.me.score.finalScore.toFixed(1) : "—" }}
            </div>
            <div class="text-[11px] text-white/60">
              {{ match.me.score ? match.me.score.dominantRole : "不计分" }}
            </div>
          </div>
        </div>

        <!-- Bottom Half: 6 Items + Trinket + Akari Highlight Pills -->
        <div class="flex flex-wrap items-center gap-2">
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

      <!-- Right: Akari 2-Column Compact 5v5 Mini Roster -->
      <div class="hidden w-[198px] shrink-0 grid-cols-2 gap-x-2 gap-y-0.5 lg:grid" @click.stop>
        <div v-for="(team, tIdx) in [blueTeam, redTeam]" :key="tIdx" class="flex min-w-0 flex-col gap-0.5">
          <button
            v-for="p in team"
            :key="p.puuid || p.championId + p.gameName"
            type="button"
            class="flex min-w-0 cursor-pointer items-center gap-1 text-left text-[11px] leading-tight hover:text-[#7dd3fc]"
            :class="p.puuid === activePuuid ? 'font-bold text-white' : 'text-white/65'"
            :title="p.gameName + (p.tagLine ? '#' + p.tagLine : '')"
            @click="matchesStore.openPlayerTab(p)"
          >
            <img
              v-if="matchesStore.championMeta(p.championId)?.iconUrl"
              :src="matchesStore.championMeta(p.championId)!.iconUrl"
              loading="lazy"
              decoding="async"
              class="h-4 w-4 shrink-0 rounded-[3px] object-cover"
            />
            <span class="truncate">{{ p.gameName || "未知" }}</span>
          </button>
        </div>
      </div>

      <ChevronDown
        class="h-4 w-4 shrink-0 text-white/50 transition-transform duration-150"
        :class="expanded ? 'rotate-180 text-white' : ''"
      />
    </div>

    <!-- Expanded Akari 5-Tab Detail Panel -->
    <MatchDetailPanel
      v-if="expanded"
      :match="match"
      :active-puuid="activePuuid"
    />
  </div>
</template>
