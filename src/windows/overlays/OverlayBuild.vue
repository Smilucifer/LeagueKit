<script setup lang="ts">
import { computed } from "vue";
import { useOverlayLayout } from "@/composables/useOverlayLayout";
import { useLiveStore } from "@/stores/live";
import { useMatchesStore } from "@/stores/matches";
import type { BuildAdvisory, ItemMeta } from "@/types/ipc";

const { layout } = useOverlayLayout();
const liveStore = useLiveStore();
const matchesStore = useMatchesStore();

// Known LoL/ARAM/KIWI base IDs for boots and starter/consumable filtering
const BOOT_BASE_IDS = new Set<number>([
  1001, 2422, 3005, 3006, 3009, 3010, 3013, 3020, 3047, 3111, 3117, 3158,
]);

const STARTER_BASE_IDS = new Set<number>([
  1054, 1055, 1056, 1082, 1083, 2003, 2031, 2051, 2055, 3112, 3177, 3184, 3802,
]);

const ENCHANTER_BASES = new Set<number>([
  6617, 2526, 6616, 3504, 6621, 3107, 3222, 6620, 4005, 2065, 3109, 3190, 4011,
]);
const ON_HIT_BASES = new Set<number>([3153, 3124, 3091, 3302, 6672, 3115]);
const LETHALITY_BASES = new Set<number>([3142, 6696, 3814, 6701, 6697, 6695, 6694, 3179, 6698]);
const BRUISER_SPECIAL_BASES = new Set<number>([6333, 3156, 6692]);

const URGENCY_RANK: Record<string, number> = {
  high: 0,
  medium: 1,
  info: 2,
};

function normalizeItemId(id: number): number {
  return id >= 10000 ? id % 10000 : id;
}

function resolveItemMeta(id: number): ItemMeta | null {
  if (!id || id <= 0) return null;
  return (
    matchesStore.itemMeta(id) ??
    (id >= 10000 ? matchesStore.itemMeta(id % 10000) : null)
  );
}

function itemIcon(id: number): string {
  return resolveItemMeta(id)?.iconUrl ?? "";
}

function itemName(id: number): string {
  return resolveItemMeta(id)?.name ?? `#${id}`;
}

function pct(v: number | null | undefined): string {
  return typeof v === "number" && v > 0 ? `${(v * 100).toFixed(1)}%` : "—";
}

function isAugmentAdvisory(adv: BuildAdvisory): boolean {
  return (
    adv.triggerSource === "augment" ||
    adv.kind === "destiny_weapon" ||
    adv.kind === "special" ||
    adv.kind === "augment_synergy"
  );
}

function urgencyScore(urgency?: string): number {
  if (!urgency) return 1;
  return URGENCY_RANK[urgency] ?? 1;
}

function augmentRarityBorderCls(level: string): string {
  if (level === "kPrismatic") {
    return "border-[#d8b4fe]/90 bg-[#25133b] shadow-[0_0_6px_rgba(192,132,252,0.3)]";
  }
  if (level === "kGold") {
    return "border-[#f5c97a]/90 bg-[#2b200d] shadow-[0_0_6px_rgba(245,201,122,0.25)]";
  }
  if (level === "kSilver") {
    return "border-[#cbd5e1]/80 bg-[#1e293b]";
  }
  return "border-[#d4a853]/45 bg-[#151c2c]";
}

function threatTagCls(tag: string): string {
  if (tag.includes("叠甲")) {
    return "border-[#fb7185]/45 bg-[#36111c]/90 text-[#fda4af]";
  }
  if (tag.includes("魔抗")) {
    return "border-[#f472b6]/45 bg-[#331126]/90 text-[#f9a8d4]";
  }
  if (tag.includes("回复")) {
    return "border-[#34d399]/45 bg-[#0a2f25]/90 text-[#6ee7b7]";
  }
  if (tag.includes("暴击")) {
    return "border-[#fbbf24]/50 bg-[#362109]/90 text-[#fde68a]";
  }
  if (tag.includes("高盾")) {
    return "border-[#c084fc]/50 bg-[#271238]/90 text-[#e9d5ff]";
  }
  if (tag.includes("强控")) {
    return "border-[#38bdf8]/45 bg-[#0c2940]/90 text-[#7dd3fc]";
  }
  return "border-white/15 bg-white/[0.06] text-[#cbd5e1]";
}

function counterKindLabel(kind: string): string {
  switch (kind) {
    case "penetration":
      return "穿透";
    case "grievous":
      return "重伤";
    case "defense":
      return "防装";
    case "hp_shred":
      return "切坦";
    case "anti_shield":
      return "破盾";
    default:
      return "针对";
  }
}

function counterCardCls(kind: string, satisfied: boolean): string {
  if (satisfied) {
    return "border-[#34d399]/40 bg-gradient-to-r from-[#0b231b] to-[#111622]";
  }
  switch (kind) {
    case "penetration":
      return "border-[#fb7185]/55 bg-gradient-to-r from-[#281119] to-[#121622]";
    case "grievous":
      return "border-[#34d399]/50 bg-gradient-to-r from-[#0f241f] via-[#1c131c] to-[#121622]";
    case "defense":
      return "border-[#38bdf8]/50 bg-gradient-to-r from-[#0e1f33] via-[#141930] to-[#121622]";
    case "hp_shred":
      return "border-[#f59e0b]/55 bg-gradient-to-r from-[#261a0b] to-[#121622]";
    case "anti_shield":
      return "border-[#c084fc]/55 bg-gradient-to-r from-[#211330] to-[#121622]";
    default:
      return "border-[#38bdf8]/40 bg-gradient-to-r from-[#131d2d] to-[#121622]";
  }
}

function counterKindPillCls(kind: string, satisfied: boolean): string {
  if (satisfied) {
    return "border-[#34d399]/60 bg-[#064e3b]/85 text-[#6ee7b7]";
  }
  switch (kind) {
    case "penetration":
      return "border-[#fb7185]/65 bg-[#4c0d1f]/90 text-[#fda4af]";
    case "grievous":
      return "border-[#34d399]/65 bg-[#0b3b2c]/90 text-[#a7f3d0]";
    case "defense":
      return "border-[#38bdf8]/60 bg-[#0c3554]/90 text-[#7dd3fc]";
    case "hp_shred":
      return "border-[#fbbf24]/65 bg-[#452708]/90 text-[#fde68a]";
    case "anti_shield":
      return "border-[#c084fc]/65 bg-[#33154d]/90 text-[#e9d5ff]";
    default:
      return "border-[#38bdf8]/50 bg-[#0e2d47]/85 text-[#7dd3fc]";
  }
}

function counterTitleCls(kind: string, satisfied: boolean): string {
  if (satisfied) return "text-[#6ee7b7]";
  switch (kind) {
    case "penetration":
      return "text-[#ffe4e6]";
    case "grievous":
      return "text-[#d1fae5]";
    case "defense":
      return "text-[#e0f2fe]";
    case "hp_shred":
      return "text-[#fef3c7]";
    case "anti_shield":
      return "text-[#f3e8ff]";
    default:
      return "text-[#f1f5f9]";
  }
}

// Protect HUD legibility over bright game VFX: gently clamp opacity to [0.92, 0.98]
const safeOpacity = computed(() => {
  const raw = typeof layout.value?.opacity === "number" ? layout.value.opacity : 0.96;
  const clamped = Math.max(0, Math.min(1, raw));
  return Number((0.92 + clamped * 0.06).toFixed(3));
});

// Store both exact IDs and base IDs (iid % 10000) for Arena/KIWI item variant matching
const ownedSet = computed(() => {
  const set = new Set<number>();
  for (const rawId of liveStore.client.ownedItemIds || []) {
    if (rawId > 0) {
      set.add(rawId);
      set.add(rawId % 10000);
    }
  }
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
  if (!champId.value) return "实时流派参考";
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
  if (!raw) return "101 实时流派";
  return raw.includes("·") ? raw.split("·")[1]?.trim() || raw : raw;
});

const pickedAugmentBadges = computed(() => {
  const ids = liveStore.client.pickedAugments || [];
  const seen = new Set<number>();
  const result: Array<{ id: number; name: string; level: string; iconUrl: string }> = [];
  for (const aid of ids) {
    if (!aid || aid <= 0 || seen.has(aid)) continue;
    seen.add(aid);
    const meta = matchesStore.augmentMeta(aid);
    result.push({
      id: aid,
      name: meta?.name ?? `强化 #${aid}`,
      level: meta?.level ?? "",
      iconUrl: meta?.smallIconUrl || meta?.iconUrl || "",
    });
    if (result.length >= 4) break;
  }
  return result;
});

const isDead = computed(() => Boolean(liveStore.client.connected && liveStore.client.isDead));

const deathAuditCount = computed(() => liveStore.client.deathAuditCount ?? 0);

const threatTags = computed(() => (tactics.value?.threatTags ?? []).slice(0, 4));

// Section A: Augment-Linked Synergy Advisories (pin destiny_weapon first)
const augmentAdvisories = computed<BuildAdvisory[]>(() => {
  const all = (liveStore.client.buildAdvisories || []).filter(isAugmentAdvisory);
  const sorted = [...all].sort((a, b) => {
    const aDest = a.kind === "destiny_weapon" && !a.satisfied ? 0 : 1;
    const bDest = b.kind === "destiny_weapon" && !b.satisfied ? 0 : 1;
    if (aDest !== bDest) return aDest - bDest;
    return Number(a.satisfied) - Number(b.satisfied);
  });
  return sorted.slice(0, 2);
});

// Section B: Enemy-Equipment Counter Advisories (up to 3 unsatisfied, or 1 satisfied fallback)
const counterAdvisories = computed<BuildAdvisory[]>(() => {
  const all = (liveStore.client.buildAdvisories || []).filter((a) => !isAugmentAdvisory(a));
  const pending = all
    .filter((a) => !a.satisfied)
    .sort((a, b) => urgencyScore(a.urgency) - urgencyScore(b.urgency));
  if (pending.length > 0) {
    return pending.slice(0, 3);
  }
  return all.slice(0, 1);
});

const totalAdvisoryCount = computed(
  () => augmentAdvisories.value.length + counterAdvisories.value.length
);

const isDense = computed(
  () => totalAdvisoryCount.value >= 3 || (isDead.value && totalAdvisoryCount.value >= 2)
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
  const archHasAny = (archKey: string, preds: string[]): boolean => {
    const k = archKey.trim().toLowerCase();
    const tokens = k.split(/[_\-\s/]+/);
    return preds.some((p) => k === p || tokens.includes(p));
  };
  const itemFitsArch = (id: number, archKey: string): boolean => {
    const base = normalizeItemId(id);
    const tags = resolveItemMeta(id)?.tags ?? [];
    if (archHasAny(archKey, ["utility", "support", "enchanter"])) {
      return ENCHANTER_BASES.has(base);
    }
    if (archHasAny(archKey, ["ap", "mage"])) {
      return !ENCHANTER_BASES.has(base) && tags.includes("SpellDamage");
    }
    if (archHasAny(archKey, ["tank"])) {
      return (
        !ENCHANTER_BASES.has(base) &&
        !tags.includes("SpellDamage") &&
        !tags.includes("Damage") &&
        (tags.includes("Health") || tags.includes("Armor") || tags.includes("SpellBlock"))
      );
    }
    if (archHasAny(archKey, ["crit"])) {
      return tags.includes("CriticalStrike");
    }
    if (archHasAny(archKey, ["on_hit", "onhit"])) {
      return ON_HIT_BASES.has(base) || tags.includes("OnHit") || tags.includes("AttackSpeed");
    }
    if (archHasAny(archKey, ["lethality", "assassin"])) {
      return LETHALITY_BASES.has(base) || tags.includes("ArmorPenetration");
    }
    if (archHasAny(archKey, ["ad"])) {
      return tags.includes("Damage") || tags.includes("ArmorPenetration");
    }
    if (archHasAny(archKey, ["bruiser", "fighter"])) {
      return BRUISER_SPECIAL_BASES.has(base) || (tags.includes("Damage") && tags.includes("Health"));
    }
    return true;
  };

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

const hasBuildContent = computed(() => {
  const b = build.value;
  if (!b) return false;
  return (
    b.skills.length > 0 ||
    b.starter.length > 0 ||
    bootIds.value.length > 0 ||
    b.core.length > 0 ||
    situationalPoolIds.value.length > 0
  );
});

const nextGoal = computed(() => liveStore.client.nextItemGoal);

const formattedCurrentGold = computed(() =>
  Math.floor(liveStore.client.currentGold || 0).toLocaleString("en-US")
);
</script>

<template>
  <!-- Near-opaque Obsidian Hextech Right-Side Build HUD -->
  <div
    class="hex-hud-shell flex h-full w-full flex-col overflow-hidden rounded-2xl border bg-[#0c111b]/[0.96] shadow-[inset_0_1px_0_rgba(255,255,255,0.09)]"
    :class="isDead ? 'border-[#f59e0b]/65' : 'border-[#d4a853]/45'"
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
      class="flex min-h-0 flex-1 flex-col px-2.5 pt-1.5 pb-1.5"
      :class="isDense ? 'gap-1' : 'gap-1.5'"
    >
      <!-- 1. Header: Champion Badge + Live Archetype + Picked Augments + Hotkey -->
      <div class="flex shrink-0 items-center justify-between gap-1.5 border-b border-white/[0.09] pb-1">
        <div class="flex min-w-0 items-center gap-1.5">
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
            class="inline-flex shrink-0 items-center gap-1 rounded-md border border-[#f5c97a]/60 bg-gradient-to-r from-[#3a2a10] to-[#231a0b] px-1.5 py-[2.5px] text-[11.5px] font-extrabold leading-none text-[#fef08a]"
          >
            {{ champTitle }}
          </span>
          <span
            class="truncate text-[11px] font-semibold leading-none text-[#cbd5e1]"
            :title="tactics?.selfArchetypeLabel || archetypeNote"
          >
            {{ archetypeNote }}
          </span>
        </div>

        <div class="flex shrink-0 items-center gap-1">
          <!-- Up to 4 Picked Augment Mini-Icons -->
          <div v-if="pickedAugmentBadges.length" class="flex items-center gap-0.5">
            <div
              v-for="aug in pickedAugmentBadges"
              :key="aug.id"
              class="flex h-[18px] w-[18px] items-center justify-center overflow-hidden rounded border"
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

          <span
            class="num shrink-0 rounded border border-white/[0.11] bg-white/[0.05] px-1.5 py-[2px] text-[10px] font-semibold leading-none text-[#94a3b8]"
          >
            {{ layout.toggleSideHotkey || "F6" }} 显隐
          </span>
        </div>
      </div>

      <!-- 2. Death-Audited Enemy Telemetry Strip -->
      <div
        v-if="tactics || isDead"
        class="shrink-0 rounded-lg border px-2 py-1"
        :class="
          isDead
            ? 'border-[#f59e0b]/55 bg-gradient-to-r from-[#281316] via-[#21160f] to-[#121622]'
            : 'border-white/[0.08] bg-[#121826]/[0.95]'
        "
      >
        <!-- Death-Audit Highlight Pill -->
        <div v-if="isDead" class="mb-1 flex items-center justify-between gap-1.5">
          <span
            class="inline-flex items-center gap-1 rounded border border-[#fb7185]/70 bg-gradient-to-r from-[#7f1d1d]/90 to-[#78350f]/90 px-1.5 py-[2px] text-[10px] font-extrabold leading-none text-[#fef3c7] shadow-[0_0_8px_rgba(245,158,11,0.22)]"
          >
            <span class="h-1.5 w-1.5 rounded-full bg-[#fbbf24]" />
            阵亡复盘 · 敌方装备已核查
            <span v-if="deathAuditCount > 0" class="num text-[#fde68a]">
              ×{{ deathAuditCount }}
            </span>
          </span>
          <span
            v-if="liveStore.client.respawnTimer > 0.5"
            class="num shrink-0 text-[10px] font-bold text-[#fda4af]"
          >
            {{ liveStore.client.respawnTimer.toFixed(0) }}s 复活
          </span>
        </div>

        <!-- Enemy Comp & Damage Profile Line -->
        <div v-if="tactics" class="flex items-center justify-between gap-1.5 text-[11px] leading-tight">
          <span class="min-w-0 truncate font-medium text-[#dbe4f0]" :title="tactics.enemySummary">
            敌方 {{ tactics.enemySummary }}
          </span>
          <span class="shrink-0 font-bold text-[#fde68a]">
            {{ tactics.enemyDamageHint }}
          </span>
        </div>

        <!-- Up to 4 Compact Threat Tags -->
        <div v-if="threatTags.length" class="mt-1 flex flex-wrap items-center gap-1">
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
        class="flex shrink-0 flex-col gap-1"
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
          <div v-if="!isDense" class="mt-0.5 truncate text-[10px] opacity-85" :title="w.detail">
            {{ w.detail }}
          </div>
        </div>
      </div>

      <!-- 3. Scroll-Safe Zero-Void Content Stack -->
      <div
        class="hex-scroll flex min-h-0 flex-1 flex-col overflow-y-auto overflow-x-hidden"
        :class="isDense ? 'gap-1' : 'gap-1.5'"
      >
        <!-- Section A: 符文联动出装 (Augment-Linked Synergy) -->
        <div v-if="augmentAdvisories.length" class="flex shrink-0 flex-col gap-1">
          <div class="flex items-center justify-between px-0.5 text-[10px] font-bold leading-none">
            <span class="inline-flex items-center gap-1 text-[#f5c97a]">
              <svg class="h-2.5 w-2.5 shrink-0" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">
                <path d="M9.5 1.25L3.25 9h4.1l-.85 5.75L12.75 7h-4.1l.85-5.75z" />
              </svg>
              符文联动出装
            </span>
            <span class="text-[#94a3b8]">强化质变核心</span>
          </div>

          <div
            v-for="adv in augmentAdvisories"
            :key="adv.id"
            class="rounded-lg border px-2 shadow-[inset_0_1px_0_rgba(254,240,138,0.16)]"
            :class="[
              adv.kind === 'destiny_weapon' && !adv.satisfied
                ? 'border-[#fbbf24]/85 bg-gradient-to-r from-[#3a2207] via-[#24190c] to-[#121622] shadow-[0_0_14px_rgba(245,158,11,0.22)]'
                : 'border-[#f5c97a]/55 bg-gradient-to-r from-[#241b0d] to-[#121622]',
              isDense ? 'py-1' : 'py-1.5',
            ]"
          >
            <div class="flex items-center justify-between gap-1.5">
              <div class="min-w-0 flex-1">
                <div class="flex items-center gap-1">
                  <span
                    v-if="adv.kind === 'destiny_weapon' && !adv.satisfied"
                    class="shrink-0 rounded bg-[#f59e0b] px-1 py-[1px] text-[9px] font-black leading-none text-[#140f05]"
                  >
                    首件必锁
                  </span>
                  <span class="truncate text-[11.5px] font-extrabold leading-tight text-[#fef08a]">
                    {{ adv.title }}
                  </span>
                  <span
                    v-if="adv.kind === 'destiny_weapon' && !adv.satisfied"
                    class="shrink-0 text-[9px] font-bold leading-none text-[#fca5a5]"
                  >
                    不可售出
                  </span>
                  <span
                    v-else-if="adv.satisfied"
                    class="shrink-0 rounded border border-[#34d399]/60 bg-[#064e3b]/85 px-1 py-[1px] text-[9px] font-bold leading-none text-[#6ee7b7]"
                  >
                    {{ adv.kind === 'destiny_weapon' ? '已锁定' : '已配齐' }}
                  </span>
                </div>
                <div
                  class="mt-0.5 text-[10.5px] leading-tight text-[#e5d5b3]"
                  :class="adv.kind === 'destiny_weapon' && !adv.satisfied ? 'line-clamp-2' : 'truncate'"
                  :title="adv.detail"
                >
                  {{ adv.detail }}
                </div>
              </div>

              <!-- 24x24 Recommended Synergy Item Icons -->
              <div v-if="adv.itemIds.length" class="flex shrink-0 items-center gap-1">
                <div
                  v-for="iid in adv.itemIds.slice(0, 3)"
                  :key="iid"
                  class="relative h-6 w-6 shrink-0"
                  :title="itemName(iid)"
                >
                  <img
                    v-if="itemIcon(iid)"
                    :src="itemIcon(iid)"
                    :alt="itemName(iid)"
                    decoding="async"
                    width="24"
                    height="24"
                    class="h-6 w-6 rounded border object-cover"
                    :class="
                      isItemOwned(iid)
                        ? 'border-[#34d399] ring-1 ring-[#34d399]/80'
                        : 'border-[#f5c97a]/55'
                    "
                  />
                  <span
                    v-else
                    class="flex h-6 w-6 items-center justify-center rounded border border-[#f5c97a]/40 bg-[#1a150c] text-[8.5px] font-bold text-[#fde68a]"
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
              </div>
            </div>
          </div>
        </div>

        <!-- Section B: 针对出装推荐 (Enemy-Equipment Counter-Builds) -->
        <div v-if="counterAdvisories.length" class="flex shrink-0 flex-col gap-1">
          <div class="flex items-center justify-between px-0.5 text-[10px] font-bold leading-none">
            <span class="inline-flex items-center gap-1 text-[#fda4af]">
              <svg class="h-2.5 w-2.5 shrink-0" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">
                <path
                  d="M8 1.25L2.5 3.6v4.2c0 3.35 2.34 6.14 5.5 6.95 3.16-.81 5.5-3.6 5.5-6.95V3.6L8 1.25z"
                />
              </svg>
              针对出装推荐
            </span>
            <span class="text-[#94a3b8]">按敌方已出装备实时判定</span>
          </div>

          <div
            v-for="adv in counterAdvisories"
            :key="adv.id"
            class="rounded-lg border px-2"
            :class="[counterCardCls(adv.kind, adv.satisfied), isDense ? 'py-1' : 'py-1.5']"
          >
            <div class="flex items-center justify-between gap-1.5">
              <div class="min-w-0 flex-1">
                <div class="flex items-center gap-1 overflow-hidden">
                  <span
                    class="shrink-0 rounded border px-1 py-[1px] text-[9.5px] font-extrabold leading-none"
                    :class="counterKindPillCls(adv.kind, adv.satisfied)"
                  >
                    {{ counterKindLabel(adv.kind) }}
                  </span>
                  <span
                    class="truncate text-[11px] font-extrabold leading-tight"
                    :class="counterTitleCls(adv.kind, adv.satisfied)"
                  >
                    {{ adv.title }}
                  </span>
                  <span
                    v-if="adv.triggerSource === 'death_audit'"
                    class="shrink-0 rounded border border-[#f59e0b]/65 bg-[#3b1c0a]/90 px-1 py-[1px] text-[9px] font-extrabold leading-none text-[#fde68a]"
                  >
                    阵亡推荐
                  </span>
                  <span
                    v-else-if="adv.satisfied"
                    class="shrink-0 rounded border border-[#34d399]/60 bg-[#064e3b]/85 px-1 py-[1px] text-[9px] font-bold leading-none text-[#6ee7b7]"
                  >
                    已针对 ✓
                  </span>
                </div>
                <div
                  class="mt-0.5 truncate text-[10.5px] leading-tight text-[#dbe4f0]"
                  :title="adv.detail"
                >
                  {{ adv.detail }}
                </div>
              </div>

              <!-- 24x24 Recommended Counter Item Icons -->
              <div v-if="adv.itemIds.length" class="flex shrink-0 items-center gap-1">
                <div
                  v-for="iid in adv.itemIds.slice(0, 3)"
                  :key="iid"
                  class="relative h-6 w-6 shrink-0"
                  :title="itemName(iid)"
                >
                  <img
                    v-if="itemIcon(iid)"
                    :src="itemIcon(iid)"
                    :alt="itemName(iid)"
                    decoding="async"
                    width="24"
                    height="24"
                    class="h-6 w-6 rounded border object-cover"
                    :class="
                      isItemOwned(iid)
                        ? 'border-[#34d399] ring-1 ring-[#34d399]/80'
                        : 'border-white/25'
                    "
                  />
                  <span
                    v-else
                    class="flex h-6 w-6 items-center justify-center rounded border border-white/20 bg-white/[0.06] text-[8.5px] font-bold text-[#e2e8f0]"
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
              </div>
            </div>
          </div>
        </div>

        <!-- Section C: 完整出装路线 (HexBox+ Full Progression) -->
        <div
          v-if="!hasBuildContent"
          class="flex min-h-[120px] flex-1 flex-col items-center justify-center gap-1 rounded-xl border border-dashed border-white/15 bg-[#101624]/[0.92] px-3 text-center"
        >
          <span class="text-[12px] font-bold text-[#e2e8f0]">等待 101 实时出装数据</span>
          <span class="text-[10.5px] text-[#94a3b8]">
            进局后自动拉取加点、核心三件套与 6 神装补强池
          </span>
        </div>

        <div
          v-else
          class="flex min-h-0 flex-1 flex-col"
          :class="
            totalAdvisoryCount === 0
              ? 'justify-between gap-2'
              : isDense
                ? 'gap-1'
                : 'gap-1.5'
          "
        >
          <!-- C1. Compact Row: Skill Priority + Starter + Boots -->
          <div
            v-if="topSkill || starterItems.length || bootIds.length"
            class="grid shrink-0 grid-cols-3 gap-1.5 rounded-lg border border-white/[0.08] bg-[#121826]/[0.95] px-2"
            :class="isDense ? 'py-1' : 'py-1.5'"
          >
            <!-- Skill Priority -->
            <div class="flex min-w-0 flex-col justify-between border-r border-white/[0.08] pr-1.5">
              <div class="flex items-center justify-between gap-1 text-[10px] leading-none">
                <span class="font-semibold text-[#94a3b8]">加点</span>
                <span v-if="topSkill" class="num font-bold text-[#6ee7b7]">
                  {{ pct(topSkill.winRate) }}
                </span>
              </div>
              <div
                v-if="topSkill"
                class="mt-1 flex items-center gap-1 leading-none"
              >
                <span
                  v-if="skillMainLabel"
                  class="shrink-0 rounded border border-[#38d9e8]/55 bg-[#38d9e8]/18 px-1 py-[1px] text-[10.5px] font-black text-[#fff]"
                >
                  {{ skillMainLabel }}
                </span>
                <span class="num truncate text-[10.5px] font-bold text-[#7dd3fc]">
                  {{ topSkill.qwe.slice(0, 3).join(">") }}
                </span>
              </div>
              <div v-else class="mt-1 text-[10.5px] text-[#64748b]">—</div>
            </div>

            <!-- Starter Icons -->
            <div class="flex min-w-0 flex-col justify-between border-r border-white/[0.08] pr-1.5">
              <div class="flex items-center justify-between gap-1 text-[10px] leading-none">
                <span class="font-semibold text-[#94a3b8]">出门</span>
                <span v-if="build?.starter?.[0]" class="num font-bold text-[#6ee7b7]">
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
              <div class="flex items-center justify-between gap-1 text-[10px] leading-none">
                <span class="font-semibold text-[#94a3b8]">鞋子</span>
                <span v-if="build?.boots?.[0]" class="num font-bold text-[#6ee7b7]">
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
            class="flex shrink-0 flex-col gap-1 rounded-lg border border-[#38d9e8]/35 bg-gradient-to-br from-[#0d2032]/[0.92] to-[#0c1220]/[0.95] px-2"
            :class="collapseGuideInsights ? 'py-1' : 'py-1.5'"
          >
            <div class="flex items-center justify-between gap-1.5 text-[10px] leading-none">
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
            <div class="mb-1 flex items-center justify-between text-[10px] leading-none">
              <span class="font-bold text-[#e2e8f0]">核心三件套</span>
              <span class="font-semibold text-[#6ee7b7]">绿框 = 已购</span>
            </div>

            <div class="flex flex-col" :class="isDense ? 'gap-1' : 'gap-1.5'">
              <div
                v-for="(row, rIdx) in coreRoutes"
                :key="rIdx"
                class="flex items-center justify-between gap-1.5 rounded-md border px-1.5 py-1"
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
                  <div class="mt-0.5 text-[9.5px] font-semibold text-[#94a3b8]">
                    选 {{ pct(row.pickRate) }}
                  </div>
                </div>
              </div>
            </div>
          </div>

          <!-- C3. 满装补强 / 备选神装池 (Rich 6-Item Grid) -->
          <div
            v-if="situationalPoolIds.length"
            class="flex shrink-0 flex-col rounded-lg border border-white/[0.08] bg-[#121826]/[0.95] px-2"
            :class="isDense ? 'py-1' : 'py-1.5'"
          >
            <div class="mb-1 flex items-center justify-between gap-1 text-[10px] leading-none">
              <span class="font-bold text-[#e2e8f0]">满装补强 · 备选神装</span>
              <span
                v-if="topFullBuildWinRate !== null && !isPivotedArchetype"
                class="num rounded border border-[#34d399]/40 bg-[#072e24]/90 px-1.5 py-[1.5px] text-[9.5px] font-bold leading-none text-[#6ee7b7]"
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
                  class="mt-0.5 w-full truncate text-center leading-tight"
                  :class="[
                    isDense ? 'text-[9px]' : 'text-[9.5px]',
                    isItemOwned(iid) ? 'font-bold text-[#6ee7b7]' : 'font-medium text-[#cbd5e1]',
                  ]"
                >
                  {{ itemName(iid) }}
                </span>
              </div>
            </div>
          </div>

          <!-- Compact Baseline Status Bar when zero advisories so space feels intentional -->
          <div
            v-if="totalAdvisoryCount === 0 && tactics"
            class="flex shrink-0 items-center justify-between rounded-lg border border-[#34d399]/25 bg-[#0b1f1c]/80 px-2 py-1 text-[10.5px]"
          >
            <span class="font-semibold text-[#6ee7b7]">敌方装备监测中 · 暂无紧急针对项</span>
            <span class="text-[#94a3b8]">按核心三件套推进</span>
          </div>
        </div>
      </div>

      <!-- 4. Footer: Live Next Item Goal + Tabular Gold -->
      <div
        class="flex shrink-0 items-center justify-between gap-2 border-t border-white/[0.09] pt-1 text-[10.5px] leading-none"
      >
        <div v-if="nextGoal" class="flex min-w-0 flex-1 items-center gap-1.5">
          <img
            v-if="nextGoal.iconUrl || itemIcon(nextGoal.itemId)"
            :src="nextGoal.iconUrl || itemIcon(nextGoal.itemId)"
            :alt="nextGoal.itemName"
            decoding="async"
            width="16"
            height="16"
            class="h-4 w-4 shrink-0 rounded border object-cover"
            :class="nextGoal.goldDeficit <= 0 ? 'border-[#34d399]' : 'border-white/20'"
          />
          <span class="min-w-0 truncate text-[#cbd5e1]" :title="nextGoal.itemName">
            下一件 <b class="font-bold text-[#f8fafc]">{{ nextGoal.itemName }}</b>
            <span class="mx-1 text-[#64748b]">·</span>
            <span
              v-if="nextGoal.goldDeficit <= 0"
              class="font-extrabold text-[#34d399]"
            >
              可购 ✓
            </span>
            <span v-else class="num font-bold text-[#fde68a]">
              差 {{ Math.ceil(nextGoal.goldDeficit).toLocaleString("en-US") }}G
            </span>
          </span>
        </div>
        <span v-else class="truncate text-[#94a3b8]">点击穿透 · 退局即隐</span>

        <span
          v-if="liveStore.client.connected"
          class="num inline-flex shrink-0 items-center gap-1 font-extrabold text-[#fef08a]"
        >
          <svg class="h-3 w-3 shrink-0" viewBox="0 0 16 16" fill="none" aria-hidden="true">
            <circle cx="8" cy="8" r="6.75" fill="#d99b26" stroke="#fef08a" stroke-width="1.1" />
            <circle cx="8" cy="8" r="4.3" stroke="#78350f" stroke-opacity="0.55" stroke-width="0.9" />
            <path d="M8 4.9L9.85 8L8 11.1L6.15 8L8 4.9Z" fill="#fef9c3" />
          </svg>
          {{ formattedCurrentGold }} G
        </span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.hex-scroll {
  scrollbar-width: none;
}
.hex-scroll::-webkit-scrollbar {
  display: none;
}
</style>
