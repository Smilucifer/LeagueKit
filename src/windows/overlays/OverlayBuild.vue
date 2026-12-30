<script setup lang="ts">
import { ownedAugments } from "@/lib/augmentLoadout";
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import SideHotkeyHint from "@/components/SideHotkeyHint.vue";
import { useOverlayLayout } from "@/composables/useOverlayLayout";
import { useLiveStore } from "@/stores/live";
import { useMatchesStore } from "@/stores/matches";
import { normalizeItemId, useDDragonHelpers } from "@/lib/ddragonHelpers";
import {
  BOOT_BASE_IDS,
  STARTER_BASE_IDS,
  augmentRarityBorderCls,
  isAugmentAdvisory,
  itemFitsArchetypeFrontend,
  pct,
  threatTagCls,
  urgencyScore,
} from "@/lib/buildStyleMap";
import BuildAdvisorySection from "./build/BuildAdvisorySection.vue";
import BuildNextGoalFooter from "./build/BuildNextGoalFooter.vue";
import { fitBuildRows } from "./build/fitBuildRows";
import type { BuildAdvisory } from "@/types/ipc";

const { layout, previewActive, sideHotkey } = useOverlayLayout("build");
const liveStore = useLiveStore();
const matchesStore = useMatchesStore();
const { itemMeta: resolveItemMeta, itemIcon, itemName } = useDDragonHelpers();

const shouldRender = computed(
  () =>
    layout.value.build.enabled &&
    (previewActive.value ||
      liveStore.client.connected ||
      liveStore.game.phase === "InProgress")
);

// Protect HUD legibility over bright game VFX: gently clamp opacity to [0.92, 0.98]
const safeOpacity = computed(() => {
  const raw = typeof layout.value?.opacity === "number" ? layout.value.opacity : 0.96;
  const clamped = Math.max(0, Math.min(1, raw));
  return Number((0.92 + clamped * 0.06).toFixed(3));
});

// Store both exact IDs and base IDs (iid % 10000) for Arena/KIWI item variant matching
// Stabilize Set reference across 1Hz gold ticks when owned items have not changed
let prevOwnedKey = "";
let prevOwnedSet = new Set<number>();
const ownedSet = computed(() => {
  const rawIds = liveStore.client.ownedItemIds || [];
  const key = rawIds.join(",");
  if (key === prevOwnedKey) return prevOwnedSet;
  const set = new Set<number>();
  for (const rawId of rawIds) {
    if (rawId > 0) {
      set.add(rawId);
      set.add(rawId % 10000);
    }
  }
  prevOwnedKey = key;
  prevOwnedSet = set;
  return set;
});

function isItemOwned(iid: number): boolean {
  if (!iid || iid <= 0) return false;
  return ownedSet.value.has(iid) || ownedSet.value.has(iid % 10000);
}

const champId = computed(
  () => liveStore.client.activeChampionId || liveStore.game.localChampionId || 0
);

const champMeta = computed(() =>
  champId.value > 0 ? matchesStore.championMeta(champId.value) : null
);

const champTitle = computed(() => {
  if (!champId.value) return "实时出装";
  return champMeta.value?.name ?? `英雄 #${champId.value}`;
});

const build = computed(() => {
  const b = liveStore.heroBuild;
  if (!b) return null;
  if (champId.value > 0 && b.championId !== champId.value) return null;
  return b;
});

const tactics = computed(() => liveStore.client.tactics);

const archetypeNote = computed(() => {
  const raw = tactics.value?.selfArchetypeLabel?.trim() ?? "";
  if (!raw) return champId.value ? "实时出装" : "";
  return raw.includes("·") ? raw.split("·")[1]?.trim() || raw : raw;
});

let prevPickedKey = "";
let prevPickedBadges: Array<{ id: number; name: string; level: string; iconUrl: string }> = [];
const pickedAugmentBadges = computed(() => {
  const ids = liveStore.client.pickedAugments || [];
  const catVer = matchesStore.hexData.fetchedAtMs;
  const key = `${catVer}|${ids.join(",")}`;
  if (key === prevPickedKey) return prevPickedBadges;
  const result: Array<{ id: number; name: string; level: string; iconUrl: string }> = [];
  for (const aid of ownedAugments(ids)) {
    const meta = matchesStore.augmentMeta(aid);
    result.push({
      id: aid,
      name: meta?.name ?? `强化 #${aid}`,
      level: meta?.level ?? "",
      iconUrl: meta?.smallIconUrl || meta?.iconUrl || "",
    });
  }
  prevPickedKey = key;
  prevPickedBadges = result;
  return result;
});

const isDead = computed(() => Boolean(liveStore.client.connected && liveStore.client.isDead));
const pendingTransmute = computed(() => {
  const { pendingTransmutes, pendingAugmentCount } = liveStore.client;
  if (!pendingTransmutes?.length) return "";
  return pendingAugmentCount ? `质变待补 ${pendingAugmentCount} 个` : "质变待补";
});
const badgeCount = computed(() => pickedAugmentBadges.value.length);

const deathAuditCount = computed(() => liveStore.client.deathAuditCount ?? 0);

const threatTags = computed(() => (tactics.value?.threatTags ?? []).slice(0, 4));

// Section A: Augment-Linked Synergy Advisories (pin destiny_weapon first)
let prevAugAdvKey = "";
let prevAugAdvList: BuildAdvisory[] = [];
const augmentAdvisories = computed<BuildAdvisory[]>(() => {
  const all = (liveStore.client.buildAdvisories || []).filter(isAugmentAdvisory);
  const sorted = [...all].sort((a, b) => {
    const aDest = a.kind === "destiny_weapon" && !a.satisfied ? 0 : 1;
    const bDest = b.kind === "destiny_weapon" && !b.satisfied ? 0 : 1;
    if (aDest !== bDest) return aDest - bDest;
    return Number(a.satisfied) - Number(b.satisfied);
  });
  const out = sorted.slice(0, 2);
  const key = out
    .map(
      (a) =>
        `${a.id}\0${a.kind}\0${a.satisfied}\0${a.urgency ?? ""}\0${a.triggerSource ?? ""}\0${a.title}\0${a.detail}\0${a.itemIds.join(".")}`
    )
    .join("|");
  if (key === prevAugAdvKey) return prevAugAdvList;
  prevAugAdvKey = key;
  prevAugAdvList = out;
  return out;
});

// Section B: Enemy-Equipment Counter Advisories (up to 3 unsatisfied, or 1 satisfied fallback)
let prevCounterAdvKey = "";
let prevCounterAdvList: BuildAdvisory[] = [];
const counterAdvisories = computed<BuildAdvisory[]>(() => {
  const all = (liveStore.client.buildAdvisories || []).filter((a) => !isAugmentAdvisory(a));
  const pending = all
    .filter((a) => !a.satisfied)
    .sort((a, b) => urgencyScore(a.urgency) - urgencyScore(b.urgency));
  const out = pending.length > 0 ? pending.slice(0, 3) : all.slice(0, 1);
  const key = out
    .map(
      (a) =>
        `${a.id}\0${a.kind}\0${a.satisfied}\0${a.urgency ?? ""}\0${a.triggerSource ?? ""}\0${a.title}\0${a.detail}\0${a.itemIds.join(".")}`
    )
    .join("|");
  if (key === prevCounterAdvKey) return prevCounterAdvList;
  prevCounterAdvKey = key;
  prevCounterAdvList = out;
  return out;
});

const totalAdvisoryCount = computed(
  () => augmentAdvisories.value.length + counterAdvisories.value.length
);

const isDense = computed(
  () => totalAdvisoryCount.value + (pendingTransmute.value ? 1 : 0) >= (isDead.value ? 2 : 3)
);

// Section C: Full Progression Data
const topSkill = computed(() => build.value?.skills?.[0] ?? null);
const heroGuide = computed(() => build.value?.guide ?? null);
const skillMainLabel = computed(() => {
  if (heroGuide.value?.skillMainLabel) return heroGuide.value.skillMainLabel;
  const qwe = topSkill.value?.qwe;
  if (!qwe || qwe.length === 0) return "";
  return qwe.length >= 2 ? `主${qwe[0]}副${qwe[1]}` : `主${qwe[0]}`;
});
const hasGuideInsights = computed(() =>
  Boolean(heroGuide.value && (heroGuide.value.skillReason || heroGuide.value.playTip || heroGuide.value.avoidTip))
);
const collapseGuideInsights = computed(
  () =>
    isDense.value ||
    totalAdvisoryCount.value >= 2 ||
    (Boolean(archetypeSwitchNotice.value) && totalAdvisoryCount.value >= 1)
);
const compactGuideLine = computed<{ tag: string; text: string; tagCls: string } | null>(() => {
  const g = heroGuide.value;
  if (!g) return null;
  if (g.avoidTip) {
    return {
      tag: "避坑",
      text: g.avoidTip,
      tagCls: "border-[#fb7185]/45 bg-[#f43f5e]/18 text-[#fda4af]",
    };
  }
  if (g.skillReason) {
    return {
      tag: "加点",
      text: g.skillReason,
      tagCls: "border-[#38bdf8]/40 bg-[#38bdf8]/18 text-[#7dd3fc]",
    };
  }
  if (g.playTip) {
    return {
      tag: "打法",
      text: g.playTip,
      tagCls: "border-[#f5c97a]/40 bg-[#f5c97a]/16 text-[#fde68a]",
    };
  }
  return null;
});

const starterItems = computed<Array<{ id: number; count: number }>>(() => {
  const rawIds = build.value?.starter?.[0]?.itemIds ?? [];
  const counts = new Map<number, number>();
  const order: number[] = [];
  for (const id of rawIds) {
    if (!id || id <= 0) continue;
    if (!counts.has(id)) {
      counts.set(id, 1);
      order.push(id);
    } else {
      counts.set(id, (counts.get(id) ?? 1) + 1);
    }
  }
  return order.slice(0, 3).map((id) => ({ id, count: counts.get(id) ?? 1 }));
});

const bootIds = computed<number[]>(() => {
  const seen = new Set<number>();
  const out: number[] = [];
  for (const row of build.value?.boots ?? []) {
    const id = row.itemIds[0];
    if (typeof id !== "number" || id <= 0) continue;
    const base = normalizeItemId(id);
    if (seen.has(base)) continue;
    seen.add(base);
    out.push(id);
    if (out.length >= 3) break;
  }
  return out;
});

const buildArchetypes = computed(() => build.value?.buildArchetypes ?? []);

const activeArchetypeKey = computed<string | null>(() => {
  const list = buildArchetypes.value;
  if (list.length < 2) return null;
  // Single source of truth: trust backend dynamic item/augment archetype resolution
  const backendKey = liveStore.client.activeArchetypeKey;
  if (backendKey && list.some((a) => a.key === backendKey)) {
    return backendKey;
  }
  // Fallback before first live client tick: highest high-Elo win-rate archetype
  return list[0].key;
});

const activeArchetype = computed(() => {
  const archs = buildArchetypes.value;
  if (archs.length < 2 || !activeArchetypeKey.value) return null;
  return archs.find((a) => a.key === activeArchetypeKey.value) ?? null;
});

const isPivotedArchetype = computed(() =>
  Boolean(
    activeArchetype.value &&
      buildArchetypes.value[0] &&
      activeArchetype.value.key !== buildArchetypes.value[0].key
  )
);

// Keep pill strip to 3 items (no line-wrap risk) while guaranteeing the active 4th archetype is visible
const visibleArchetypes = computed(() => {
  const list = buildArchetypes.value;
  if (list.length <= 3) return list;
  const activeIdx = activeArchetypeKey.value
    ? list.findIndex((a) => a.key === activeArchetypeKey.value)
    : -1;
  if (activeIdx >= 3) {
    return [list[0], list[1], list[activeIdx]];
  }
  return list.slice(0, 3);
});

const archetypeSwitchNotice = computed<string | null>(() => {
  const notice = liveStore.client.archetypeSwitchNotice;
  return notice && notice.trim().length > 0 ? notice : null;
});

const coreRoutes = computed(() => {
  if (activeArchetype.value && activeArchetype.value.core.length > 0) {
    return activeArchetype.value.core.slice(0, 2);
  }
  return (build.value?.core ?? []).slice(0, 2);
});

const topFullBuildWinRate = computed<number | null>(() => {
  const rows = build.value?.situational ?? [];
  const fullRow = rows.find((r) => r.itemIds.length >= 4 && r.winRate !== null && r.winRate > 0);
  if (fullRow?.winRate) return fullRow.winRate;
  const fallback = rows[0]?.winRate ?? null;
  return fallback !== null && fallback > 0 ? fallback : null;
});

// Extract ALL unique non-boot, non-starter, non-top-core-duplicate late-game items into a 6-item pool
const situationalPoolIds = computed<number[]>(() => {
  const b = build.value;
  if (!b) return [];

  const excludedBoots = new Set<number>(BOOT_BASE_IDS);
  for (const row of b.boots) {
    for (const id of row.itemIds) {
      if (id > 0) excludedBoots.add(normalizeItemId(id));
    }
  }

  const excludedStarters = new Set<number>(STARTER_BASE_IDS);
  for (const row of b.starter) {
    for (const id of row.itemIds) {
      if (id <= 0) continue;
      const meta = resolveItemMeta(id);
      if (!meta || meta.goldTotal === 0 || meta.goldTotal < 2200) {
        excludedStarters.add(normalizeItemId(id));
      }
    }
  }

  const topCoreBases = new Set<number>();
  for (const id of coreRoutes.value[0]?.itemIds ?? b.core[0]?.itemIds ?? []) {
    if (id > 0) topCoreBases.add(normalizeItemId(id));
  }

  const isBootOrStarter = (id: number): boolean => {
    const base = normalizeItemId(id);
    if (excludedBoots.has(base) || excludedStarters.has(base)) return true;
    const meta = resolveItemMeta(id);
    if (!meta) return false;
    if (meta.tags?.includes("Boots")) return true;
    if (meta.goldTotal > 0 && meta.goldTotal < 1800) return true;
    return false;
  };

  const seen = new Set<number>();
  const pool: number[] = [];

  const tryPush = (id: number, skipTopCore: boolean) => {
    if (!id || id <= 0 || pool.length >= 6) return;
    if (isBootOrStarter(id)) return;
    const base = normalizeItemId(id);
    if (skipTopCore && topCoreBases.has(base)) return;
    if (seen.has(base)) return;
    seen.add(base);
    pool.push(id);
  };

  const arch = activeArchetype.value;
  const isPivoted = isPivotedArchetype.value;
  const itemFitsArch = (id: number, archKey: string): boolean =>
    itemFitsArchetypeFrontend(id, archKey, resolveItemMeta(id));

  if (isPivoted && arch) {
    // Pivoted Pass 0: Remaining high-Elo core variants inside the pivoted archetype itself
    for (const row of arch.core.slice(1)) {
      for (const id of row.itemIds) {
        tryPush(id, true);
      }
    }
    // Pivoted Pass 1: Strictly archetype-aligned picks from situational / first-item / core pools
    // Never leak default-archetype items (e.g. Moonstone into pivoted AP Karma)
    for (const row of [...b.situational, ...b.firstItems, ...b.core]) {
      for (const id of row.itemIds) {
        if (itemFitsArch(id, arch.key)) {
          tryPush(id, true);
        }
      }
    }
    return pool.slice(0, 6);
  }

  // Pass 1: Full 6-item builds / high-Elo single items (sorted by winRate desc)
  for (const row of b.situational) {
    for (const id of row.itemIds) {
      tryPush(id, true);
    }
  }
  // Pass 2: Remaining alternative core routes
  for (const row of (arch?.core ?? coreRoutes.value).slice(1)) {
    for (const id of row.itemIds) {
      tryPush(id, true);
    }
  }
  for (const row of b.core.slice(1)) {
    for (const id of row.itemIds) {
      tryPush(id, true);
    }
  }
  // Pass 3: Popular first-item pivots
  for (const row of b.firstItems) {
    for (const id of row.itemIds) {
      tryPush(id, true);
    }
  }
  // Pass 4: Fallback if fewer than 6 items (allow core overlap from full builds, still no boots/starters)
  if (pool.length < 6) {
    for (const row of b.situational) {
      for (const id of row.itemIds) {
        tryPush(id, false);
      }
    }
  }

  return pool.slice(0, 6);
});

const hasStarterRow = computed(() => Boolean(topSkill.value || starterItems.value.length || bootIds.value.length));
const hasBuildContent = computed(() =>
  Boolean(hasStarterRow.value || coreRoutes.value.length || situationalPoolIds.value.length)
);

const frame = ref<HTMLElement>();
let hiddenRows: HTMLElement[] = [];
function fitRows() {
  // An optional row can become pinned, e.g. when a death audit starts.
  // Restore the original elements even if Vue has changed their priority.
  for (const row of hiddenRows) row.hidden = false;
  hiddenRows = frame.value ? fitBuildRows(frame.value) : [];
}

// Only size-affecting updates should measure the click-through HUD. Gold ticks
// update the footer in place and do not change the available vertical space.
watch([
  frame, sideHotkey, build, isDead, augmentAdvisories, counterAdvisories,
  activeArchetypeKey, archetypeSwitchNotice, archetypeNote, pickedAugmentBadges, pendingTransmute,
  () => matchesStore.ddragon,
  () => tactics.value?.enemyDamageHint,
  () => threatTags.value.join("|"),
  () => liveStore.client.statWarnings?.length,
  () => liveStore.client.connected,
  () => liveStore.client.nextItemGoal?.itemId,
  () => Boolean(liveStore.client.nextItemGoal?.iconUrl),
  () => Boolean(situationalPoolIds.value.length),
], fitRows, { flush: "post" });
onMounted(() => window.addEventListener("resize", fitRows));
onUnmounted(() => window.removeEventListener("resize", fitRows));
</script>

<template>
  <!-- Near-opaque Obsidian Hextech Right-Side Build HUD -->
  <div
    v-if="shouldRender"
    class="hex-hud-shell flex max-h-full w-full flex-col overflow-hidden rounded-lg border bg-[#11100e]/[0.96] shadow-[inset_0_1px_0_rgba(255,255,255,0.09)]"
    :class="[
      isDead ? 'border-[#f59e0b]/65' : 'border-[#d4a853]/45',
      previewActive ? 'h-full' : 'h-auto',
    ]"
    :style="safeOpacity < 0.975 ? { opacity: safeOpacity } : undefined"
  >
    <!-- Top 2px Hextech Status Light Bar -->
    <div
      class="h-[2px] w-full shrink-0"
      :class="
        isDead
          ? 'bg-gradient-to-r from-[#be123c] via-[#f59e0b] to-[#fef08a]'
          : 'bg-gradient-to-r from-[#b88224] via-[#f5c97a] to-[#38d9e8]/80'
      "
    />

    <!-- Inner Frame -->
    <div
      ref="frame"
      class="build-frame flex grow shrink-0 flex-col px-2.5 pt-1.5 pb-1.5"
      :class="isDense ? 'gap-1' : 'gap-1.5'"
    >
      <!-- 1. Header: Champion Badge + Live Archetype + Picked Augments + Hotkey -->
      <header class="flex shrink-0 flex-wrap items-center gap-x-1 gap-y-0.5 border-b border-white/[0.09] pb-1">
        <div class="flex min-w-[74px] flex-1 items-center gap-1.5">
          <div
            v-if="champMeta?.iconUrl"
            class="h-5 w-5 shrink-0 overflow-hidden rounded-md border border-[#f5c97a]/70 bg-[#1a150c]"
          >
            <img
              :src="champMeta.iconUrl"
              :alt="champTitle"
              decoding="async"
              width="20"
              height="20"
              class="h-full w-full object-cover"
            />
          </div>
          <span
            class="truncate rounded-md border border-[#f5c97a]/60 bg-gradient-to-r from-[#3a2a10] to-[#231a0b] px-1.5 py-[2.5px] text-[13px] font-extrabold leading-tight text-[#fef08a]"
          >
            {{ champTitle }}
          </span>
          <span
            class="hidden truncate text-[12px] font-semibold leading-tight text-[#cbd5e1]"
            :class="badgeCount > 4 ? 'min-[410px]:block' : 'min-[330px]:block'"
            :title="tactics?.selfArchetypeLabel || archetypeNote"
          >
            {{ archetypeNote }}
          </span>
        </div>

        <div v-if="badgeCount" class="shrink-0 items-center gap-px min-[330px]:gap-0.5"
          :class="badgeCount > 4 ? 'grid grid-cols-3 min-[310px]:flex' : 'flex'">
          <div
            v-for="aug in pickedAugmentBadges"
            :key="aug.id"
            :data-picked-augment="aug.id"
            class="flex size-[14px] items-center justify-center overflow-hidden rounded border min-[290px]:size-4 min-[360px]:size-[18px]"
            :class="augmentRarityBorderCls(aug.level)"
            :title="aug.name"
          >
            <img
              v-if="aug.iconUrl"
              :src="aug.iconUrl"
              :alt="aug.name"
              decoding="async"
              width="18"
              height="18"
              class="h-full w-full object-cover"
            />
            <svg
              v-else
              class="h-2.5 w-2.5 text-[#f5c97a]"
              viewBox="0 0 12 12"
              fill="currentColor"
              aria-hidden="true"
            >
              <path d="M6 1L11 6L6 11L1 6L6 1Z" />
            </svg>
          </div>
        </div>

        <SideHotkeyHint
          class="ml-auto"
          :class="{ 'compact-hotkey': sideHotkey.length > 22 }"
          :combo="sideHotkey"
          label="显隐侧栏"
        />
        <div v-if="pendingTransmute" role="status"
          class="flex w-full items-center justify-between rounded border-l-2 border-[#c084fc] bg-[#261a34] px-1.5 py-0.5 text-[12px] font-bold leading-tight text-[#e9d5ff]">
          <span>{{ pendingTransmute }}</span>
          <span class="text-[#f5c97a]">本局 → 校正强化</span>
        </div>
      </header>

      <BuildNextGoalFooter />

      <!-- 2. Death-Audited Enemy Telemetry Strip -->
      <div
        v-if="tactics || isDead"
        :data-build-row="isDead ? undefined : 'enemy'"
        class="build-enemy shrink-0 rounded-lg border px-2 py-1"
        :class="
          isDead
            ? 'border-[#f59e0b]/55 bg-gradient-to-r from-[#281316] via-[#21160f] to-[#121622]'
            : 'border-white/[0.08] bg-[#121826]/[0.95]'
        "
      >
        <!-- Death-Audit Highlight Pill -->
        <div v-if="isDead" class="flex items-center justify-between gap-1.5">
          <span
            class="inline-flex items-center gap-1 rounded border border-[#fb7185]/70 bg-gradient-to-r from-[#7f1d1d]/90 to-[#78350f]/90 px-1.5 py-[2px] text-[10px] font-extrabold leading-none text-[#fef3c7] shadow-[0_0_8px_rgba(245,158,11,0.22)]"
          >
            <span class="h-1.5 w-1.5 rounded-full bg-[#fbbf24]" />
            阵亡复盘 · 敌方装备已核查
            <span v-if="deathAuditCount > 0" class="num text-[#fde68a]">
              ×{{ deathAuditCount }}
            </span>
          </span>
        </div>

        <!-- Enemy Comp & Damage Profile Line -->
        <div v-if="tactics" :data-build-row="isDead ? 'enemy' : undefined"
          class="flex items-center justify-between gap-1.5 text-[11px] leading-tight" :class="{ 'mt-1': isDead }">
          <span class="min-w-0 truncate font-medium text-[#dbe4f0]" :title="tactics.enemySummary">
            敌方 {{ tactics.enemySummary }}
          </span>
          <span class="shrink-0 font-bold text-[#fde68a]">
            {{ tactics.enemyDamageHint }}
          </span>
        </div>

        <!-- Up to 4 Compact Threat Tags -->
        <div v-if="threatTags.length" data-build-row="threats" class="mt-1 flex flex-wrap items-center gap-1">
          <span
            v-for="tag in threatTags"
            :key="tag"
            class="num rounded border px-1.5 py-[1.5px] text-[10px] font-bold leading-none"
            :class="threatTagCls(tag)"
          >
            {{ tag }}
          </span>
        </div>
      </div>

      <!-- 2.5 Live Stat Overflow / Penetration Gap Warnings (max 2 compact lines) -->
      <div
        v-if="liveStore.client.statWarnings && liveStore.client.statWarnings.length > 0"
        class="build-warnings flex shrink-0 flex-col gap-1"
      >
        <div
          v-for="(w, wi) in liveStore.client.statWarnings.slice(0, 2)"
          :key="wi"
          class="rounded-lg border px-2 py-1 leading-tight"
          :class="
            w.severity === 'danger'
              ? 'border-[#fb7185]/50 bg-[#fb7185]/[0.12] text-[#ffe4e6]'
              : w.severity === 'warn'
                ? 'border-[#f59e0b]/45 bg-[#f59e0b]/[0.12] text-[#fef3c7]'
                : 'border-[#38bdf8]/40 bg-[#38bdf8]/[0.10] text-[#e0f2fe]'
          "
        >
          <div class="truncate text-[10.5px] font-extrabold">
            {{ w.severity === "danger" ? "!" : w.severity === "warn" ? "⚠" : "•" }} {{ w.title }}
          </div>
          <div v-if="!isDense" data-build-row="detail" class="mt-0.5 truncate text-[10px] opacity-85" :title="w.detail">
            {{ w.detail }}
          </div>
        </div>
      </div>

      <!-- Build advice and item progression -->
      <div
        class="hex-scroll flex grow shrink-0 flex-col"
        :class="isDense ? 'gap-1' : 'gap-1.5'"
      >
        <BuildAdvisorySection
          :augment-advisories="augmentAdvisories"
          :counter-advisories="counterAdvisories"
          :owned-set="ownedSet"
          :is-dense="isDense"
        />

        <!-- Section C: 完整出装路线 (HexBox+ Full Progression) -->
        <div
          v-if="!hasBuildContent"
          class="flex flex-1 items-center justify-center gap-2 py-2 text-[13px] text-[#c2b7a7]"
        >
          <span class="size-1.5 rotate-45 bg-[#d8b46a]" />等待出装推荐
        </div>

        <div
          v-else
          class="build-progression flex grow shrink-0 flex-col"
          :class="
            totalAdvisoryCount === 0
              ? 'gap-2'
              : isDense
                ? 'gap-1'
                : 'gap-1.5'
          "
        >
          <!-- C1. Compact Row: Skill Priority + Starter + Boots -->
          <div
            v-if="hasStarterRow"
            :data-build-row="coreRoutes.length ? 'starter' : undefined"
            class="grid shrink-0 grid-cols-3 gap-1.5 rounded-lg border border-white/[0.08] bg-[#121826]/[0.95] px-2"
            :class="isDense ? 'py-1' : 'py-1.5'"
          >
            <!-- Skill Priority -->
            <div class="flex min-w-0 flex-col justify-between border-r border-white/[0.08] pr-1.5">
              <div class="flex items-center justify-between gap-1 text-[12px] leading-tight">
                <span class="font-semibold text-[#94a3b8]">加点</span>
                <span v-if="topSkill" class="num hidden font-bold text-[#6ee7b7] min-[300px]:inline">
                  {{ pct(topSkill.winRate) }}
                </span>
              </div>
              <div
                v-if="topSkill"
                class="mt-1 flex items-center gap-1 leading-none"
              >
                <span
                  v-if="skillMainLabel"
                  class="truncate text-[13px] font-bold text-[#7dd3fc]"
                >
                  {{ skillMainLabel }}
                </span>
                <span v-else class="num truncate text-[12px] font-bold text-[#7dd3fc]">
                  {{ topSkill.qwe.slice(0, 3).join(">") }}
                </span>
              </div>
              <div v-else class="mt-1 text-[10.5px] text-[#64748b]">—</div>
            </div>

            <!-- Starter Icons -->
            <div class="flex min-w-0 flex-col justify-between border-r border-white/[0.08] pr-1.5">
              <div class="flex items-center justify-between gap-1 text-[12px] leading-tight">
                <span class="font-semibold text-[#94a3b8]">出门</span>
                <span v-if="build?.starter?.[0]" class="num hidden font-bold text-[#6ee7b7] min-[300px]:inline">
                  {{ pct(build.starter[0].winRate) }}
                </span>
              </div>
              <div class="mt-1 flex items-center gap-1">
                <div
                  v-for="entry in starterItems"
                  :key="entry.id"
                  class="relative h-5 w-5 shrink-0"
                  :title="itemName(entry.id)"
                >
                  <img
                    v-if="itemIcon(entry.id)"
                    :src="itemIcon(entry.id)"
                    :alt="itemName(entry.id)"
                    decoding="async"
                    width="20"
                    height="20"
                    class="h-5 w-5 rounded border object-cover"
                    :class="
                      isItemOwned(entry.id)
                        ? 'border-[#34d399] ring-1 ring-[#34d399]/75'
                        : 'border-white/20'
                    "
                  />
                  <span
                    v-if="entry.count > 1"
                    class="num absolute -bottom-0.5 -right-0.5 rounded-sm bg-[#0c111b]/95 px-[2px] text-[8px] font-extrabold leading-none text-[#fde68a]"
                  >
                    {{ entry.count }}
                  </span>
                </div>
                <span v-if="!starterItems.length" class="text-[10.5px] text-[#64748b]">—</span>
              </div>
            </div>

            <!-- Boots Icons -->
            <div class="flex min-w-0 flex-col justify-between">
              <div class="flex items-center justify-between gap-1 text-[12px] leading-tight">
                <span class="font-semibold text-[#94a3b8]">鞋子</span>
                <span v-if="build?.boots?.[0]" class="num hidden font-bold text-[#6ee7b7] min-[300px]:inline">
                  {{ pct(build.boots[0].winRate) }}
                </span>
              </div>
              <div class="mt-1 flex items-center gap-1">
                <div
                  v-for="iid in bootIds"
                  :key="iid"
                  class="relative h-5 w-5 shrink-0"
                  :title="itemName(iid)"
                >
                  <img
                    v-if="itemIcon(iid)"
                    :src="itemIcon(iid)"
                    :alt="itemName(iid)"
                    decoding="async"
                    width="20"
                    height="20"
                    class="h-5 w-5 rounded border object-cover"
                    :class="
                      isItemOwned(iid)
                        ? 'border-[#34d399] ring-1 ring-[#34d399]/75'
                        : 'border-white/20'
                    "
                  />
                </div>
                <span v-if="!bootIds.length" class="text-[10.5px] text-[#64748b]">—</span>
              </div>
            </div>
          </div>

          <!-- C1.5. Curated / High-Elo KIWI Guide & Anti-Trap Insight Strip -->
          <div
            v-if="hasGuideInsights && heroGuide && !isPivotedArchetype"
            data-build-row="guide"
            class="build-guide flex shrink-0 flex-col gap-1 rounded-lg border border-[#38d9e8]/35 bg-gradient-to-br from-[#0d2032]/[0.92] to-[#0c1220]/[0.95] px-2"
            :class="collapseGuideInsights ? 'py-1' : 'py-1.5'"
          >
            <div class="flex items-center justify-between gap-1.5 text-[12px] leading-tight">
              <span class="font-extrabold text-[#7dd3fc]">海斗高分要点</span>
              <div class="flex items-center gap-1">
                <span
                  v-if="heroGuide.ludenFiltered"
                  class="rounded border border-[#34d399]/45 bg-[#10b981]/15 px-1 py-[1px] text-[9px] font-bold text-[#6ee7b7]"
                >
                  已去卢登
                </span>
                <span
                  class="rounded border px-1 py-[1px] text-[9px] font-bold"
                  :class="
                    heroGuide.isCurated
                      ? 'border-[#f5c97a]/50 bg-[#f5c97a]/15 text-[#fde68a]'
                      : 'border-[#34d399]/45 bg-[#10b981]/15 text-[#6ee7b7]'
                  "
                >
                  {{ heroGuide.sourceLabel }}
                </span>
              </div>
            </div>
            <!-- Compact 1-line mode in dense click-through overlays so core/situational items stay inside vertical budget -->
            <div
              v-if="collapseGuideInsights && compactGuideLine"
              class="flex items-center gap-1 text-[10.5px] leading-tight text-[#dbeafe]"
            >
              <span
                class="shrink-0 rounded border px-1 py-[0.5px] text-[9px] font-extrabold leading-none"
                :class="compactGuideLine.tagCls"
              >
                {{ compactGuideLine.tag }}
              </span>
              <span class="min-w-0 flex-1 truncate">{{ compactGuideLine.text }}</span>
            </div>
            <div v-else class="flex flex-col gap-0.5 text-[10.5px] leading-[1.35] text-[#dbeafe]">
              <div v-if="heroGuide.skillReason" class="flex items-start gap-1">
                <span
                  class="mt-[1px] shrink-0 rounded border border-[#38bdf8]/40 bg-[#38bdf8]/18 px-1 py-[0.5px] text-[9px] font-extrabold leading-none text-[#7dd3fc]"
                >
                  加点
                </span>
                <span class="min-w-0 flex-1 line-clamp-2">{{ heroGuide.skillReason }}</span>
              </div>
              <div v-if="heroGuide.playTip" class="flex items-start gap-1">
                <span
                  class="mt-[1px] shrink-0 rounded border border-[#f5c97a]/40 bg-[#f5c97a]/16 px-1 py-[0.5px] text-[9px] font-extrabold leading-none text-[#fde68a]"
                >
                  打法
                </span>
                <span class="min-w-0 flex-1 line-clamp-2">{{ heroGuide.playTip }}</span>
              </div>
              <div v-if="heroGuide.avoidTip" class="flex items-start gap-1">
                <span
                  class="mt-[1px] shrink-0 rounded border border-[#fb7185]/45 bg-[#f43f5e]/18 px-1 py-[0.5px] text-[9px] font-extrabold leading-none text-[#fda4af]"
                >
                  避坑
                </span>
                <span class="min-w-0 flex-1 line-clamp-2">{{ heroGuide.avoidTip }}</span>
              </div>
            </div>
          </div>

          <!-- C1.8. Multi-Archetype Auto Indicator (for dual-build champs like Kai'Sa / Malphite / Kog'Maw) -->
          <div
            v-if="buildArchetypes.length >= 2"
            :data-build-row="archetypeSwitchNotice ? 'switch' : 'archetypes'"
            class="flex shrink-0 flex-col gap-1 rounded-lg border bg-[#101828]/[0.92] px-2 py-1 text-[10px]"
            :class="archetypeSwitchNotice ? 'border-[#38d9e8]/40' : 'border-white/[0.08]'"
          >
            <div class="flex items-center justify-between gap-1.5">
              <span class="font-bold text-[#94a3b8]">流派路线</span>
              <div class="flex flex-wrap items-center gap-1">
                <span
                  v-for="arch in visibleArchetypes"
                  :key="arch.key"
                  class="num rounded border px-1.5 py-[1px] text-[10px] font-extrabold leading-none"
                  :class="
                    activeArchetypeKey === arch.key
                      ? 'border-[#38d9e8]/75 bg-[#38d9e8]/20 text-white'
                      : 'border-white/12 bg-white/[0.04] text-[#94a3b8]'
                  "
                >
                  {{ arch.label }} {{ (arch.winRate * 100).toFixed(0) }}%
                </span>
              </div>
            </div>
            <div
              v-if="archetypeSwitchNotice"
              class="flex items-center gap-1 rounded border border-[#38d9e8]/35 bg-[#38d9e8]/12 px-1.5 py-[2px] text-[9.5px] font-semibold leading-snug text-[#bae6fd]"
            >
              <span
                class="shrink-0 rounded bg-[#38d9e8]/25 px-1 py-[0.5px] text-[8.5px] font-extrabold text-[#e0f2fe]"
              >
                已切换
              </span>
              <span class="min-w-0 flex-1 truncate" :title="archetypeSwitchNotice">
                {{ archetypeSwitchNotice }}
              </span>
            </div>
          </div>

          <!-- C2. Core 3-Item Builds (Top 2 Routes) -->
          <div
            v-if="coreRoutes.length"
            class="shrink-0 rounded-lg border border-white/[0.08] bg-[#121826]/[0.95] px-2"
            :class="isDense ? 'py-1' : 'py-1.5'"
          >
            <div class="mb-1 flex items-center justify-between text-[12px] leading-tight">
              <span class="font-bold text-[#e2e8f0]">核心三件套</span>
              <span class="font-semibold text-[#6ee7b7]">绿框已购</span>
            </div>

            <div class="flex flex-col" :class="isDense ? 'gap-1' : 'gap-1.5'">
              <div
                v-for="(row, rIdx) in coreRoutes"
                :key="rIdx"
                :data-build-row="rIdx === 0 ? undefined : 'alternate'"
                class="core-route flex items-center justify-between gap-1.5 rounded-md border px-1.5 py-1"
                :class="
                  rIdx === 0
                    ? 'border-[#f5c97a]/30 bg-gradient-to-r from-[#1c1810] to-[#101624]'
                    : 'border-white/[0.06] bg-[#0e1421]/90'
                "
              >
                <div class="flex min-w-0 items-center gap-1">
                  <span
                    class="num flex h-4 w-4 shrink-0 items-center justify-center rounded text-[9.5px] font-black leading-none"
                    :class="
                      rIdx === 0
                        ? 'bg-[#f5c97a]/22 text-[#fef08a]'
                        : 'bg-white/[0.07] text-[#94a3b8]'
                    "
                  >
                    {{ rIdx + 1 }}
                  </span>

                  <template v-for="(iid, iIdx) in row.itemIds.slice(0, 4)" :key="iid">
                    <div
                      class="relative h-[26px] w-[26px] shrink-0"
                      :title="itemName(iid)"
                    >
                      <img
                        v-if="itemIcon(iid)"
                        :src="itemIcon(iid)"
                        :alt="itemName(iid)"
                        decoding="async"
                        width="26"
                        height="26"
                        class="h-[26px] w-[26px] rounded border object-cover"
                        :class="
                          isItemOwned(iid)
                            ? 'border-[#34d399] ring-1 ring-[#34d399]/85'
                            : rIdx === 0
                              ? 'border-[#d4a853]/45'
                              : 'border-white/20'
                        "
                      />
                      <span
                        v-else
                        class="flex h-[26px] w-[26px] items-center justify-center rounded border border-white/15 bg-white/[0.06] text-[8.5px] font-bold text-[#cbd5e1]"
                      >
                        {{ iid % 10000 }}
                      </span>
                      <span
                        v-if="isItemOwned(iid)"
                        class="absolute -bottom-0.5 -right-0.5 flex h-3 w-3 items-center justify-center rounded-sm bg-[#10b981] text-[8px] font-black leading-none text-[#042f1e]"
                      >
                        ✓
                      </span>
                    </div>
                    <span
                      v-if="iIdx < Math.min(row.itemIds.length, 4) - 1"
                      class="text-[10px] font-bold text-[#475569]"
                    >
                      ›
                    </span>
                  </template>
                </div>

                <div class="num shrink-0 text-right leading-none">
                  <div
                    class="text-[12px] font-black"
                    :class="rIdx === 0 ? 'text-[#fef08a]' : 'text-[#6ee7b7]'"
                  >
                    {{ pct(row.winRate) }}
                  </div>
                  <div class="mt-0.5 hidden text-[11px] font-semibold text-[#cbd5e1] min-[300px]:block">
                    选 {{ pct(row.pickRate) }}
                  </div>
                </div>
              </div>
            </div>
          </div>

          <!-- C3. 满装补强 / 备选神装池 (Rich 6-Item Grid) -->
          <div
            v-if="situationalPoolIds.length"
            :data-build-row="coreRoutes.length || hasStarterRow ? 'pool' : undefined"
            class="build-pool flex shrink-0 flex-col rounded-lg border border-white/[0.08] bg-[#121826]/[0.95] px-2"
            :class="isDense ? 'py-1' : 'py-1.5'"
          >
            <div class="mb-1 flex items-center justify-between gap-1 text-[12px] leading-tight">
              <span class="font-bold text-[#e2e8f0]">备选装备</span>
              <span
                v-if="topFullBuildWinRate !== null && !isPivotedArchetype"
                class="num rounded border border-[#34d399]/40 bg-[#072e24]/90 px-1.5 py-[1.5px] text-[11px] font-bold leading-none text-[#6ee7b7]"
              >
                满装胜 {{ pct(topFullBuildWinRate) }}
              </span>
            </div>

            <div class="grid grid-cols-6 gap-1">
              <div
                v-for="iid in situationalPoolIds"
                :key="iid"
                class="flex min-w-0 flex-col items-center rounded-md border px-0.5 py-1"
                :class="
                  isItemOwned(iid)
                    ? 'border-[#34d399]/65 bg-[#092820]/90'
                    : 'border-white/[0.07] bg-[#0e1421]/85'
                "
                :title="itemName(iid)"
              >
                <div class="relative h-[26px] w-[26px] shrink-0">
                  <img
                    v-if="itemIcon(iid)"
                    :src="itemIcon(iid)"
                    :alt="itemName(iid)"
                    decoding="async"
                    width="26"
                    height="26"
                    class="h-[26px] w-[26px] rounded border object-cover"
                    :class="
                      isItemOwned(iid)
                        ? 'border-[#34d399] ring-1 ring-[#34d399]/80'
                        : 'border-white/20'
                    "
                  />
                  <span
                    v-else
                    class="flex h-[26px] w-[26px] items-center justify-center rounded border border-white/15 bg-white/[0.06] text-[8px] font-bold text-[#cbd5e1]"
                  >
                    {{ iid % 10000 }}
                  </span>
                  <span
                    v-if="isItemOwned(iid)"
                    class="absolute -bottom-0.5 -right-0.5 flex h-3 w-3 items-center justify-center rounded-sm bg-[#10b981] text-[8px] font-black leading-none text-[#042f1e]"
                  >
                    ✓
                  </span>
                </div>
                <span
                  class="pool-name mt-0.5 w-full truncate text-center leading-tight"
                  :class="[
                    isDense ? 'text-[10px]' : 'text-[11px]',
                    isItemOwned(iid) ? 'font-bold text-[#6ee7b7]' : 'font-medium text-[#cbd5e1]',
                  ]"
                >
                  {{ itemName(iid) }}
                </span>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
/* Keep even Ctrl+Alt+Shift+NumpadSubtract on one line in the narrow HUD. */
@media (max-width: 295px) {
  .build-frame .compact-hotkey {
    gap: 4px;
    font-size: 11px;
  }
  .compact-hotkey :deep(kbd) {
    padding-inline: 3px;
    font-size: 11px;
    letter-spacing: -0.2px;
  }
}
@media (max-height: 345px) {
  .build-frame {
    padding-block: 2px;
    gap: 2px;
  }
  .build-frame header {
    padding-bottom: 1px;
  }
  .build-warnings {
    gap: 2px;
  }
  .build-warnings > div,
  .build-enemy {
    padding-block: 1px;
  }
  .build-progression {
    gap: 4px;
  }
  .pool-name {
    display: none;
  }
  .build-pool {
    padding-block: 2px;
  }
}
</style>
