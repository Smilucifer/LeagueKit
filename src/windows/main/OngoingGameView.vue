<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { RefreshCw, Users, Zap, StickyNote, Sparkles } from "lucide-vue-next";
import { useAppStore } from "@/stores/app";
import { useLiveStore } from "@/stores/live";
import { useMatchesStore } from "@/stores/matches";
import LiveAugmentEditor from "@/components/LiveAugmentEditor.vue";
import {
  aggregateScoreColor,
  formatAggregateScore,
  formatSingleScore,
  funTagChipClass,
  singleMatchScoreColor,
  tierBadge,
} from "@/lib/scoreTheme";
import { heroGradeFromRow } from "@/lib/draftHelpers";
import type { LivePlayerCard } from "@/types/ipc";

const appStore = useAppStore();
const liveStore = useLiveStore();
const matchesStore = useMatchesStore();

onMounted(() => {
  void matchesStore.ensureDDragon();
  void matchesStore.ensureHexData(false);
});

const isActiveMatch = computed(() => {
  const cPhase = appStore.connection.phase;
  const gPhase = liveStore.game.phase;
  return (
    cPhase === "ChampSelect" ||
    cPhase === "InProgress" ||
    gPhase === "ChampSelect" ||
    gPhase === "InProgress"
  );
});

const isInProgress = computed(
  () => appStore.connection.phase === "InProgress" || liveStore.game.phase === "InProgress"
);
// Both the HUD and the main window use the same Rust-side game mode check.
const canEditAugments = computed(() => liveStore.augmentStatus?.canCorrectAugments === true);
const editingAugments = ref(false);
const savingAugments = ref(false);
const savedAugments = ref(false);
watch(canEditAugments, () => {
  editingAugments.value = false;
  savingAugments.value = false;
  savedAugments.value = false;
});
watch(savedAugments, (saved, _, cleanup) => {
  if (!saved) return;
  const timer = window.setTimeout(() => { savedAugments.value = false; }, 2500);
  cleanup(() => window.clearTimeout(timer));
});

// Always put my team on the top row (Akari style) while keeping authentic Blue/Red color badges
const topTeam = computed(() => {
  const isMyRed = liveStore.isMyRed;
  return {
    side: isMyRed ? "red" : "blue",
    sideLabel: isMyRed ? "红方" : "蓝方",
    players: liveStore.myTeam,
  };
});

const bottomTeam = computed(() => {
  const isMyRed = liveStore.isMyRed;
  return {
    side: isMyRed ? "blue" : "red",
    sideLabel: isMyRed ? "蓝方" : "红方",
    players: liveStore.enemyTeam,
  };
});

const usingHighEloRatings = computed(() => {
  const pref = appStore.layout?.draftRatingSource ?? "highElo";
  return pref !== "hex101" && (matchesStore.hexData.highEloHeroes?.length ?? 0) >= 50;
});

const benchSourceLabel = computed(() => {
  if (usingHighEloRatings.value) {
    const v = matchesStore.hexData.highEloVersion;
    return v ? `全球高分 ${v}` : "全球高分";
  }
  return "101 海斗";
});

const benchRanked = computed(() => {
  const ids = liveStore.game.benchChampionIds || [];
  if (!ids.length) return [];
  const rows = usingHighEloRatings.value
    ? (matchesStore.hexData.highEloHeroes ?? [])
    : matchesStore.hexData.heroes;
  const heroMap = new Map(rows.map((h) => [h.championId, h]));
  return ids
    .map((id) => {
      const meta = matchesStore.championMeta(id);
      const rank = heroMap.get(id);
      return {
        championId: id,
        name: meta?.name ?? `#${id}`,
        iconUrl: meta?.iconUrl ?? "",
        grade: heroGradeFromRow(rank),
        winRate: rank ? rank.winRate : null,
      };
    })
    .sort((a, b) => (b.winRate ?? 0) - (a.winRate ?? 0));
});

function champIcon(champId: number): string {
  return matchesStore.championMeta(champId)?.iconUrl ?? "";
}

function champName(champId: number): string {
  if (!champId) return "未锁定";
  return matchesStore.championMeta(champId)?.name ?? `#${champId}`;
}

function winRatePct(wins: number, losses: number): string {
  const total = wins + losses;
  if (total <= 0) return "—";
  return `${Math.round((wins / total) * 100)}%`;
}

function benchGradeBadgeCls(grade: string): string {
  switch (grade) {
    case "S":
      return "border-[#d8b46a] bg-[#241b0b] text-[#f0d9a0]";
    case "A":
      return "border-[#52e0a8]/55 bg-[#52e0a8]/14 text-[#52e0a8]";
    case "B":
      return "border-[#7aa2f7]/55 bg-[#7aa2f7]/14 text-[#93c5fd]";
    case "C":
      return "border-[#fdba74]/55 bg-[#fdba74]/14 text-[#fdba74]";
    case "D":
      return "border-[#d9778a]/55 bg-[#d9778a]/15 text-[#fda4af]";
    default:
      return "border-[#9a7b42]/35 bg-[#191613] text-[#a99e8e]";
  }
}

function benchGradeWinColor(grade: string, wr: number | null): string {
  if (wr !== null && wr >= 0.53) return "text-[#f0d9a0]";
  if (grade === "S") return "text-[#f0d9a0]";
  if (grade === "A") return "text-[#52e0a8]";
  if (grade === "B") return "text-[#93c5fd]";
  if (grade === "C") return "text-[#fdba74]";
  if (grade === "D") return "text-[#fda4af]";
  return "text-[#a99e8e]";
}

function premadeBadgeStyle(group: number): string {
  const palette = [
    "border-[#c084fc]/55 bg-[#1e132b] text-[#e9d5ff]",
    "border-[#7aa2f7]/55 bg-[#7aa2f7]/15 text-[#93c5fd]",
    "border-[#d8b46a]/60 bg-[#241b0b] text-[#f0d9a0]",
    "border-[#52e0a8]/55 bg-[#52e0a8]/14 text-[#52e0a8]",
  ];
  return palette[(group - 1) % palette.length];
}

function openPlayerInHistory(card: LivePlayerCard) {
  if (!card.puuid) return;
  matchesStore.openPlayerTab({
    puuid: card.puuid,
    gameName: card.gameName || "未知召唤师",
    tagLine: card.tagLine || "",
  });
  appStore.activeTab = "match-history";
}

interface BoundPlayerSlot {
  card: LivePlayerCard;
}

function buildPaddedSlots(list: LivePlayerCard[]): (BoundPlayerSlot | null)[] {
  const out: (BoundPlayerSlot | null)[] = list.slice(0, 5).map((card) => ({
    card,
  }));
  while (out.length < 5) out.push(null);
  return out;
}

const showAllMatches = ref(false);
const teamRows = computed(() => [
  { ...topTeam.value, slots: buildPaddedSlots(topTeam.value.players) },
  { ...bottomTeam.value, slots: buildPaddedSlots(bottomTeam.value.players) },
]);
</script>

<template>
  <div class="mx-auto flex max-w-[1380px] flex-col gap-3.5">
    <!-- Top Live Status Toolbar -->
    <div class="gilded-frame chamfer-md">
      <div class="chamfer-md flex flex-wrap items-center justify-between gap-2.5 bg-[#13110f] px-4 py-2.5">
        <div class="flex flex-wrap items-center gap-2.5 text-[13px]">
          <span class="diamond-rivet" />
          <span v-if="!isActiveMatch" class="text-[#c2b7a7]">等待对局</span>
          <span v-if="isActiveMatch" class="whitespace-nowrap font-bold tracking-wide text-[#f5efe6]">
            {{ liveStore.game.modeLabel }}
          </span>
          <span
            v-if="liveStore.game.loadingPlayers"
            class="text-[12px] text-[#f0d9a0]"
          >
            正在同步玩家战绩…
          </span>
        </div>

        <div class="flex flex-wrap items-center gap-2">
          <span v-if="savedAugments" role="status" class="text-[12px] text-[#86efac]">本局强化已保存</span>
          <button
            v-if="canEditAugments"
            type="button"
            aria-label="校正本局强化"
            :aria-expanded="editingAugments"
            :disabled="savingAugments"
            class="chamfer-sm cursor-pointer border border-[#9a7b42]/45 bg-[#191613] px-2.5 py-1 text-[12px] font-semibold text-[#f5efe6] hover:border-[#d8b46a]"
            :class="{ '!border-[#c084fc]/70 !text-[#e9d5ff]': liveStore.pendingAugmentLabel }"
            @click="savedAugments = false; editingAugments = !editingAugments"
          >
            {{ editingAugments ? "收起强化" : "校正强化" }}
            <span v-if="!editingAugments && liveStore.pendingAugmentLabel"> · {{ liveStore.pendingAugmentLabel }}</span>
          </button>
          <button
            v-if="teamRows.some((team) => team.players.some((card) => card.recentMatches.length > 3 || card.funTags.length))"
            type="button"
            class="chamfer-sm cursor-pointer border border-[#9a7b42]/45 bg-[#191613] px-3 py-1 text-[13px] text-[#f0d9a0] hover:border-[#d8b46a]"
            :aria-expanded="showAllMatches"
            @click="showAllMatches = !showAllMatches"
          >
            {{ showAllMatches ? "收起近期战绩" : "展开近期战绩" }}
          </button>
          <button
            v-if="isInProgress"
            type="button"
            class="chamfer-sm inline-flex cursor-pointer items-center gap-1.5 whitespace-nowrap border border-[#c084fc]/55 bg-[#1e132b] px-2.5 py-1 text-[12px] font-semibold text-[#e9d5ff] transition-colors hover:border-[#e9d5ff] hover:bg-[#c084fc]/20"
            @click="liveStore.triggerOcrNow()"
          >
            <Sparkles class="h-3.5 w-3.5" />
            {{ appStore.layout.ocrHotkey ? `立即识别强化 (${appStore.layout.ocrHotkey})` : "立即识别强化" }}
          </button>
          <button
            type="button"
            :disabled="!isActiveMatch || liveStore.refreshing"
            class="chamfer-sm inline-flex cursor-pointer items-center gap-1.5 whitespace-nowrap border border-[#9a7b42]/45 bg-[#191613] px-2.5 py-1 text-[12px] font-semibold text-[#f5efe6] transition-colors hover:border-[#d8b46a]/70 hover:bg-[#241d13] hover:text-[#f0d9a0] disabled:cursor-not-allowed disabled:opacity-45"
            @click="liveStore.refreshNow(true)"
          >
            <RefreshCw class="h-3.5 w-3.5" :class="liveStore.refreshing ? 'animate-spin' : ''" />
            刷新本局
          </button>
        </div>
      </div>
    </div>

    <LiveAugmentEditor
      v-if="canEditAugments && editingAugments"
      @saving="savingAugments = $event"
      @saved="savedAugments = true"
      @close="editingAugments = false"
    />

    <!-- ARAM/KIWI ChampSelect Bench Champions Strip -->
    <section
      v-if="liveStore.game.phase === 'ChampSelect' && benchRanked.length > 0"
      class="gilded-frame chamfer-md"
    >
      <div class="chamfer-md bg-[#13110f] px-4 py-3">
        <div class="mb-2.5 flex items-center justify-between gap-2 text-[12px]">
          <div class="flex items-center gap-2">
            <span class="diamond-rivet" />
            <span class="whitespace-nowrap font-bold tracking-wide text-[#f0d9a0]">
              备战席英雄（按 {{ benchSourceLabel }} 胜率排序）
            </span>
          </div>
          <span class="num font-tech whitespace-nowrap text-[#a99e8e]">共 {{ benchRanked.length }} 个可选</span>
        </div>
        <div class="flex flex-wrap gap-2">
          <div
            v-for="b in benchRanked"
            :key="b.championId"
            class="chamfer-sm flex items-center gap-2 border px-2.5 py-1.5"
            :class="
              b.grade === 'S'
                ? 'border-[#d8b46a]/65 bg-[#241b0b]/70'
                : 'border-[#9a7b42]/30 bg-[#191613]'
            "
          >
            <img
              v-if="b.iconUrl"
              :src="b.iconUrl"
              :alt="b.name"
              loading="lazy"
              decoding="async"
              width="28"
              height="28"
              class="h-7 w-7 border border-[#9a7b42]/45 object-cover"
            />
            <div class="leading-tight">
              <div class="whitespace-nowrap text-[12px] font-semibold text-[#f5efe6]">{{ b.name }}</div>
              <div class="num font-tech flex items-center gap-1.5 whitespace-nowrap text-[12px] text-[#a99e8e]">
                <span
                  class="whitespace-nowrap border px-1 py-0 text-[10px] font-bold leading-tight"
                  :class="benchGradeBadgeCls(b.grade)"
                >
                  {{ b.grade }}
                </span>
                <span :class="benchGradeWinColor(b.grade, b.winRate)">
                  {{ b.winRate !== null ? (b.winRate * 100).toFixed(1) + '%' : '—' }}
                </span>
              </div>
            </div>
          </div>
        </div>
      </div>
    </section>

    <section
      v-if="!isActiveMatch && !teamRows.some((team) => team.players.length)"
      class="chamfer-md flex min-h-[230px] flex-col items-center justify-center gap-3 border border-[#9a7b42]/30 bg-[#13110f] text-[14px] text-[#c2b7a7]"
    >
      <Users class="size-8 text-[#d8b46a]" />
      进入选人或对局后，这里会显示双方玩家和近期战绩。
    </section>
    <section
      v-for="(team, tIdx) in teamRows"
      v-else
      :key="tIdx"
      class="chamfer-md"
      :class="team.side === 'blue' ? 'gilded-frame-victory' : 'gilded-frame-defeat'"
    >
      <div class="chamfer-md bg-[#13110f] p-2.5">
        <div class="mb-2 flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2 text-[13.5px]">
            <span class="diamond-rivet" />
            <span
              class="h-3.5 w-1 shrink-0"
              :class="team.side === 'blue' ? 'bg-[#7aa2f7]' : 'bg-[#d9778a]'"
            />
            <span class="whitespace-nowrap font-bold tracking-wide text-[#f0d9a0]">
              {{ tIdx === 0 ? "我方阵营" : "敌方阵营" }}
            </span>
            <span
              class="num font-tech chamfer-sm whitespace-nowrap border px-2 py-0.5 text-[12px] font-semibold"
              :class="
                team.side === 'blue'
                  ? 'border-[#7aa2f7]/45 bg-[#7aa2f7]/12 text-[#93c5fd]'
                  : 'border-[#d9778a]/45 bg-[#d9778a]/12 text-[#fda4af]'
              "
            >
              {{ team.sideLabel }} · {{ team.players.length }} 人
            </span>
          </div>
          <div class="text-[12px] text-[#a99e8e]">
            <template v-if="tIdx === 1 && liveStore.game.phase === 'ChampSelect' && team.players.length === 0">
              进入对局后显示对手
            </template>
            <template v-else-if="tIdx === 0">
              点击玩家名查看完整战绩
            </template>
          </div>
        </div>

        <div class="grid grid-cols-5 gap-2">
          <template v-for="(slot, idx) in team.slots" :key="`${tIdx}-${idx}`">
            <!-- Empty Slot -->
            <div
              v-if="!slot"
              class="chamfer-sm flex min-h-[180px] flex-col items-center justify-center gap-1.5 border border-dashed border-[#9a7b42]/30 bg-[#191613]/75 p-3 text-center"
            >
              <div class="chamfer-sm grid h-9 w-9 place-items-center border border-[#9a7b42]/30 bg-[#13110f] text-[#a99e8e]">
                <Users class="h-4 w-4" />
              </div>
              <div class="num font-tech mt-1 whitespace-nowrap text-[12px] font-semibold text-[#f5efe6]">
                {{ team.side === "blue" ? "蓝方" : "红方" }} {{ idx + 1 }} 号位
              </div>
              <div class="text-[12px] text-[#a99e8e]">
                {{ isActiveMatch ? "等待锁定或进局揭晓" : "等待进入对局" }}
              </div>
            </div>

            <!-- Active Player Vertical Card -->
            <div
              v-else
              class="chamfer-md min-w-0"
              :class="
                slot.card.isSelf
                  ? 'gilded-frame-gold'
                  : team.side === 'blue'
                    ? 'gilded-frame-victory'
                    : 'gilded-frame-defeat'
              "
            >
              <div
                class="chamfer-md flex h-full flex-col gap-1.5 border-t-4 p-2 transition-colors"
                :class="[
                  team.side === 'blue' ? 'border-t-[#7aa2f7]' : 'border-t-[#d9778a]',
                  slot.card.isSelf ? 'bg-[#241d13]' : 'bg-[#191613]',
                ]"
              >
                <!-- Champion + Identity Header -->
                <div class="flex items-start gap-2">
                  <div class="relative shrink-0">
                    <img
                      v-if="champIcon(slot.card.championId)"
                      :src="champIcon(slot.card.championId)"
                      :alt="champName(slot.card.championId)"
                      loading="lazy"
                      decoding="async"
                      class="h-10 w-10 border object-cover"
                      :class="slot.card.isSelf ? 'border-[#d8b46a]/80' : 'border-[#9a7b42]/45'"
                    />
                    <div
                      v-else
                      class="grid h-10 w-10 place-items-center border border-[#9a7b42]/35 bg-[#13110f] text-[12px] text-[#a99e8e]"
                    >
                      {{ champName(slot.card.championId).slice(0, 1) }}
                    </div>
                  </div>

                  <div class="min-w-0 flex-1">
                    <button
                      type="button"
                      class="block w-full cursor-pointer truncate text-left text-[14px] font-bold transition-colors"
                      :class="slot.card.isSelf ? 'text-[#f0d9a0]' : 'text-[#f5efe6] hover:text-[#f0d9a0]'"
                      :title="slot.card.gameName ? `${slot.card.gameName}#${slot.card.tagLine}` : slot.card.puuid"
                      @click="openPlayerInHistory(slot.card)"
                    >
                      {{ slot.card.gameName || "加载中…" }}
                      <span v-if="slot.card.isSelf" class="ml-1 whitespace-nowrap text-[12px] text-[#d8b46a]">(我)</span>
                    </button>
                    <div class="flex flex-wrap items-center justify-between gap-x-1 text-[12px] text-[#a99e8e]">
                      <span class="max-w-full truncate" :title="champName(slot.card.championId)">
                        {{ champName(slot.card.championId) }}
                      </span>
                      <span
                        v-if="slot.card.cachedRankedTier"
                        class="font-tech max-w-full truncate font-semibold text-[#f0d9a0]"
                        :title="slot.card.cachedRankedTier"
                      >
                        {{ slot.card.cachedRankedTier }}
                      </span>
                    </div>
                  </div>
                </div>

                <!-- V3 10-Point Score + 5-Tier Badge -->
                <div class="chamfer-sm flex flex-wrap items-center justify-between gap-1 border border-[#9a7b42]/25 bg-[#13110f] px-1 py-1">
                  <template v-if="slot.card.evaluation && slot.card.evaluation.sampleCount >= 5">
                    <span
                      class="chamfer-sm whitespace-nowrap border px-1.5 py-0.5 text-[12px] font-bold"
                      :class="tierBadge(slot.card.evaluation.mainTier, slot.card.evaluation.confidence).cls"
                    >
                      {{ tierBadge(slot.card.evaluation.mainTier, slot.card.evaluation.confidence).label }}
                    </span>
                    <div class="text-right leading-tight">
                      <div
                        class="num font-display whitespace-nowrap text-[18px] font-bold leading-none"
                        :class="aggregateScoreColor(slot.card.evaluation.shrunkScore)"
                      >
                        {{ formatAggregateScore(slot.card.evaluation.shrunkScore) }}
                      </div>
                      <div class="num mt-0.5 whitespace-nowrap text-[12px] text-[#a99e8e]">
                        {{ winRatePct(slot.card.recentWins, slot.card.recentLosses) }} · {{ slot.card.evaluation.sampleCount }}场
                      </div>
                    </div>
                  </template>
                  <template v-else>
                    <span class="chamfer-sm whitespace-nowrap border border-[#9a7b42]/30 bg-[#191613] px-1.5 py-0.5 text-[12px] text-[#a99e8e]">
                      {{ slot.card.isLoading ? "同步中…" : "样本不足" }}
                    </span>
                    <span class="num font-tech whitespace-nowrap text-[12px] text-[#a99e8e]">
                      {{ slot.card.evaluation?.sampleCount ?? 0 }} 场
                    </span>
                  </template>
                </div>

                <!-- Premade, Flash Anomaly, Note & Fun Tags -->
                <div
                  v-if="
                    slot.card.premadeGroup ||
                    slot.card.evaluation?.flashAudit.suspicious ||
                    (slot.card.familiar && slot.card.familiar.allyGames + slot.card.familiar.enemyGames >= 2) ||
                    slot.card.playerNote ||
                    (showAllMatches && slot.card.funTags.length > 0)
                  "
                  class="flex flex-wrap gap-1"
                >
                  <span
                    v-if="slot.card.premadeGroup"
                    class="num font-tech whitespace-nowrap border px-1.5 py-0.5 text-[12px] font-semibold"
                    :class="premadeBadgeStyle(slot.card.premadeGroup)"
                  >
                    开黑 #{{ slot.card.premadeGroup }}
                  </span>
                  <span
                    v-if="slot.card.evaluation?.flashAudit.suspicious"
                    class="inline-flex items-center gap-0.5 whitespace-nowrap border border-[#d8b46a]/65 bg-[#241b0b] px-1.5 py-0.5 text-[12px] font-semibold text-[#f0d9a0]"
                    :title="`D 闪 ${slot.card.evaluation.flashAudit.flashOnD} 场 / F 闪 ${slot.card.evaluation.flashAudit.flashOnF} 场`"
                  >
                    <Zap class="h-3 w-3" />
                    闪现异位
                  </span>
                  <span
                    v-if="slot.card.familiar && slot.card.familiar.allyGames + slot.card.familiar.enemyGames >= 2"
                    class="num font-tech whitespace-nowrap border px-1.5 py-0.5 text-[12px] font-semibold"
                    :class="
                      slot.card.familiar.allyGames >= slot.card.familiar.enemyGames
                        ? 'border-[#52e0a8]/55 bg-[#52e0a8]/12 text-[#52e0a8]'
                        : 'border-[#d9778a]/55 bg-[#d9778a]/15 text-[#fda4af]'
                    "
                    :title="`历史同队 ${slot.card.familiar.allyGames} 场（${slot.card.familiar.allyWins} 胜）· 历史对手 ${slot.card.familiar.enemyGames} 场（我方 ${slot.card.familiar.enemyWins} 胜）`"
                  >
                    <template v-if="slot.card.familiar.allyGames >= slot.card.familiar.enemyGames">
                      熟人·同队 {{ slot.card.familiar.allyGames }}场{{ slot.card.familiar.allyWins }}胜
                    </template>
                    <template v-else>
                      熟人·对手 {{ slot.card.familiar.enemyGames }}场{{ slot.card.familiar.enemyWins }}胜
                    </template>
                  </span>
                  <span
                    v-if="slot.card.playerNote"
                    class="inline-flex max-w-full items-center gap-0.5 truncate border border-[#d8b46a]/45 bg-[#241d13] px-1.5 py-0.5 text-[12px] text-[#f0d9a0]"
                    :title="slot.card.playerNote"
                  >
                    <StickyNote class="h-3 w-3 shrink-0" />
                    {{ slot.card.playerNote }}
                  </span>
                  <span
                    v-for="tag in showAllMatches ? slot.card.funTags.slice(0, 2) : []"
                    :key="tag.id"
                    class="whitespace-nowrap border px-1.5 py-0.5 text-[12px] font-medium"
                    :class="funTagChipClass(tag.tone)"
                    :title="tag.detail"
                  >
                    {{ tag.label }}
                  </span>
                </div>

                <!-- Recent Matches (Up to 10 same-mode games, compact top-aligned) -->
                <div class="mt-auto flex flex-col gap-1 border-t border-[#9a7b42]/20 pt-1.5">
                  <div v-if="slot.card.recentMatches.length" class="mb-1 flex items-center gap-[3px]">
                    <span class="mr-1 shrink-0 text-[12px] text-[#c2b7a7]">近 {{ slot.card.recentMatches.length }} 场</span>
                    <span
                      v-for="m in slot.card.recentMatches"
                      :key="m.gameId"
                      class="h-[8px] min-w-0 max-w-[12px] flex-1"
                      :class="m.isRemake ? 'bg-[#94a3b8]' : m.win ? 'bg-[#7aa2f7]' : 'bg-[#d9778a]'"
                      :title="champName(m.championId) + ' · ' + (m.isRemake ? '重开' : m.win ? '胜利' : '失败')"
                    />
                  </div>
                  <div
                    v-if="slot.card.recentMatches.length === 0"
                    class="py-2 text-center text-[12px] text-[#a99e8e]"
                  >
                    {{ slot.card.isLoading ? "正在拉取近期战绩…" : "暂无同模式历史记录" }}
                  </div>
                  <div
                    v-for="m in showAllMatches ? slot.card.recentMatches : slot.card.recentMatches.slice(0, 3)"
                    :key="m.gameId"
                    class="flex items-center justify-between gap-1 border-l-2 px-1 py-0.5 text-[12px]"
                    :class="
                      m.isRemake
                        ? 'border-l-[#94a3b8] bg-[#13110f] text-[#a99e8e]'
                        : m.win
                          ? 'border-l-[#7aa2f7] bg-[#7aa2f7]/10 text-[#f5efe6]'
                          : 'border-l-[#d9778a] bg-[#d9778a]/10 text-[#f5efe6]'
                    "
                  >
                    <div class="flex min-w-0 items-center gap-1.5">
                      <img
                        v-if="champIcon(m.championId)"
                        :src="champIcon(m.championId)"
                        :alt="champName(m.championId)"
                        loading="lazy"
                        decoding="async"
                        class="hidden size-4 shrink-0 border border-[#9a7b42]/30 object-cover min-[1280px]:block"
                      />
                      <span
                        class="w-3 shrink-0 font-bold"
                        :class="m.isRemake ? 'text-[#94a3b8]' : m.win ? 'text-[#93c5fd]' : 'text-[#fda4af]'"
                      >
                        {{ m.isRemake ? "重" : m.win ? "胜" : "负" }}
                      </span>
                      <span class="num font-tech truncate text-[12px]">
                        {{ m.kills }}/{{ m.deaths }}/{{ m.assists }}
                      </span>
                    </div>
                    <div class="flex shrink-0 items-center gap-1">
                      <span
                        v-if="m.isMvp"
                        class="font-tech whitespace-nowrap bg-[#d8b46a] px-1 text-[10px] font-bold text-[#0b0a09]"
                      >
                        MVP
                      </span>
                      <span
                        v-else-if="m.isSvp"
                        class="font-tech whitespace-nowrap bg-[#c084fc] px-1 text-[10px] font-bold text-[#0b0a09]"
                      >
                        SVP
                      </span>
                      <span
                        class="num font-tech whitespace-nowrap font-bold"
                        :class="singleMatchScoreColor(m.finalScore)"
                      >
                        {{ formatSingleScore(m.finalScore) }}
                      </span>
                    </div>
                  </div>
                </div>
              </div>
            </div>
          </template>
        </div>
      </div>
    </section>

    <p v-if="isActiveMatch" class="text-[12px] text-[#a99e8e]">
      同模式战绩从新到旧排列。少于 5 场暂不评分，5–9 场用虚线标记。近 30 场同队至少 3 次标记为开黑。
    </p>
  </div>
</template>
