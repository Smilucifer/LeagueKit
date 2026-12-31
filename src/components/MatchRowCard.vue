<script setup lang="ts">
import { ownedAugments } from "@/lib/augmentLoadout";
import { computed, onBeforeUnmount, ref } from "vue";
import { useMatchesStore } from "@/stores/matches";
import { computeSingleMatchPills } from "@/lib/matchTags";
import {
  augmentBorderClass,
  formatSingleScore,
  isKiwiQueue,
  singleMatchScoreColor,
} from "@/lib/scoreTheme";
import MatchDetailPanel from "@/components/MatchDetailPanel.vue";
import type { ScoredMatchItem } from "@/types/ipc";
import { ChevronDown } from "lucide-vue-next";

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
const augments = computed(() => ownedAugments(props.match.me.augments));
const champion = computed(() => matchesStore.championMeta(props.match.me.championId));
const spellIcons = computed(() => [props.match.me.spell1Id, props.match.me.spell2Id]
  .map((spell) => matchesStore.summonerSpellIconUrl(spell)));
const myTeam = computed(() =>
  props.match.participants.filter((p) => p.teamId === props.match.me.teamId)
);
const allPills = computed(() => computeSingleMatchPills(props.match, props.match.me, 6));
const mvpPill = computed(() => allPills.value.find((p) => p.key === "mvp" || p.key === "svp") ?? null);
const detailPills = computed(() =>
  allPills.value.filter((p) => p.key !== "mvp" && p.key !== "svp").slice(0, 5)
);

interface HoveredAugmentTip {
  augId: number;
  left: number;
  top: number;
  placeBelow: boolean;
}

const hoveredAugTip = ref<HoveredAugmentTip | null>(null);
const hoveredAugMeta = computed(() =>
  hoveredAugTip.value ? matchesStore.augmentMeta(hoveredAugTip.value.augId) : null
);

function hideAugTip(augId?: number) {
  if (!hoveredAugTip.value) return;
  if (typeof augId === "number" && hoveredAugTip.value.augId !== augId) return;
  hoveredAugTip.value = null;
  if (typeof window !== "undefined") {
    window.removeEventListener("scroll", onAugTipDismiss, true);
    window.removeEventListener("blur", onAugTipDismiss);
  }
}

function onAugTipDismiss() {
  hideAugTip();
}

function showAugTip(augId: number, event: MouseEvent | FocusEvent) {
  const el = event.currentTarget as HTMLElement | null;
  if (!el || typeof window === "undefined") return;
  const wasHidden = hoveredAugTip.value === null;
  const rect = el.getBoundingClientRect();
  const halfTooltipWidth = 148;
  const centerX = rect.left + rect.width / 2;
  const maxLeft = Math.max(halfTooltipWidth, window.innerWidth - halfTooltipWidth);
  const clampedLeft = Math.min(Math.max(centerX, halfTooltipWidth), maxLeft);
  const placeBelow = rect.top < 110;
  hoveredAugTip.value = {
    augId,
    left: clampedLeft,
    top: placeBelow ? rect.bottom + 8 : rect.top - 8,
    placeBelow,
  };
  if (wasHidden) {
    window.addEventListener("scroll", onAugTipDismiss, { capture: true, passive: true });
    window.addEventListener("blur", onAugTipDismiss);
  }
}

onBeforeUnmount(() => hideAugTip());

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

function augTipBorderCls(augId: number): string {
  const meta = matchesStore.augmentMeta(augId);
  if (!meta) return "border-[#9a7b42]/50";
  if (meta.level === "kPrismatic") return "border-[#c084fc]/85";
  if (meta.level === "kGold") return "border-[#d8b46a]/85";
  return "border-[#a99e8e]/70";
}

function augTipTitleCls(augId: number): string {
  const meta = matchesStore.augmentMeta(augId);
  if (!meta) return "text-[#f5efe6]";
  if (meta.level === "kPrismatic") return "text-[#e9d5ff]";
  if (meta.level === "kGold") return "text-[#f0d9a0]";
  return "text-[#f5efe6]";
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

function hideBrokenImage(event: Event) {
  (event.target as HTMLImageElement).hidden = true;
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

      <div
        role="button"
        tabindex="0"
        :aria-expanded="expanded"
        :title="expanded ? '收起对局详情' : '查看阵容与对局详情'"
        class="match-summary cursor-pointer transition-colors hover:bg-[#211d18]/65 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-[#d8b46a]"
        @click="emit('toggle', match.gameId)"
        @keydown.enter.prevent="emit('toggle', match.gameId)"
        @keydown.space.prevent="emit('toggle', match.gameId)"
      >
        <div class="flex min-w-0 items-center gap-3">
          <div class="relative size-[48px] shrink-0">
            <div class="chamfer-sm relative grid size-full place-items-center bg-[#282117] text-[16px] text-[#d8b46a]">
              {{ champion?.name?.slice(0, 1) || "?" }}
              <img
                v-if="champion?.iconUrl"
                :key="champion.iconUrl"
                :src="champion.iconUrl"
                alt=""
                loading="lazy"
                decoding="async"
                class="absolute inset-0 size-full object-cover"
                @error="hideBrokenImage"
              />
            </div>
            <span class="font-tech absolute -right-1 -bottom-1 border border-[#9a7b42]/60 bg-[#0b0a09] px-1 text-[12px] leading-tight text-[#f5efe6]">
              {{ match.me.champLevel }}
            </span>
          </div>
          <div class="min-w-0">
            <div class="flex items-center gap-2">
              <span
                class="shrink-0 text-[14px] font-bold"
                :class="match.isRemake ? 'text-[#cbd5e1]' : match.me.win ? 'text-[#93c5fd]' : 'text-[#fda4af]'"
              >{{ match.isRemake ? "重开" : match.me.win ? "胜利" : "失败" }}</span>
              <span class="truncate text-[16px] font-bold text-[#f5efe6]" :title="champion?.name">
                {{ champion?.name ?? ("#" + match.me.championId) }}
              </span>
            </div>
            <div class="mt-1.5 truncate text-[#c2b7a7]" :title="queueText + ' · ' + new Date(match.gameCreationMs).toLocaleString()">
              <span v-if="match.queueId === 420 || match.queueId === 440">{{ match.queueId === 420 ? "单双" : "灵活" }} · </span>
              {{ durationText }} · {{ relTimeText }}
            </div>
          </div>
        </div>

        <div class="num whitespace-nowrap">
          <div class="font-tech flex items-center gap-1 text-[18px] font-bold text-[#f5efe6]">
            {{ match.me.kills }}
            <span class="text-[#a99e8e]">/</span>
            <span class="text-[#fda4af]">{{ match.me.deaths }}</span>
            <span class="text-[#a99e8e]">/</span>
            {{ match.me.assists }}
          </div>
          <div class="mt-1 text-[#c2b7a7]">{{ myKdaRatio }} · 参团 {{ myKpPct }}%</div>
        </div>

        <div class="loadout flex flex-col gap-1.5">
          <div class="flex items-center gap-[3px]">
            <div
              v-for="(itemId, idx) in match.me.items.slice(0, 7)"
              :key="idx"
              class="gear-slot relative grid shrink-0 place-items-center overflow-hidden border bg-[#1c1915]"
              :class="idx === 6 ? 'ml-0.5 border-[#d8b46a]/55' : itemId ? 'border-[#9a7b42]/45' : 'border-[#9a7b42]/20'"
              :title="matchesStore.itemMeta(itemId)?.name ?? (itemId ? '装备 #' + itemId : '空栏位')"
            >
              <span v-if="itemId" class="text-[#c2b7a7]">{{ matchesStore.itemMeta(itemId)?.name?.slice(0, 1) || '·' }}</span>
              <img
                v-if="itemId && matchesStore.itemMeta(itemId)?.iconUrl"
                :key="matchesStore.itemMeta(itemId)!.iconUrl"
                :src="matchesStore.itemMeta(itemId)!.iconUrl"
                alt=""
                loading="lazy"
                decoding="async"
                class="absolute inset-0 size-full bg-[#1c1915] object-cover"
                @error="hideBrokenImage"
              />
            </div>
          </div>
          <div class="flex items-center gap-[3px]">
            <div
              v-for="(url, idx) in spellIcons"
              :key="idx"
              class="gear-slot shrink-0 border border-[#9a7b42]/40 bg-[#1c1915]"
            >
              <img
                v-if="url"
                :key="url"
                :src="url"
                alt=""
                loading="lazy"
                decoding="async"
                class="size-full object-cover"
                @error="hideBrokenImage"
              />
            </div>
            <template v-if="isKiwi">
              <div
                v-for="id in augments"
                :key="id"
                class="gear-slot relative grid shrink-0 place-items-center overflow-hidden rounded-full border bg-[#1e1926]"
                :class="[augBorder(id), augRarityTextCls(id)]"
                :aria-label="augShortName(id)"
                @mouseenter="showAugTip(id, $event)"
                @mouseleave="hideAugTip(id)"
              >
                {{ augShortName(id).slice(0, 1) }}
                <img
                  v-if="matchesStore.augmentMeta(id)?.iconUrl"
                  :key="matchesStore.augmentMeta(id)!.iconUrl"
                  :src="matchesStore.augmentMeta(id)!.iconUrl"
                  :alt="augShortName(id)"
                  loading="lazy"
                  decoding="async"
                  class="absolute inset-0 size-full bg-[#1e1926] object-cover"
                  @error="hideBrokenImage"
                />
              </div>
            </template>
          </div>
        </div>

        <div class="flex min-w-0 max-w-[210px] flex-col gap-2">
          <div
            class="flex flex-col gap-0.5"
            :title="'对英雄总伤害：' + Math.round(safeNonNeg(match.me.damageToChampions)).toLocaleString() + '（队内占比 ' + myDamageSharePct + '%）'"
          >
            <div class="num flex items-center justify-between gap-1 text-[12px] leading-none">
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
            <div class="num flex items-center justify-between gap-1 text-[12px] leading-none">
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
        <div class="highlight flex min-w-0 justify-center">
          <span
            v-if="mvpPill"
            class="truncate px-1.5 py-0.5 font-bold"
            :class="mvpPill.cls"
            :title="mvpPill.title"
          >{{ mvpPill.label }}</span>
        </div>

        <div
          class="num text-right leading-tight"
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
            class="font-display text-[23px] font-bold leading-none"
            :class="singleMatchScoreColor(match.me.score?.finalScore)"
          >
            {{ formatSingleScore(match.me.score?.finalScore) }}
          </div>
          <div class="mt-1 whitespace-nowrap text-[12px] font-medium text-[#a99e8e]">
            {{ match.me.score ? match.me.score.matchGrade + " · " + match.me.score.dominantRole : "不计分" }}
          </div>
        </div>

        <ChevronDown
          class="h-4 w-4 shrink-0 text-[#a99e8e] transition-transform duration-150"
          :class="expanded ? 'rotate-180 text-[#f0d9a0]' : ''"
        />
      </div>
      <div v-if="expanded" class="border-t border-[#9a7b42]/25 bg-[#0e0c0a]/85 text-[13px]">
        <div
          v-if="detailPills.length"
          class="flex flex-wrap items-center gap-2 px-4 pt-2 text-[13px]"
        >
          <span
            v-for="pill in detailPills"
            :key="pill.key"
            class="px-1.5 py-0.5 font-semibold"
            :class="pill.cls"
            :title="pill.title"
          >{{ pill.label }}</span>
        </div>
        <div v-if="match.insights?.length" class="flex flex-wrap items-center gap-2 px-4 pt-2">
          <span class="text-[#d8b46a]">10 秒复盘</span>
          <span
            v-for="(ins, idx) in match.insights"
            :key="idx"
            class="border px-1.5 py-0.5"
            :class="insightChipCls(ins.tone)"
          >{{ ins.text }}</span>
        </div>
        <MatchDetailPanel class="mt-2" :match="match" :active-puuid="activePuuid" />
      </div>
    </div>
    <Teleport to="body">
      <div
        v-if="hoveredAugTip"
        role="tooltip"
        class="pointer-events-none fixed z-[9999] max-w-[280px] border bg-[#0b0a09] px-2.5 py-1.5 text-[12px] shadow-[0_8px_24px_rgba(0,0,0,0.72)]"
        :class="augTipBorderCls(hoveredAugTip.augId)"
        :style="{
          left: hoveredAugTip.left + 'px',
          top: hoveredAugTip.top + 'px',
          transform: hoveredAugTip.placeBelow ? 'translate(-50%, 0)' : 'translate(-50%, -100%)',
        }"
      >
        <div class="flex items-center gap-1.5 whitespace-nowrap">
          <span class="font-semibold" :class="augTipTitleCls(hoveredAugTip.augId)">
            {{ hoveredAugMeta?.name || ('海克斯强化 #' + hoveredAugTip.augId) }}
          </span>
          <span v-if="hoveredAugMeta?.levelZh" class="text-[#a99e8e]">
            {{ hoveredAugMeta.levelZh }}
          </span>
        </div>
        <div
          v-if="hoveredAugMeta?.tooltip"
          class="mt-1 whitespace-pre-line leading-relaxed text-[#c2b7a7]"
        >
          {{ hoveredAugMeta.tooltip }}
        </div>
      </div>
    </Teleport>
  </article>
</template>

<style scoped>
.match-summary {
  --slot: clamp(23px, 2.65cqw, 28px);
  display: grid;
  grid-template-columns: minmax(198px, 1.3fr) minmax(122px, 0.85fr) minmax(189px, 1.28fr)
    minmax(120px, 1fr) 48px 68px 15px;
  gap: clamp(9px, 1.25cqw, 22px);
  align-items: center;
  min-height: 90px;
  padding: 12px 14px 12px 18px;
  font-size: 12px;
}
.gear-slot {
  width: var(--slot);
  height: var(--slot);
}
.loadout > div:has(> :nth-child(8)) .gear-slot {
  width: min(var(--slot), calc((100% - 21px) / 8));
  height: auto;
  aspect-ratio: 1;
}
@container (width < 888px) {
  .match-summary {
    gap: 8px;
    padding-inline: 14px 10px;
  }
}
@container (width < 852px) {
  .match-summary {
    grid-template-columns: 1.3fr 1fr 1fr 68px 16px;
  }
  .loadout, .highlight {
    display: none;
  }
}
</style>
