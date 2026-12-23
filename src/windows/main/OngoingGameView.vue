<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { RefreshCw, Users, Zap, StickyNote, Sparkles, Skull } from "lucide-vue-next";
import { useAppStore } from "@/stores/app";
import { useLiveStore } from "@/stores/live";
import { useMatchesStore } from "@/stores/matches";
import {
  aggregateScoreColor,
  formatAggregateScore,
  formatGameflowPhase,
  formatSingleScore,
  funTagChipClass,
  singleMatchScoreColor,
  tierBadge,
} from "@/lib/scoreTheme";
import type { LiveClientPlayerState, LivePlayerCard } from "@/types/ipc";

const appStore = useAppStore();
const liveStore = useLiveStore();
const matchesStore = useMatchesStore();
const manualRoundPinned = ref(false);

onMounted(() => {
  void matchesStore.ensureDDragon();
  void matchesStore.ensureHexData(false);
});

const phaseLabel = computed(() => formatGameflowPhase(appStore.connection.phase));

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

const gameClockText = computed(() => {
  const sec = Math.floor(liveStore.client.gameTime || 0);
  if (!liveStore.client.connected || sec <= 0) return null;
  const mm = String(Math.floor(sec / 60)).padStart(2, "0");
  const ss = String(sec % 60).padStart(2, "0");
  return `${mm}:${ss}`;
});

// Always put my team on the top row (Akari style) while keeping authentic Blue/Red color badges
const topTeam = computed(() => {
  const isMyRed = liveStore.isMyRed;
  return {
    side: isMyRed ? "red" : "blue",
    sideLabel: isMyRed ? "红方 · 我方" : "蓝方 · 我方",
    players: liveStore.myTeam,
  };
});

const bottomTeam = computed(() => {
  const isMyRed = liveStore.isMyRed;
  return {
    side: isMyRed ? "blue" : "red",
    sideLabel: isMyRed ? "蓝方 · 敌方" : "红方 · 敌方",
    players: liveStore.enemyTeam,
  };
});

const quickSpecialAugments = computed(() => {
  const enabledRules = (appStore.layout.specialBuildRules || []).filter((r) => r.enabled);
  const catalogItems = Object.values(matchesStore.hexData.catalog || {});
  const result: Array<{ id: number; label: string }> = [];
  const seen = new Set<number>();

  if (catalogItems.length > 0 && enabledRules.length > 0) {
    for (const rule of enabledRules) {
      const nameKws = rule.augmentKeywords.map((s) => s.trim()).filter(Boolean);
      const tipKws = rule.tooltipAllKeywords.map((s) => s.trim()).filter(Boolean);
      for (const item of catalogItems) {
        if (seen.has(item.id)) continue;
        const nameHit = nameKws.some((k) => item.name.includes(k));
        const combined = `${item.name} ${item.tooltip}`;
        const tipHit =
          tipKws.length > 0 &&
          tipKws.every((k) =>
            k === "攻击" ? combined.includes("攻击") || combined.includes("普攻") : combined.includes(k)
          );
        if (nameHit || tipHit) {
          seen.add(item.id);
          result.push({ id: item.id, label: item.name });
        }
      }
    }
  }

  if (result.length > 0) return result.slice(0, 8);
  return [
    { id: 3049, label: "装甲冲击" },
    { id: 1051, label: "点亮他们！" },
    { id: 2016, label: "注魔" },
    { id: 3058, label: "嗡嗡怪兽" },
  ];
});

async function adjustRound(delta: number) {
  const cur = liveStore.client.currentRound || 1;
  const next = Math.max(1, Math.min(6, cur + delta));
  if (next === cur) return;
  manualRoundPinned.value = true;
  await liveStore.setAugmentRound(next);
}

async function resetAutoRound() {
  manualRoundPinned.value = false;
  await liveStore.setAugmentRound(null);
}

const benchRanked = computed(() => {
  const ids = liveStore.game.benchChampionIds || [];
  if (!ids.length) return [];
  const heroMap = new Map(matchesStore.hexData.heroes.map((h) => [h.championId, h]));
  return ids
    .map((id) => {
      const meta = matchesStore.championMeta(id);
      const rank = heroMap.get(id);
      return {
        championId: id,
        name: meta?.name ?? `#${id}`,
        iconUrl: meta?.iconUrl ?? "",
        tierLabel: rank?.tierLabel ?? "—",
        winRate: rank ? rank.winRate : null,
      };
    })
    .sort((a, b) => (b.winRate ?? 0) - (a.winRate ?? 0));
});

const liveClientByName = computed(() => {
  const map = new Map<string, LiveClientPlayerState>();
  for (const p of liveStore.client.players) {
    if (p.gameName) map.set(p.gameName.toLowerCase(), p);
    if (p.riotId) map.set(p.riotId.toLowerCase(), p);
  }
  return map;
});

function liveStatsFor(card: LivePlayerCard): LiveClientPlayerState | null {
  if (!liveStore.client.connected) return null;
  const full = card.tagLine ? `${card.gameName}#${card.tagLine}`.toLowerCase() : "";
  return (
    (full ? liveClientByName.value.get(full) : undefined) ??
    (card.gameName ? liveClientByName.value.get(card.gameName.toLowerCase()) : undefined) ??
    null
  );
}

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

function premadeBadgeStyle(group: number): string {
  const palette = [
    "border-[#a855f7]/50 bg-[#a855f7]/15 text-[#e9d5ff]",
    "border-[#38bdf8]/50 bg-[#38bdf8]/15 text-[#7dd3fc]",
    "border-[#f59e0b]/50 bg-[#f59e0b]/15 text-[#fcd34d]",
    "border-[#34d399]/50 bg-[#34d399]/15 text-[#6ee7b7]",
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
  live: LiveClientPlayerState | null;
}

function buildPaddedSlots(list: LivePlayerCard[]): (BoundPlayerSlot | null)[] {
  const out: (BoundPlayerSlot | null)[] = list.slice(0, 5).map((card) => ({
    card,
    live: liveStatsFor(card),
  }));
  while (out.length < 5) out.push(null);
  return out;
}

const teamRows = computed(() => [
  { ...topTeam.value, slots: buildPaddedSlots(topTeam.value.players) },
  { ...bottomTeam.value, slots: buildPaddedSlots(bottomTeam.value.players) },
]);
</script>

<template>
  <div class="mx-auto flex max-w-[1380px] flex-col gap-3.5">
    <!-- Top Live Status Toolbar -->
    <div class="mac-card flex flex-wrap items-center justify-between gap-2.5 px-4 py-2.5">
      <div class="flex flex-wrap items-center gap-2 text-[13px]">
        <span
          class="inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-[12px] font-semibold"
          :class="
            isActiveMatch
              ? 'border-[#34d399]/45 bg-[#34d399]/14 text-[#6ee7b7]'
              : 'border-white/15 bg-white/[0.05] text-[#a9b5c6]'
          "
        >
          <span
            class="h-2 w-2 rounded-full"
            :class="isActiveMatch ? 'bg-[#34d399]' : 'bg-[#64748b]'"
          />
          {{ phaseLabel }}
        </span>
        <span v-if="isActiveMatch" class="font-semibold text-white">
          {{ liveStore.game.modeLabel }}
        </span>
        <span
          v-if="gameClockText"
          class="num rounded-md border border-[#38bdf8]/35 bg-[#38bdf8]/12 px-2 py-0.5 text-[12px] font-semibold text-[#7dd3fc]"
        >
          局内 {{ gameClockText }}
        </span>
        <span
          v-if="liveStore.game.loadingPlayers"
          class="text-[12px] text-[#f5c97a]"
        >
          正在并发同步近 30 场战绩与五档评分…
        </span>
      </div>

      <div class="flex items-center gap-2">
        <button
          v-if="isInProgress"
          type="button"
          class="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-[#c084fc]/40 bg-[#a855f7]/14 px-2.5 py-1 text-[12px] font-medium text-[#e9d5ff] transition-colors hover:bg-[#a855f7]/25"
          @click="liveStore.triggerOcrNow()"
        >
          <Sparkles class="h-3.5 w-3.5" />
          {{ appStore.layout.ocrHotkey ? `立即识别强化 (${appStore.layout.ocrHotkey})` : "立即识别强化" }}
        </button>
        <button
          type="button"
          :disabled="!isActiveMatch || liveStore.refreshing"
          class="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-white/12 bg-white/[0.06] px-2.5 py-1 text-[12px] font-medium text-white transition-colors hover:bg-white/[0.12] disabled:cursor-not-allowed disabled:opacity-45"
          @click="liveStore.refreshNow(true)"
        >
          <RefreshCw class="h-3.5 w-3.5" :class="liveStore.refreshing ? 'animate-spin' : ''" />
          刷新本局 10 人
        </button>
      </div>
    </div>

    <!-- Live Tactics & Picked Special Augments Bar (InProgress) -->
    <div
      v-if="isInProgress && liveStore.client.connected"
      class="mac-card flex flex-wrap items-center justify-between gap-2 px-4 py-2.5 text-[12px]"
    >
      <div v-if="liveStore.client.tactics" class="flex flex-wrap items-center gap-2">
        <span class="rounded border border-[#5eead4]/40 bg-[#5eead4]/12 px-2 py-0.5 font-semibold text-[#5eead4]">
          当前 {{ liveStore.client.tactics.selfArchetypeLabel }}
        </span>
        <span class="text-[#cbd5e1]">
          敌方：<b class="text-white">{{ liveStore.client.tactics.enemySummary }}</b>
          <span class="ml-1 text-[#fcd34d]">({{ liveStore.client.tactics.enemyDamageHint }})</span>
        </span>
        <span class="text-[#8d98ab]">｜ 我方：{{ liveStore.client.tactics.allySummary }}</span>
      </div>

      <div class="flex flex-wrap items-center gap-1.5">
        <div class="mr-2 flex items-center gap-1 rounded-md border border-white/12 bg-white/[0.04] px-2 py-0.5">
          <span class="text-[#9aa5b8]">当前</span>
          <button
            type="button"
            :disabled="(liveStore.client.currentRound || 1) <= 1"
            class="cursor-pointer px-1 font-bold text-[#cbd5e1] hover:text-white disabled:cursor-not-allowed disabled:opacity-35"
            @click="adjustRound(-1)"
          >
            -
          </button>
          <span class="num font-bold text-[#fcd34d]">第 {{ liveStore.client.currentRound || 1 }} 轮</span>
          <button
            type="button"
            :disabled="(liveStore.client.currentRound || 1) >= 6"
            class="cursor-pointer px-1 font-bold text-[#cbd5e1] hover:text-white disabled:cursor-not-allowed disabled:opacity-35"
            @click="adjustRound(1)"
          >
            +
          </button>
          <button
            v-if="manualRoundPinned"
            type="button"
            title="恢复按等级与已完成轮次自动推断"
            class="ml-0.5 cursor-pointer rounded border border-[#38bdf8]/40 bg-[#38bdf8]/12 px-1 py-0 text-[10.5px] text-[#7dd3fc] hover:bg-[#38bdf8]/22"
            @click="resetAutoRound()"
          >
            自动
          </button>
        </div>
        <span class="text-[#8d98ab]">已抓特殊强化：</span>
        <button
          v-for="preset in quickSpecialAugments"
          :key="preset.id"
          type="button"
          class="cursor-pointer rounded-md border px-2 py-0.5 text-[12px] font-medium transition-colors"
          :class="
            liveStore.client.pickedAugments.includes(preset.id)
              ? 'border-[#f5c97a]/65 bg-[#f5c97a]/18 text-[#fcd34d]'
              : 'border-white/12 bg-white/[0.04] text-[#9aa5b8] hover:border-white/25 hover:text-white'
          "
          @click="liveStore.togglePickedAugment(preset.id)"
        >
          {{ liveStore.client.pickedAugments.includes(preset.id) ? "✓ " : "+ " }}{{ preset.label }}
        </button>
      </div>
    </div>

    <!-- ARAM/KIWI ChampSelect Bench Champions Strip -->
    <section
      v-if="liveStore.game.phase === 'ChampSelect' && benchRanked.length > 0"
      class="mac-card px-4 py-3"
    >
      <div class="mb-2 flex items-center justify-between text-[12px]">
        <span class="font-semibold text-[#e9d5ff]">备战席英雄（按 101 海斗胜率排序）</span>
        <span class="text-[#8d98ab]">共 {{ benchRanked.length }} 个可选</span>
      </div>
      <div class="flex flex-wrap gap-2">
        <div
          v-for="b in benchRanked"
          :key="b.championId"
          class="flex items-center gap-2 rounded-lg border border-white/10 bg-[#151c27] px-2.5 py-1.5"
        >
          <img
            v-if="b.iconUrl"
            :src="b.iconUrl"
            :alt="b.name"
            loading="lazy"
            decoding="async"
            class="h-7 w-7 rounded-md border border-white/15 object-cover"
          />
          <div class="leading-tight">
            <div class="text-[12px] font-semibold text-white">{{ b.name }}</div>
            <div class="num flex items-center gap-1.5 text-[12px] text-[#9aa5b8]">
              <span class="font-semibold text-[#f5c97a]">{{ b.tierLabel }}</span>
              <span>{{ b.winRate !== null ? (b.winRate * 100).toFixed(1) + '%' : '—' }}</span>
            </div>
          </div>
        </div>
      </div>
    </section>

    <!-- Two 5-Card Team Rows (Top = My Team, Bottom = Enemy Team) -->
    <section
      v-for="(team, tIdx) in teamRows"
      :key="tIdx"
      class="mac-card p-3.5"
    >
      <div class="mb-2.5 flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2 text-[13.5px] font-semibold text-white">
          <span
            class="h-2.5 w-2.5 rounded-full"
            :class="
              team.side === 'blue'
                ? 'bg-[#38bdf8] shadow-[0_0_8px_rgba(56,189,248,0.5)]'
                : 'bg-[#ff6961] shadow-[0_0_8px_rgba(255,105,97,0.5)]'
            "
          />
          <span>{{ tIdx === 0 ? "我方阵营" : "敌方阵营" }}</span>
          <span
            class="rounded-full px-2 py-0.5 text-[12px] font-medium"
            :class="
              team.side === 'blue'
                ? 'bg-[#38bdf8]/12 text-[#7dd3fc]'
                : 'bg-[#ff453a]/12 text-[#ff8a80]'
            "
          >
            {{ team.sideLabel }} · {{ team.players.length }} 人
          </span>
        </div>
        <div class="text-[12px] text-[#8d98ab]">
          <template v-if="tIdx === 1 && liveStore.game.phase === 'ChampSelect' && team.players.length === 0">
            大乱斗/海斗选人阶段敌方隐藏 · 进局（InProgress）后自动加载 5 名对手
          </template>
          <template v-else>
            点击玩家名跳转完整战绩 · 样本 &lt;5 留空不贴标 · 5–9 场虚线标低置信
          </template>
        </div>
      </div>

      <div class="grid grid-cols-5 gap-2.5">
        <template v-for="(slot, idx) in team.slots" :key="`${tIdx}-${idx}`">
          <!-- Empty Slot -->
          <div
            v-if="!slot"
            class="mac-well flex min-h-[260px] flex-col items-center justify-center gap-1.5 border-dashed border-white/[0.08] p-3 text-center"
          >
            <div class="grid h-9 w-9 place-items-center rounded-full bg-white/[0.04] text-[#6d788b]">
              <Users class="h-4 w-4" />
            </div>
            <div class="mt-1 text-[12px] font-medium text-[#b8c2d2]">
              {{ team.side === "blue" ? "蓝方" : "红方" }} {{ idx + 1 }} 号位
            </div>
            <div class="text-[12px] text-[#7c879b]">
              {{ isActiveMatch ? "等待锁定或进局揭晓" : "等待进入对局" }}
            </div>
          </div>

          <!-- Active Player Vertical Card -->
          <div
            v-else
            class="mac-well flex min-h-[260px] flex-col gap-2 p-2.5 transition-colors"
            :class="slot.card.isSelf ? 'border-[#5eead4]/45 bg-[#122026]/60' : 'hover:border-white/18'"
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
                  class="h-10 w-10 rounded-lg border border-white/15 object-cover"
                />
                <div
                  v-else
                  class="grid h-10 w-10 place-items-center rounded-lg border border-white/10 bg-white/[0.04] text-[12px] text-[#7c879b]"
                >
                  ?
                </div>
                <span
                  v-if="slot.live?.level"
                  class="num absolute -bottom-1 -right-1 rounded bg-[#0c1118] px-1 text-[11px] font-bold text-[#e2e8f0] ring-1 ring-white/20"
                >
                  {{ slot.live.level }}
                </span>
              </div>

              <div class="min-w-0 flex-1">
                <button
                  type="button"
                  class="block w-full cursor-pointer truncate text-left text-[13px] font-semibold text-white transition-colors hover:text-[#5eead4]"
                  :title="slot.card.gameName ? `${slot.card.gameName}#${slot.card.tagLine}` : slot.card.puuid"
                  @click="openPlayerInHistory(slot.card)"
                >
                  {{ slot.card.gameName || "加载中…" }}
                  <span v-if="slot.card.isSelf" class="ml-1 text-[11px] text-[#5eead4]">(我)</span>
                </button>
                <div class="flex items-center justify-between gap-1 text-[12px] text-[#8d98ab]">
                  <span class="truncate">{{ champName(slot.card.championId) }}</span>
                  <span v-if="slot.card.cachedRankedTier" class="shrink-0 text-[11px] text-[#fcd34d]">
                    {{ slot.card.cachedRankedTier }}
                  </span>
                </div>
              </div>
            </div>

            <!-- Live In-Game KDA / Dead Pill -->
            <div
              v-if="slot.live"
              class="flex items-center justify-between rounded-md bg-[#0d131c]/80 px-2 py-1 text-[12px]"
            >
              <span class="num font-semibold text-[#e2e8f0]">
                局内 {{ slot.live.kills }}/{{ slot.live.deaths }}/{{ slot.live.assists }}
              </span>
              <span
                v-if="slot.live.isDead && slot.live.respawnTimer > 0.5"
                class="num inline-flex items-center gap-1 font-semibold text-[#fb7185]"
              >
                <Skull class="h-3.5 w-3.5" />
                {{ slot.live.respawnTimer.toFixed(0) }}s
              </span>
              <span v-else class="num text-[#8d98ab]">
                {{ slot.live.creepScore }} 刀
              </span>
            </div>

            <!-- V3 10-Point Score + 5-Tier Badge -->
            <div class="flex items-center justify-between gap-1.5 rounded-lg bg-white/[0.03] px-2 py-1.5">
              <template v-if="slot.card.evaluation && slot.card.evaluation.sampleCount >= 5">
                <span
                  class="rounded-md border px-1.5 py-0.5 text-[12px] font-bold"
                  :class="tierBadge(slot.card.evaluation.mainTier, slot.card.evaluation.confidence).cls"
                >
                  {{ tierBadge(slot.card.evaluation.mainTier, slot.card.evaluation.confidence).label }}
                </span>
                <div class="text-right leading-tight">
                  <div
                    class="num text-[14px] font-bold"
                    :class="aggregateScoreColor(slot.card.evaluation.shrunkScore)"
                  >
                    {{ formatAggregateScore(slot.card.evaluation.shrunkScore) }}
                  </div>
                  <div class="num text-[11px] text-[#8d98ab]">
                    {{ winRatePct(slot.card.recentWins, slot.card.recentLosses) }} · n={{ slot.card.evaluation.sampleCount }}
                  </div>
                </div>
              </template>
              <template v-else>
                <span class="rounded-md border border-white/12 bg-white/[0.04] px-1.5 py-0.5 text-[12px] text-[#9aa5b8]">
                  {{ slot.card.isLoading ? "同步中…" : "样本不足" }}
                </span>
                <span class="num text-[12px] text-[#7c879b]">
                  n={{ slot.card.evaluation?.sampleCount ?? 0 }}
                </span>
              </template>
            </div>

            <!-- Premade, Flash Anomaly, Note & Fun Tags -->
            <div class="flex flex-wrap gap-1">
              <span
                v-if="slot.card.premadeGroup"
                class="rounded border px-1.5 py-0.5 text-[11px] font-semibold"
                :class="premadeBadgeStyle(slot.card.premadeGroup)"
              >
                开黑 #{{ slot.card.premadeGroup }}
              </span>
              <span
                v-if="slot.card.evaluation?.flashAudit.suspicious"
                class="inline-flex items-center gap-0.5 rounded border border-[#f59e0b]/55 bg-[#f59e0b]/15 px-1.5 py-0.5 text-[11px] font-semibold text-[#fcd34d]"
                :title="`D 闪 ${slot.card.evaluation.flashAudit.flashOnD} 场 / F 闪 ${slot.card.evaluation.flashAudit.flashOnF} 场`"
              >
                <Zap class="h-3 w-3" />
                闪现异位
              </span>
              <span
                v-if="slot.card.familiar && slot.card.familiar.allyGames + slot.card.familiar.enemyGames >= 2"
                class="num rounded border px-1.5 py-0.5 text-[11px] font-semibold"
                :class="
                  slot.card.familiar.allyGames >= slot.card.familiar.enemyGames
                    ? 'border-[#34d399]/50 bg-[#0b3d2e]/85 text-[#6ee7b7]'
                    : 'border-[#fb7185]/55 bg-[#4c1020]/85 text-[#fda4af]'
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
                class="inline-flex max-w-full items-center gap-0.5 truncate rounded border border-[#5eead4]/40 bg-[#5eead4]/12 px-1.5 py-0.5 text-[11px] text-[#99f6e4]"
                :title="slot.card.playerNote"
              >
                <StickyNote class="h-3 w-3 shrink-0" />
                {{ slot.card.playerNote }}
              </span>
              <span
                v-for="tag in slot.card.funTags.slice(0, 2)"
                :key="tag.id"
                class="rounded border px-1.5 py-0.5 text-[11px] font-medium"
                :class="funTagChipClass(tag.tone)"
                :title="tag.detail"
              >
                {{ tag.label }}
              </span>
            </div>

            <!-- Recent Matches (Up to 10 same-mode games, never padded) -->
            <div class="mt-auto flex flex-col gap-1 border-t border-white/[0.07] pt-1.5">
              <div class="flex items-center justify-between text-[11px] text-[#7c879b]">
                <span>近 {{ slot.card.recentMatches.length }} 场同模式</span>
                <span>K/D/A · 评分</span>
              </div>
              <div
                v-if="slot.card.recentMatches.length === 0"
                class="py-2 text-center text-[12px] text-[#6d788b]"
              >
                {{ slot.card.isLoading ? "正在拉取近期战绩…" : "暂无同模式历史记录" }}
              </div>
              <div
                v-for="m in slot.card.recentMatches"
                :key="m.gameId"
                class="flex items-center justify-between gap-1 rounded px-1.5 py-0.5 text-[12px]"
                :class="
                  m.isRemake
                    ? 'bg-white/[0.03] text-[#8d98ab]'
                    : m.win
                      ? 'bg-[#10b981]/10 text-[#d1fae5]'
                      : 'bg-[#f43f5e]/10 text-[#ffe4e6]'
                "
              >
                <div class="flex min-w-0 items-center gap-1.5">
                  <img
                    v-if="champIcon(m.championId)"
                    :src="champIcon(m.championId)"
                    :alt="champName(m.championId)"
                    loading="lazy"
                    decoding="async"
                    class="h-4 w-4 shrink-0 rounded object-cover"
                  />
                  <span
                    class="w-3 shrink-0 font-bold"
                    :class="m.isRemake ? 'text-[#94a3b8]' : m.win ? 'text-[#34d399]' : 'text-[#fb7185]'"
                  >
                    {{ m.isRemake ? "重" : m.win ? "胜" : "负" }}
                  </span>
                  <span class="num truncate text-[12px]">
                    {{ m.kills }}/{{ m.deaths }}/{{ m.assists }}
                  </span>
                </div>
                <div class="flex shrink-0 items-center gap-1">
                  <span
                    v-if="m.isMvp"
                    class="rounded bg-[#f5c97a]/25 px-1 text-[10px] font-bold text-[#fcd34d]"
                  >
                    MVP
                  </span>
                  <span
                    v-else-if="m.isSvp"
                    class="rounded bg-[#a855f7]/25 px-1 text-[10px] font-bold text-[#e9d5ff]"
                  >
                    SVP
                  </span>
                  <span
                    class="num font-semibold"
                    :class="singleMatchScoreColor(m.finalScore)"
                  >
                    {{ formatSingleScore(m.finalScore) }}
                  </span>
                </div>
              </div>
            </div>
          </div>
        </template>
      </div>
    </section>

    <div class="mac-well px-4 py-2.5 text-[12px] leading-relaxed text-[#9aa5b8]">
      <b class="font-semibold text-[#5eead4]">本局十人实时链路口径：</b>
      进入选人或对局后，优先 0ms 秒读本地 SQLite 缓存，随后以并发 3 限流同步每人近 1 页（~20–30 场）SGP/LCU 战绩并计算 OP.GG 10 分制五档梯队（不触发陌生人海斗隐藏分全量反推，零接口暴击）；「开黑」仅在同队近 30 场共现 ≥3 场时标注，绝不猜测。
    </div>
  </div>
</template>
