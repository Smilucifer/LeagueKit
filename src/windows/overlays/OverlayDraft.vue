<script setup lang="ts">
import { computed } from "vue";
import { useOverlayLayout } from "@/composables/useOverlayLayout";
import { useOverlayHover } from "@/composables/useOverlayHover";
import { useLiveStore } from "@/stores/live";
import { useMatchesStore } from "@/stores/matches";
import { aggregateScoreColor, formatAggregateScore, tierBadge } from "@/lib/scoreTheme";
import PatchDeltaBadge from "@/components/PatchDeltaBadge.vue";
import type { HexHeroRankRow, LivePlayerCard } from "@/types/ipc";

const { layout } = useOverlayLayout();
const { hoveredTipId } = useOverlayHover(8);
const liveStore = useLiveStore();
const matchesStore = useMatchesStore();

const myTeam = computed(() => liveStore.myTeam);
const enemyTeam = computed(() => liveStore.enemyTeam);

// Strictly split two distinct ChampSelect overlay paradigms:
// 1. ARAM / KIWI (2400 / 3270 / 450) -> Zero-obstruction HexBox micro-badges anchored beneath cards / bench
// 2. Summoner's Rift Ranked / Normal (420 / 440 / 400 / 430 / 490) -> Role-based BP strip
const isKiwi = computed(() => {
  const qid = liveStore.game.queueId;
  return qid === 2400 || qid === 3270 || liveStore.game.queueFilter === "kiwi";
});

const isAramOrKiwi = computed(() => {
  const qid = liveStore.game.queueId;
  if (qid === 2400 || qid === 3270 || qid === 450) return true;
  if (qid === 420 || qid === 440 || qid === 400 || qid === 430 || qid === 490) return false;
  return liveStore.game.queueFilter === "kiwi" || liveStore.game.queueFilter === "aram";
});

const usingHighEloRatings = computed(() => {
  const pref = layout.value?.draftRatingSource ?? "highElo";
  return pref !== "hex101" && (matchesStore.hexData.highEloHeroes?.length ?? 0) >= 50;
});

const heroRankMap = computed(() => {
  const m = new Map<number, HexHeroRankRow>();
  const rows = usingHighEloRatings.value
    ? matchesStore.hexData.highEloHeroes ?? []
    : matchesStore.hexData.heroes;
  for (const h of rows) {
    m.set(h.championId, h);
  }
  return m;
});

const ratingSourceShortLabel = computed(() => {
  if (!isKiwi.value) return "大乱斗";
  if (usingHighEloRatings.value) {
    const v = matchesStore.hexData.highEloVersion;
    return v ? `全球高分 ${v}` : "全球高分";
  }
  return "海斗 101";
});

function heroGradeFromRow(row?: HexHeroRankRow): string {
  if (!row) return "—";
  if (row.grade && ["S", "A", "B", "C", "D"].includes(row.grade)) return row.grade;
  switch (row.tierLabel) {
    case "T0":
      return "S";
    case "T1":
      return "A";
    case "T2":
      return "B";
    case "T3":
      return "C";
    case "T4":
      return "D";
    default:
      return "B";
  }
}

function gradeBadgeCls(grade: string): string {
  switch (grade) {
    case "S":
      return "border-[#f5c97a]/85 bg-gradient-to-b from-[#f5c97a]/35 to-[#d97706]/30 text-[#fde68a] shadow-[0_0_12px_rgba(245,201,122,0.35)]";
    case "A":
      return "border-[#34d399]/75 bg-[#10b981]/24 text-[#6ee7b7]";
    case "B":
      return "border-[#38bdf8]/70 bg-[#0284c7]/24 text-[#7dd3fc]";
    case "C":
      return "border-[#fb923c]/70 bg-[#ea580c]/22 text-[#fdba74]";
    case "D":
      return "border-[#fb7185]/70 bg-[#e11d48]/22 text-[#fda4af]";
    default:
      return "border-white/20 bg-white/[0.08] text-[#94a3b8]";
  }
}

function gradeWinColor(grade: string, wr: number | null): string {
  if (wr !== null && wr >= 0.53) return "text-[#fde68a]";
  if (grade === "S") return "text-[#fde68a]";
  if (grade === "A") return "text-[#6ee7b7]";
  if (grade === "B") return "text-[#7dd3fc]";
  if (grade === "C") return "text-[#fdba74]";
  if (grade === "D") return "text-[#fda4af]";
  return "text-[#cbd5e1]";
}

interface CandidateHeroView {
  slotIndex: number;
  championId: number;
  name: string;
  iconUrl: string;
  grade: string;
  rank: number | null;
  winRate: number | null;
}

function buildHeroView(id: number, slotIndex: number): CandidateHeroView {
  const meta = matchesStore.championMeta(id);
  const r = heroRankMap.value.get(id);
  return {
    slotIndex,
    championId: id,
    name: meta?.name ?? `#${id}`,
    iconUrl: meta?.iconUrl ?? "",
    grade: heroGradeFromRow(r),
    rank: r && r.rank > 0 ? r.rank : null,
    winRate: r ? r.winRate : null,
  };
}

// Pre-pick «选择你的英雄» Champion Cards (exact left-to-right slot order from LCU / WinRT OCR!)
const prePickMode = computed(() => liveStore.game.localChampionId <= 0);

const offeredCardsInOrder = computed<CandidateHeroView[]>(() => {
  const ids = liveStore.game.offeredChampionIds || [];
  return ids.map((id, idx) => buildHeroView(id, idx));
});

const validOfferedCards = computed(() =>
  offeredCardsInOrder.value.filter((c) => c.championId > 0)
);

const bestOfferedChampId = computed<number | null>(() => {
  const valid = validOfferedCards.value.filter((c) => c.winRate !== null);
  if (valid.length === 0) return null;
  let best = valid[0];
  for (const c of valid) {
    if ((c.winRate ?? 0) > (best.winRate ?? 0)) best = c;
  }
  return best.championId;
});

// Exact 1:1 anchor positions DIRECTLY BENEATH each Riot Champion Card (measured on live 1920x1080 client)
// Zero overlap with card art, top bench bar, left teammates, bottom chat, or right LeagueAkari/window controls!
function cardBadgeStyle(slotIdx: number, totalCards: number): Record<string, string> {
  if (totalCards >= 3) {
    const lefts = ["25.6%", "42.5%", "59.5%"];
    return { left: lefts[slotIdx] ?? "42.5%", top: "67.8%", width: "14.9%" };
  }
  const lefts = ["34.1%", "51.0%"];
  return { left: lefts[slotIdx] ?? "34.1%", top: "67.8%", width: "14.9%" };
}

// Post-pick bench champions kept in EXACT Riot LCU slot order (slot 0..9) so each badge sits 1:1
// directly underneath its corresponding champion icon in the top bench bar!
const benchSlotsInOrder = computed<CandidateHeroView[]>(() => {
  const ids = (liveStore.game.benchChampionIds || []).slice(0, 10);
  return ids.map((id, idx) => buildHeroView(id, idx));
});

const bestBenchId = computed<number | null>(() => {
  const valid = benchSlotsInOrder.value.filter((h) => h.championId > 0 && h.winRate !== null);
  if (valid.length === 0) return null;
  let best = valid[0];
  for (const h of valid) {
    if ((h.winRate ?? 0) > (best.winRate ?? 0)) best = h;
  }
  return best.championId;
});

// Pixel-exact 1:1 anchor directly beneath Riot's 10 bench squares (measured on live 1920x1080 RCLIENT:
// Slot 0 = 527..601px, pitch = 88px, Slot 9 = 1319..1393px, bottom edge = 89px).
// Slightly wider pill (4.38% = 84px) centered horizontally on each 75px icon for larger legible text!
function benchSlotBadgeStyle(slotIdx: number): Record<string, string> {
  const iconCenterPct = (564.0 + slotIdx * 88.0) / 1920.0 * 100.0;
  const pillWidthPct = 4.38;
  return {
    left: `${(iconCenterPct - pillWidthPct / 2).toFixed(3)}%`,
    top: "8.45%",
    width: `${pillWidthPct}%`,
  };
}

const localChampView = computed<CandidateHeroView | null>(() => {
  const cid = liveStore.game.localChampionId;
  if (!cid || cid <= 0) return null;
  return buildHeroView(cid, 0);
});

const localBuild = computed(() => {
  const b = liveStore.heroBuild;
  const cid = liveStore.game.localChampionId;
  if (!b || cid <= 0 || b.championId !== cid) return null;
  return b;
});

const topHeroAugments = computed(() => {
  if (!isKiwi.value || !localBuild.value) return [];
  return localBuild.value.augments.slice(0, 3).map((a) => {
    const meta = matchesStore.augmentMeta(a.augmentId);
    return {
      augmentId: a.augmentId,
      name: meta?.name ?? `#${a.augmentId}`,
      iconUrl: meta?.iconUrl ?? "",
      grade: a.grade || "S",
    };
  });
});

function personalChampMem(championId: number) {
  const map = liveStore.game.personalChampionStats;
  if (!map || championId <= 0) return null;
  const mem = map[String(championId)];
  return mem && mem.games >= 3 ? mem : null;
}

const familiarHighlights = computed(() => {
  const all = [...liveStore.myTeam, ...liveStore.enemyTeam];
  return all
    .filter((c) => !c.isSelf && c.familiar && c.familiar.allyGames + c.familiar.enemyGames >= 2)
    .slice(0, 2);
});

const topSummonerSpells = computed(() => {
  const pair = localBuild.value?.summoners?.[0];
  if (!pair || pair.spellIds.length < 2) return [];
  return pair.spellIds
    .map((id) => ({
      id,
      iconUrl: matchesStore.summonerSpellIconUrl(id),
    }))
    .filter((sp): sp is { id: number; iconUrl: string } => Boolean(sp.iconUrl));
});

// KIWI / ARAM ChampSelect team composition gap check & bench fill badges
function classifyChampProfile(championId: number): { isTank: boolean; isAp: boolean; isAd: boolean } {
  const meta = matchesStore.championMeta(championId);
  const tags = meta?.tags ?? [];
  const isTank = tags.includes("Tank");
  const atk = meta?.attackRating ?? 0;
  const mag = meta?.magicRating ?? 0;
  const hasRatings = atk > 0 || mag > 0;

  if (hasRatings) {
    // Use DDragon official attack/magic ratings so AP assassins/fighters (Akali, Ekko, Fizz, Mordekaiser, etc.)
    // are not miscounted as physical damage, while pure tanks/supports (Leona, Nautilus) are not miscounted as AP carries.
    const isCarryClass =
      tags.includes("Mage") ||
      tags.includes("Assassin") ||
      tags.includes("Fighter") ||
      tags.includes("Marksman");
    const magicDominant = mag >= 6 && mag > atk;
    const physicalDominant = atk >= 6 && atk > mag;
    const hybridStrong = mag >= 6 && atk >= 6 && mag === atk;
    const isAp =
      (isCarryClass && (magicDominant || hybridStrong)) ||
      (tags.includes("Mage") && !physicalDominant);
    const isAd =
      (isCarryClass && (physicalDominant || hybridStrong)) ||
      (!magicDominant &&
        !tags.includes("Mage") &&
        (tags.includes("Marksman") || tags.includes("Fighter") || tags.includes("Assassin")));
    return { isTank, isAp, isAd };
  }

  // Fallback when cached DDragon meta has no ratings yet
  const isAp = tags.includes("Mage");
  const isAd =
    !isAp && (tags.includes("Marksman") || tags.includes("Fighter") || tags.includes("Assassin"));
  return { isTank, isAp, isAd };
}

const kiwiCompNeeds = computed(() => {
  if (!isAramOrKiwi.value) {
    return { needFrontline: false, needAd: false, needAp: false, alertText: "" };
  }
  let picked = 0;
  let tank = 0;
  let ap = 0;
  let ad = 0;
  for (const p of myTeam.value) {
    if (!p.championId || p.championId <= 0) continue;
    picked += 1;
    const prof = classifyChampProfile(p.championId);
    if (prof.isTank) tank += 1;
    if (prof.isAp) ap += 1;
    if (prof.isAd) ad += 1;
  }
  if (picked < 3) {
    return { needFrontline: false, needAd: false, needAp: false, alertText: "" };
  }
  const needFrontline = tank === 0;
  const needAd = ad === 0;
  const needAp = ap === 0;

  const benchNamesFor = (kind: "frontline" | "ad" | "ap"): string[] => {
    return benchSlotsInOrder.value
      .filter((h) => h.championId > 0 && ["S", "A", "B"].includes(h.grade))
      .filter((h) => {
        const prof = classifyChampProfile(h.championId);
        if (kind === "frontline") return prof.isTank;
        if (kind === "ad") return prof.isAd;
        return prof.isAp;
      })
      .sort((a, b) => (b.winRate ?? 0) - (a.winRate ?? 0))
      .slice(0, 2)
      .map((h) => h.name);
  };

  let alertText = "";
  if (needFrontline) {
    const names = benchNamesFor("frontline");
    alertText = names.length
      ? `🛡 我方 0 前排 · 备战席有「${names.join(" / ")}」可补位`
      : "🛡 我方偏脆 0 前排，注意留控或补坦";
  } else if (needAd) {
    const names = benchNamesFor("ad");
    alertText = names.length
      ? `⚔ 我方纯法伤 · 备战席有「${names.join(" / ")}」可补 AD`
      : "⚔ 我方偏全法伤，易被魔抗克制";
  } else if (needAp) {
    const names = benchNamesFor("ap");
    alertText = names.length
      ? `✨ 我方纯物理 · 备战席有「${names.join(" / ")}」可补 AP`
      : "✨ 我方偏全物理，建议补 AP 伤害";
  }
  return { needFrontline, needAd, needAp, alertText };
});

function benchFillBadge(h: CandidateHeroView): { label: string; cls: string } | null {
  if (h.championId <= 0 || !["S", "A", "B"].includes(h.grade)) return null;
  const prof = classifyChampProfile(h.championId);
  if (kiwiCompNeeds.value.needFrontline && prof.isTank) {
    return { label: "补前排", cls: "bg-[#0ea5e9] text-[#041b2c]" };
  }
  if (kiwiCompNeeds.value.needAd && prof.isAd) {
    return { label: "补AD", cls: "bg-[#f59e0b] text-[#1a1102]" };
  }
  if (kiwiCompNeeds.value.needAp && prof.isAp) {
    return { label: "补AP", cls: "bg-[#c084fc] text-[#1a0529]" };
  }
  return null;
}

// ========================
// Summoner's Rift Ranked Mode Helpers
// ========================
const POSITION_ORDER = ["top", "jungle", "middle", "bottom", "utility"] as const;

function positionZh(pos: string): string {
  switch ((pos || "").toLowerCase()) {
    case "top":
      return "上单";
    case "jungle":
      return "打野";
    case "middle":
    case "mid":
      return "中单";
    case "bottom":
    case "adc":
      return "下路";
    case "utility":
    case "support":
      return "辅助";
    default:
      return "补位";
  }
}

const orderedRiftMyTeam = computed<LivePlayerCard[]>(() => {
  const team = [...myTeam.value];
  const hasPos = team.some((p) => p.assignedPosition);
  if (!hasPos) return team.slice(0, 5);
  return team
    .sort((a, b) => {
      const ia = POSITION_ORDER.indexOf(a.assignedPosition.toLowerCase() as (typeof POSITION_ORDER)[number]);
      const ib = POSITION_ORDER.indexOf(b.assignedPosition.toLowerCase() as (typeof POSITION_ORDER)[number]);
      return (ia === -1 ? 99 : ia) - (ib === -1 ? 99 : ib);
    })
    .slice(0, 5);
});

const riftCompSummary = computed(() => {
  let ap = 0;
  let ad = 0;
  let tank = 0;
  let picked = 0;
  for (const p of myTeam.value) {
    if (!p.championId || p.championId <= 0) continue;
    picked += 1;
    const prof = classifyChampProfile(p.championId);
    if (prof.isTank) tank += 1;
    if (prof.isAp) ap += 1;
    if (prof.isAd) ad += 1;
  }
  const alerts: { text: string; cls: string }[] = [];
  if (picked >= 3 && ap === 0) {
    alerts.push({
      text: "⚠ 偏全物理，建议补 AP",
      cls: "border-[#f59e0b]/55 bg-[#f59e0b]/18 text-[#fde68a]",
    });
  } else if (picked >= 3 && ad === 0) {
    alerts.push({
      text: "⚠ 偏全法伤，易被魔抗克制",
      cls: "border-[#c084fc]/55 bg-[#a855f7]/18 text-[#e9d5ff]",
    });
  }
  if (picked >= 3 && tank === 0) {
    alerts.push({
      text: "🛡 缺少前排开团",
      cls: "border-[#38bdf8]/50 bg-[#0284c7]/18 text-[#7dd3fc]",
    });
  }
  if (picked >= 3 && alerts.length === 0) {
    alerts.push({
      text: `✓ 阵容均衡（前排 ${tank} · 法核 ${ap}）`,
      cls: "border-[#34d399]/45 bg-[#10b981]/16 text-[#6ee7b7]",
    });
  }
  return { alerts };
});

function champIcon(id: number): string {
  return matchesStore.championMeta(id)?.iconUrl ?? "";
}

function champName(id: number): string {
  return id > 0 ? (matchesStore.championMeta(id)?.name ?? `#${id}`) : "选人中";
}

function itemIcon(id: number): string {
  return matchesStore.itemMeta(id)?.iconUrl ?? "";
}

function premadeLetter(group: number | null): string {
  if (!group) return "";
  return String.fromCharCode(64 + ((group - 1) % 26) + 1);
}

function shortSkillTier(p: LivePlayerCard): { label: string; cls: string } {
  if (!p.evaluation || p.evaluation.sampleCount < 5) {
    return {
      label: p.isLoading ? "…" : "—",
      cls: "border-white/15 bg-white/[0.05] text-[#94a3b8]",
    };
  }
  return tierBadge(p.evaluation.mainTier, p.evaluation.confidence);
}
</script>

<template>
  <!-- 100% transparent root canvas anchored 1:1 over RCLIENT; unmounted outside ChampSelect -> zero hidden DOM/img -->
  <div
    v-if="liveStore.game.phase === 'ChampSelect'"
    class="pointer-events-none relative h-full w-full overflow-hidden bg-transparent select-none"
  >
    <!-- ======================================================================= -->
    <!-- MODE A: 海克斯大乱斗 (KIWI) & 极地大乱斗 (ARAM) — Zero-Obstruction HexBox -->
    <!-- ======================================================================= -->
    <template v-if="isAramOrKiwi">
      <!-- PHASE 1 (BEFORE PICKING 1st HERO): Floating HexBox Rating Pills DIRECTLY BENEATH each card! -->
      <template v-if="prePickMode">
        <template v-for="card in offeredCardsInOrder" :key="card.slotIndex">
          <div
            v-if="card.championId > 0"
            class="absolute flex items-center justify-between gap-2 rounded-xl border px-3 py-2 shadow-[0_8px_24px_rgba(0,0,0,0.78)]"
            :style="cardBadgeStyle(card.slotIndex, offeredCardsInOrder.length)"
            :class="[
              card.championId === bestOfferedChampId
                ? 'border-[#f5c97a]/90 bg-[#1a150b]/[0.96] ring-1 ring-[#f5c97a]/50'
                : 'border-white/20 bg-[#0c111b]/[0.95]',
              hoveredTipId === `draft-pre-${card.slotIndex}-${card.championId}` ? 'z-50' : 'z-10',
            ]"
          >
            <div class="flex items-center gap-2">
              <span
                class="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border text-[16px] font-black leading-none"
                :class="gradeBadgeCls(card.grade)"
              >
                {{ card.grade }}
              </span>
              <div class="leading-tight">
                <div class="flex items-center gap-1.5">
                  <span
                    class="num text-[17px] font-black leading-none"
                    :class="gradeWinColor(card.grade, card.winRate)"
                  >
                    {{ card.winRate !== null ? (card.winRate * 100).toFixed(1) + "%" : "—" }}
                  </span>
                  <PatchDeltaBadge
                    :tip-id="`draft-pre-${card.slotIndex}-${card.championId}`"
                    :note="liveStore.championPatchNote(card.championId)"
                    :patch-version="liveStore.patchNotes.patchVersion"
                    :published-at="liveStore.patchNotes.publishedAt"
                    :hovered-tip-id="hoveredTipId"
                    :align="
                      card.slotIndex === 0
                        ? 'left'
                        : card.slotIndex >= offeredCardsInOrder.length - 1
                          ? 'right'
                          : 'center'
                    "
                  />
                </div>
                <div class="num mt-0.5 text-[10.5px] text-[#94a3b8]">
                  {{ isKiwi ? "海斗胜率" : "乱斗胜率" }}
                  <template v-if="card.rank">· #{{ card.rank }}</template>
                </div>
                <div
                  v-if="personalChampMem(card.championId)"
                  class="num mt-0.5 inline-flex items-center gap-1 rounded border px-1 py-[1px] text-[9.5px] font-bold leading-none"
                  :class="
                    personalChampMem(card.championId)!.status === 'ace'
                      ? 'border-[#34d399]/55 bg-[#0b3d2e]/85 text-[#6ee7b7]'
                      : personalChampMem(card.championId)!.status === 'trap'
                        ? 'border-[#fb7185]/55 bg-[#4c1020]/85 text-[#fda4af]'
                        : 'border-white/15 bg-white/[0.06] text-[#cbd5e1]'
                  "
                >
                  <span>
                    {{
                      personalChampMem(card.championId)!.status === "ace"
                        ? "本人绝活"
                        : personalChampMem(card.championId)!.status === "trap"
                          ? "慎选"
                          : "本人"
                    }}
                  </span>
                  <span>{{ personalChampMem(card.championId)!.games }}场{{ Math.round(personalChampMem(card.championId)!.winRate * 100) }}%</span>
                </div>
              </div>
            </div>

            <span
              v-if="card.championId === bestOfferedChampId"
              class="shrink-0 rounded-md bg-[#f5c97a] px-2 py-1 text-[11px] font-black leading-none text-[#14110b]"
            >
              ★ 优先选
            </span>
          </div>
        </template>
      </template>

      <!-- PHASE 2 (AFTER PICKING): Pixel-exact 1:1 Bench Badges directly underneath each Riot bench slot icon! -->
      <template v-if="!prePickMode && benchSlotsInOrder.length > 0">
        <template v-for="h in benchSlotsInOrder" :key="`${h.slotIndex}-${h.championId}`">
          <div
            v-if="h.championId > 0"
            class="absolute flex flex-col items-center justify-center rounded-lg border px-1 py-1 shadow-[0_6px_18px_rgba(0,0,0,0.82)]"
            :style="benchSlotBadgeStyle(h.slotIndex)"
            :class="[
              h.championId === bestBenchId
                ? 'border-[#f5c97a]/90 bg-[#1e170b]/95 ring-1 ring-[#f5c97a]/55'
                : benchFillBadge(h)
                  ? 'border-[#38d9e8]/80 bg-[#091624]/95 ring-1 ring-[#38d9e8]/45'
                  : 'border-white/20 bg-[#090e17]/94',
              hoveredTipId === `draft-bench-${h.slotIndex}-${h.championId}` ? 'z-50' : 'z-10',
            ]"
          >
            <span
              v-if="benchFillBadge(h)"
              class="absolute -top-2.5 left-1/2 -translate-x-1/2 whitespace-nowrap rounded px-1 py-[0.5px] text-[8.5px] font-black leading-none shadow"
              :class="benchFillBadge(h)?.cls"
            >
              {{ benchFillBadge(h)?.label }}
            </span>
            <div class="flex items-center gap-1 leading-none">
              <span
                class="flex h-5 min-w-[20px] items-center justify-center rounded border px-1 text-[12.5px] font-black leading-none"
                :class="gradeBadgeCls(h.grade)"
              >
                {{ h.grade }}
              </span>
              <span
                v-if="h.championId === bestBenchId && benchSlotsInOrder.length > 1"
                class="text-[11px] font-black leading-none text-[#fde68a]"
              >
                ★
              </span>
              <PatchDeltaBadge
                :tip-id="`draft-bench-${h.slotIndex}-${h.championId}`"
                :note="liveStore.championPatchNote(h.championId)"
                :patch-version="liveStore.patchNotes.patchVersion"
                :published-at="liveStore.patchNotes.publishedAt"
                :hovered-tip-id="hoveredTipId"
                size="sm"
                :align="h.slotIndex <= 1 ? 'left' : h.slotIndex >= 8 ? 'right' : 'center'"
              />
            </div>
            <span
              class="num mt-1 text-[13.5px] font-black leading-none tracking-tight"
              :class="gradeWinColor(h.grade, h.winRate)"
            >
              {{ h.winRate !== null ? (h.winRate * 100).toFixed(1) + "%" : "—" }}
            </span>
            <span
              v-if="personalChampMem(h.championId)"
              class="num mt-0.5 rounded px-1 py-[0.5px] text-[8.5px] font-bold leading-none"
              :class="
                personalChampMem(h.championId)!.status === 'ace'
                  ? 'bg-[#0b3d2e]/90 text-[#6ee7b7]'
                  : personalChampMem(h.championId)!.status === 'trap'
                    ? 'bg-[#4c1020]/90 text-[#fda4af]'
                    : 'bg-white/[0.08] text-[#cbd5e1]'
              "
            >
              我{{ personalChampMem(h.championId)!.games }}场{{ Math.round(personalChampMem(h.championId)!.winRate * 100) }}%
            </span>
          </div>
        </template>
      </template>

      <!-- COMPACT CURRENT HERO QUICK INTEL (Post-pick ONLY, tucked neatly in empty lower-left above chat; NEVER touches right edge!) -->
      <div
        v-if="!prePickMode && localChampView"
        class="absolute bottom-[13.5%] left-[1.0%] w-[23.5%] rounded-xl border border-[#38d9e8]/45 bg-[#090e17]/95 p-3 shadow-2xl"
      >
        <div class="flex items-center justify-between gap-2 border-b border-white/10 pb-2">
          <div class="flex min-w-0 items-center gap-2">
            <img
              v-if="localChampView.iconUrl"
              :src="localChampView.iconUrl"
              :alt="localChampView.name"
              decoding="async"
              width="32"
              height="32"
              class="h-8 w-8 shrink-0 rounded-lg border border-[#38d9e8]/55 object-cover"
            />
            <div class="min-w-0 leading-tight">
              <div class="truncate text-[14px] font-bold text-white">{{ localChampView.name }}</div>
              <div class="num text-[11px] text-[#94a3b8]">
                <template v-if="localChampView.rank">#{{ localChampView.rank }} · </template>{{ ratingSourceShortLabel }}
              </div>
            </div>
          </div>
          <div class="flex shrink-0 items-center gap-1.5">
            <span
              class="flex h-7 w-7 items-center justify-center rounded-md border text-[14px] font-black"
              :class="gradeBadgeCls(localChampView.grade)"
            >
              {{ localChampView.grade }}
            </span>
            <span
              class="num text-[15px] font-black"
              :class="gradeWinColor(localChampView.grade, localChampView.winRate)"
            >
              {{ localChampView.winRate !== null ? (localChampView.winRate * 100).toFixed(1) + "%" : "—" }}
            </span>
            <PatchDeltaBadge
              :tip-id="`draft-local-${localChampView.championId}`"
              :note="liveStore.championPatchNote(localChampView.championId)"
              :patch-version="liveStore.patchNotes.patchVersion"
              :published-at="liveStore.patchNotes.publishedAt"
              :hovered-tip-id="hoveredTipId"
              align="left"
              placement="top"
            />
          </div>
        </div>

        <div v-if="localBuild" class="mt-2 flex flex-col gap-1.5 text-[12px]">
          <div v-if="localBuild.skills.length || topSummonerSpells.length" class="flex items-center justify-between gap-1.5">
            <span class="text-[#94a3b8]">{{ topSummonerSpells.length ? "加点 / 技能" : "加点" }}</span>
            <div class="flex items-center gap-1.5">
              <span
                v-if="localBuild.guide?.skillMainLabel"
                class="rounded border border-[#38d9e8]/50 bg-[#38d9e8]/15 px-1.5 py-[1px] text-[11px] font-black leading-none text-[#7dd3fc]"
              >
                {{ localBuild.guide.skillMainLabel }}
              </span>
              <span v-if="localBuild.skills.length" class="num font-bold text-[#cbd5e1]">{{ localBuild.skills[0].qwe.join(" > ") }}</span>
              <div v-if="topSummonerSpells.length" class="flex items-center gap-0.5 pl-0.5">
                <img
                  v-for="sp in topSummonerSpells"
                  :key="sp.id"
                  :src="sp.iconUrl"
                  alt=""
                  decoding="async"
                  width="18"
                  height="18"
                  class="h-[18px] w-[18px] rounded border border-white/25 object-cover"
                />
              </div>
              <span
                v-if="localBuild.guide?.isCurated"
                class="rounded border border-[#f5c97a]/50 bg-[#f5c97a]/15 px-1 py-[1px] text-[9.5px] font-bold leading-none text-[#fde68a]"
              >
                精修
              </span>
            </div>
          </div>
          <div v-if="localBuild.core.length" class="flex items-center justify-between gap-2">
            <span class="text-[#94a3b8]">核心</span>
            <div class="flex items-center gap-1">
              <template v-for="iid in localBuild.core[0].itemIds.slice(0, 3)" :key="iid">
                <img
                  v-if="itemIcon(iid)"
                  :src="itemIcon(iid)"
                  alt=""
                  decoding="async"
                  width="24"
                  height="24"
                  class="h-6 w-6 rounded border border-white/15 object-cover"
                />
              </template>
            </div>
          </div>
          <div
            v-if="kiwiCompNeeds.alertText"
            class="mt-0.5 rounded-lg border border-[#38bdf8]/45 bg-[#0284c7]/18 px-2 py-1 text-[10.5px] font-bold leading-tight text-[#bae6fd]"
          >
            {{ kiwiCompNeeds.alertText }}
          </div>
          <div
            v-if="localBuild.guide?.playTip || localBuild.guide?.skillReason"
            class="mt-0.5 rounded-lg border border-[#f5c97a]/30 bg-[#f5c97a]/[0.08] px-2 py-1.5 text-[10.5px] leading-[1.38] text-[#e2e8f0]"
          >
            <span class="font-extrabold text-[#fde68a]">海斗要点：</span>
            <span>{{ localBuild.guide?.playTip || localBuild.guide?.skillReason }}</span>
          </div>
          <div v-if="isKiwi && topHeroAugments.length" class="mt-0.5 flex flex-wrap gap-1.5 border-t border-white/8 pt-1.5">
            <span
              v-for="aug in topHeroAugments"
              :key="aug.augmentId"
              class="inline-flex items-center gap-1 rounded bg-white/[0.07] px-1.5 py-0.5 text-[11.5px] font-medium text-[#fde68a]"
            >
              <img v-if="aug.iconUrl" :src="aug.iconUrl" alt="" decoding="async" width="16" height="16" class="h-4 w-4 rounded object-cover" />
              {{ aug.name }}
            </span>
          </div>
          <div
            v-if="familiarHighlights.length"
            class="mt-1 flex flex-col gap-1 border-t border-white/8 pt-1.5 text-[10.5px]"
          >
            <div
              v-for="fc in familiarHighlights"
              :key="fc.puuid"
              class="flex items-center justify-between gap-1.5 rounded border px-1.5 py-1"
              :class="
                fc.familiar!.allyGames >= fc.familiar!.enemyGames
                  ? 'border-[#5eead4]/30 bg-[#5eead4]/[0.07]'
                  : 'border-[#fb7185]/35 bg-[#fb7185]/[0.08]'
              "
            >
              <span class="truncate font-semibold text-[#e2e8f0]">
                熟人 {{ fc.gameName }}
                <template v-if="fc.playerNote"> · {{ fc.playerNote }}</template>
              </span>
              <span
                class="num shrink-0 font-bold"
                :class="fc.familiar!.allyGames >= fc.familiar!.enemyGames ? 'text-[#5eead4]' : 'text-[#fda4af]'"
              >
                <template v-if="fc.familiar!.allyGames >= fc.familiar!.enemyGames">
                  同队{{ fc.familiar!.allyGames }}场{{ fc.familiar!.allyWins }}胜
                </template>
                <template v-else>
                  对手{{ fc.familiar!.enemyGames }}场{{ fc.familiar!.enemyWins }}胜
                </template>
              </span>
            </div>
          </div>
        </div>
      </div>
    </template>

    <!-- ======================================================================= -->
    <!-- MODE B: 召唤师峡谷排位 / 匹配 (420/440/400/430/490) — 无遮挡 BP 紧凑条    -->
    <!-- ======================================================================= -->
    <template v-else>
      <div
        v-if="orderedRiftMyTeam.length > 0"
        class="absolute left-[22%] right-[22%] top-[8.8%] rounded-xl border border-[#38bdf8]/45 bg-[#090e17]/94 px-2.5 py-1.5 shadow-2xl"
      >
        <div class="mb-1 flex items-center justify-between gap-2">
          <div class="flex min-w-0 items-center gap-1.5">
            <span class="shrink-0 rounded bg-[#0284c7]/25 px-1.5 py-0.5 text-[11px] font-extrabold text-[#7dd3fc]">
              峡谷 BP
            </span>
            <span
              v-for="(al, i) in riftCompSummary.alerts"
              :key="i"
              class="rounded border px-1.5 py-0.5 text-[10.5px] font-semibold leading-none"
              :class="al.cls"
            >
              {{ al.text }}
            </span>
          </div>
          <span class="num shrink-0 text-[10.5px] text-[#94a3b8]">{{ layout.toggleSideHotkey }} 显隐</span>
        </div>

        <div class="grid grid-cols-5 gap-1.5">
          <div
            v-for="(p, idx) in orderedRiftMyTeam"
            :key="p.puuid || idx"
            class="flex flex-col gap-0.5 rounded-lg border px-1.5 py-1"
            :class="p.isSelf ? 'border-[#5eead4]/60 bg-[#0e2024]/92' : 'border-white/10 bg-[#111826]/90'"
          >
            <div class="flex items-center justify-between gap-1 text-[10px]">
              <span class="font-bold text-[#7dd3fc]">{{ positionZh(p.assignedPosition) }}</span>
              <div class="flex items-center gap-0.5">
                <span v-if="p.premadeGroup" class="rounded bg-[#a855f7]/30 px-1 font-bold text-[#e9d5ff]">
                  {{ premadeLetter(p.premadeGroup) }}
                </span>
                <span v-if="p.evaluation?.flashAudit.suspicious" class="font-bold text-[#fcd34d]">⚡</span>
              </div>
            </div>
            <div class="truncate text-[11px] font-semibold text-white">
              {{ p.gameName || "队友" + (idx + 1) }}
            </div>
            <div class="flex items-center justify-between gap-1">
              <span class="rounded border px-1 text-[9.5px] font-bold leading-tight" :class="shortSkillTier(p).cls">
                {{ shortSkillTier(p).label.slice(0, 1) }}
              </span>
              <span
                v-if="p.evaluation && p.evaluation.sampleCount >= 5"
                class="num text-[11px] font-bold"
                :class="aggregateScoreColor(p.evaluation.shrunkScore)"
              >
                {{ formatAggregateScore(p.evaluation.shrunkScore) }}
              </span>
              <span v-else class="truncate text-[10px] text-[#94a3b8]">
                {{ p.cachedRankedTier || champName(p.championId) }}
              </span>
            </div>
          </div>
        </div>

        <div
          v-if="enemyTeam.some((e) => e.championId > 0)"
          class="mt-1 flex items-center gap-1.5 border-t border-white/8 pt-1 text-[10.5px] text-[#fda4af]"
        >
          <span class="font-semibold">敌方已选</span>
          <template v-for="(e, idx) in enemyTeam" :key="idx">
            <img
              v-if="e.championId > 0 && champIcon(e.championId)"
              :src="champIcon(e.championId)"
              :alt="champName(e.championId)"
              decoding="async"
              width="16"
              height="16"
              class="h-4 w-4 rounded border border-[#fb7185]/45 object-cover"
            />
          </template>
        </div>
      </div>
    </template>
  </div>
</template>
