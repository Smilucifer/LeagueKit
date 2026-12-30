<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { useAppStore } from "@/stores/app";
import { useMatchesStore } from "@/stores/matches";
import { safeInvoke } from "@/lib/tauri";
import { cachedIconUrl } from "@/lib/iconCache";
import { hexRarityBadgeClass, hexValueTierClass } from "@/lib/scoreTheme";
import type { HexAugmentRankRow, HexHeroRankRow, PersonalAugmentAudit } from "@/types/ipc";
import { Sparkles, Search, RefreshCw, ArrowUpDown, Trophy, Flame, Info, ChevronLeft, ChevronRight, BarChart3 } from "lucide-vue-next";

const appStore = useAppStore();
const matchesStore = useMatchesStore();

type SubMode = "augments" | "heroes" | "personal";
type HeroDataSource = "highElo" | "hex101";
type RarityFilter = "all" | "kPrismatic" | "kGold" | "kSilver";
type TierFilter = "all" | "夯" | "顶级" | "人上人" | "NPC" | "拉完了";
type AugSortKey = "winRate" | "avgValueDelta" | "pickRate" | "coveredHeroCount";
type HeroSortKey = "rank" | "winRate" | "pickRate";

const subMode = ref<SubMode>("augments");
const heroSource = ref<HeroDataSource>(
  appStore.layout.draftRatingSource === "hex101" ? "hex101" : "highElo"
);
const query = ref("");
const rarityFilter = ref<RarityFilter>("all");
const tierFilter = ref<TierFilter>("all");
const augSortKey = ref<AugSortKey>("winRate");
const augSortDesc = ref(true);
const heroSortKey = ref<HeroSortKey>("winRate");
const heroSortDesc = ref(true);
const expandedAugId = ref<number | null>(null);
const page = ref(1);
const pageSize = 40;
const personalAudit = ref<PersonalAugmentAudit | null>(null);
const personalLoading = ref(false);
const personalError = ref<string | null>(null);
const ownerPuuid = computed(() => {
  const { connected, summoner } = appStore.connection;
  return connected === false ? null : summoner?.puuid?.trim() || null;
});
let personalReqSeq = 0;

async function loadPersonalAudit() {
  const puuid = ownerPuuid.value;
  if (!puuid) return;
  const seq = ++personalReqSeq;
  personalLoading.value = true;
  personalError.value = null;
  try {
    const res = await safeInvoke<PersonalAugmentAudit>("get_personal_augment_audit", {
      puuid,
      minGames: 5,
    });
    if (seq !== personalReqSeq) return;
    if (res?.puuid === puuid) {
      const rewrite = <T extends { iconUrl: string }>(rows: T[]) =>
        rows.map((r) => (r.iconUrl ? { ...r, iconUrl: cachedIconUrl(r.iconUrl) } : r));
      res.topBest = rewrite(res.topBest);
      res.topTraps = rewrite(res.topTraps);
      personalAudit.value = res;
    } else {
      personalAudit.value = null;
    }
  } catch (err) {
    if (seq !== personalReqSeq) return;
    personalError.value = err instanceof Error ? err.message : String(err);
  } finally {
    if (seq === personalReqSeq) personalLoading.value = false;
  }
}

const snap = computed(() => matchesStore.hexData);

const tierOrder: TierFilter[] = ["all", "夯", "顶级", "人上人", "NPC", "拉完了"];

const tierCounts = computed(() => {
  const counts: Record<string, number> = {
    all: snap.value.augments.length,
    夯: 0,
    顶级: 0,
    人上人: 0,
    NPC: 0,
    拉完了: 0,
  };
  for (const row of snap.value.augments) {
    if (counts[row.valueTier] !== undefined) counts[row.valueTier] += 1;
  }
  return counts;
});

const filteredAugments = computed<HexAugmentRankRow[]>(() => {
  const q = query.value.trim().toLowerCase();
  let list = snap.value.augments.filter((row) => {
    if (rarityFilter.value !== "all" && row.level !== rarityFilter.value) return false;
    if (tierFilter.value !== "all" && row.valueTier !== tierFilter.value) return false;
    if (!q) return true;
    if (row.name.toLowerCase().includes(q) || row.tooltip.toLowerCase().includes(q)) return true;
    return row.bestHeroIds.some((cid) => {
      const meta = matchesStore.championMeta(cid);
      return meta ? meta.name.toLowerCase().includes(q) || meta.title.toLowerCase().includes(q) : false;
    });
  });
  const key = augSortKey.value;
  const dir = augSortDesc.value ? -1 : 1;
  list = [...list].sort((a, b) => (a[key] - b[key]) * dir);
  return list;
});

const hasHighEloHeroes = computed(() => (snap.value.highEloHeroes?.length ?? 0) > 0);
const usingHighEloHeroes = computed(
  () => heroSource.value === "highElo" && hasHighEloHeroes.value
);

watch(
  () => appStore.layout.draftRatingSource,
  (src) => {
    heroSource.value = src === "hex101" ? "hex101" : "highElo";
  }
);

const partnerMap101 = computed(() => {
  const m = new Map<number, HexHeroRankRow["partners"]>();
  for (const h of snap.value.heroes) {
    if (h.partners.length > 0) m.set(h.championId, h.partners);
  }
  return m;
});

const activeHeroPool = computed<HexHeroRankRow[]>(() => {
  if (usingHighEloHeroes.value && snap.value.highEloHeroes) {
    const pMap = partnerMap101.value;
    return snap.value.highEloHeroes.map((row) =>
      row.partners.length > 0
        ? row
        : { ...row, partners: pMap.get(row.championId) ?? [] }
    );
  }
  return snap.value.heroes;
});

const filteredHeroes = computed<HexHeroRankRow[]>(() => {
  const q = query.value.trim().toLowerCase();
  let list = activeHeroPool.value.filter((row) => {
    if (!q) return true;
    const meta = matchesStore.championMeta(row.championId);
    if (!meta) return String(row.championId).includes(q);
    return (
      meta.name.toLowerCase().includes(q) ||
      meta.title.toLowerCase().includes(q) ||
      meta.key.toLowerCase().includes(q)
    );
  });
  const key = heroSortKey.value;
  const dir = heroSortDesc.value ? -1 : 1;
  list = [...list].sort((a, b) => (a[key] - b[key]) * dir);
  return list;
});

const totalItems = computed(() =>
  subMode.value === "augments" ? filteredAugments.value.length : filteredHeroes.value.length
);
const totalPages = computed(() => Math.max(1, Math.ceil(totalItems.value / pageSize)));
const safePage = computed(() => Math.min(page.value, totalPages.value));

watch(subMode, () => {
  query.value = "";
  page.value = 1;
  expandedAugId.value = null;
});

watch([subMode, ownerPuuid], ([mode, puuid]) => {
  personalReqSeq++;
  personalAudit.value = null;
  personalError.value = null;
  personalLoading.value = false;
  if (mode === "personal" && puuid) void loadPersonalAudit();
}, { flush: "sync" });

watch([query, rarityFilter, tierFilter, augSortKey, augSortDesc, heroSortKey, heroSortDesc, heroSource], () => {
  page.value = 1;
});

watch(totalPages, (tp) => {
  if (page.value > tp) page.value = tp;
});

const pagedAugments = computed(() => {
  const start = (safePage.value - 1) * pageSize;
  return filteredAugments.value.slice(start, start + pageSize);
});
const pagedHeroes = computed(() => {
  const start = (safePage.value - 1) * pageSize;
  return filteredHeroes.value.slice(start, start + pageSize);
});

onMounted(() => {
  void matchesStore.ensureHexData(false);
});

function toggleAugSort(key: AugSortKey) {
  if (augSortKey.value === key) {
    augSortDesc.value = !augSortDesc.value;
  } else {
    augSortKey.value = key;
    augSortDesc.value = true;
  }
}

function toggleHeroSort(key: HeroSortKey) {
  if (heroSortKey.value === key) {
    heroSortDesc.value = !heroSortDesc.value;
  } else {
    heroSortKey.value = key;
    heroSortDesc.value = key !== "rank";
  }
}

function valueTierBadgeClass(tier: string): string {
  return hexValueTierClass(tier);
}

function tierFilterBtnClass(t: TierFilter): string {
  if (tierFilter.value === t) {
    return "border-[#f0d9a0] bg-[#241d13] text-[#f0d9a0]";
  }
  if (t === "all") {
    return "border-[#9a7b42]/30 bg-[#191613] text-[#a99e8e] hover:border-[#9a7b42]/60 hover:text-[#f5efe6]";
  }
  return `${valueTierBadgeClass(t)} opacity-80 hover:opacity-100`;
}

function rarityBorderClass(level: string): string {
  if (level === "kPrismatic") return "border-[#c084fc] bg-[#1e132b]";
  if (level === "kGold") return "border-[#d8b46a] bg-[#241b0b]";
  return "border-[#a99e8e]/55 bg-[#191613]";
}

function rarityPillClass(level: string): string {
  return hexRarityBadgeClass(level);
}

function heroTierClass(tier: string): string {
  switch (tier) {
    case "T0":
      return "border-[#d8b46a] bg-[#241b0b] text-[#f0d9a0]";
    case "T1":
      return "border-[#c084fc]/60 bg-[#1e132b] text-[#e9d5ff]";
    case "T2":
      return "border-[#7aa2f7]/55 bg-[#7aa2f7]/14 text-[#93c5fd]";
    case "T3":
      return "border-[#9a7b42]/35 bg-[#191613] text-[#a99e8e]";
    default:
      return "border-[#d9778a]/55 bg-[#d9778a]/15 text-[#fda4af]";
  }
}

function formatPct(v: number): string {
  return (v * 100).toFixed(2) + "%";
}

function formatDelta(v: number): string {
  const pct = (v * 100).toFixed(2);
  return (v >= 0 ? "+" : "") + pct + "%";
}

function formatDate(d: string): string {
  if (d.length === 8) return d.slice(0, 4) + "-" + d.slice(4, 6) + "-" + d.slice(6, 8);
  return d || "—";
}
</script>

<template>
  <div class="mx-auto flex max-w-[1280px] flex-col gap-3.5">
    <!-- Top Mode Switch, Search & Data Source Toolbar -->
    <div class="gilded-frame chamfer-md">
      <div class="chamfer-md flex flex-wrap items-center justify-between gap-3 bg-[#13110f] px-4 py-3">
        <div class="flex flex-wrap items-center gap-3">
          <div class="mac-segmented chamfer-sm" role="tablist" aria-label="海克斯数据视图模式">
            <button
              type="button"
              role="tab"
              :aria-selected="subMode === 'augments'"
              :class="subMode === 'augments' ? 'is-active' : ''"
              @click="subMode = 'augments'"
            >
              <span class="inline-flex items-center gap-1.5 whitespace-nowrap">
                <Sparkles class="h-3.5 w-3.5" />
                强化价值五档榜
              </span>
            </button>
            <button
              type="button"
              role="tab"
              :aria-selected="subMode === 'heroes'"
              :class="subMode === 'heroes' ? 'is-active' : ''"
              @click="subMode = 'heroes'"
            >
              <span class="inline-flex items-center gap-1.5 whitespace-nowrap">
                <Trophy class="h-3.5 w-3.5" />
                英雄强度榜
              </span>
            </button>
            <button
              type="button"
              role="tab"
              :aria-selected="subMode === 'personal'"
              :class="subMode === 'personal' ? 'is-active' : ''"
              @click="subMode = 'personal'"
            >
              <span class="inline-flex items-center gap-1.5 whitespace-nowrap">
                <BarChart3 class="h-3.5 w-3.5" />
                个人符文审计
              </span>
            </button>
          </div>

          <div v-if="subMode !== 'personal'" class="relative flex items-center">
            <Search class="pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-[#d8b46a]/80" />
            <input
              v-model="query"
              type="text"
              :placeholder="subMode === 'augments' ? '搜索强化名 / 效果 / 适配英雄...' : '搜索英雄名 / 称号...'"
              class="chamfer-sm h-8 w-60 border border-[#9a7b42]/35 bg-[#0b0a09] pl-8 pr-3 text-[12px] text-[#f5efe6] placeholder-[#a99e8e] outline-none transition-colors focus:border-[#d8b46a]"
            />
          </div>

          <div v-if="subMode === 'augments'" class="flex items-center gap-1">
            <button
              v-for="opt in [
                { id: 'all' as RarityFilter, label: '全部品质' },
                { id: 'kPrismatic' as RarityFilter, label: '棱彩' },
                { id: 'kGold' as RarityFilter, label: '黄金' },
                { id: 'kSilver' as RarityFilter, label: '白银' },
              ]"
              :key="opt.id"
              type="button"
              class="chamfer-sm cursor-pointer whitespace-nowrap border px-2.5 py-1 text-[11px] font-semibold transition-colors"
              :class="
                rarityFilter === opt.id
                  ? 'border-[#d8b46a] bg-[#241d13] text-[#f0d9a0]'
                  : 'border-[#9a7b42]/25 bg-[#191613] text-[#a99e8e] hover:border-[#9a7b42]/55 hover:text-[#f5efe6]'
              "
              @click="rarityFilter = opt.id"
            >
              {{ opt.label }}
            </button>
          </div>
          <div v-if="subMode === 'heroes'" class="flex items-center gap-1">
            <button
              v-for="opt in [
                { id: 'highElo' as HeroDataSource, label: '全球高分' },
                { id: 'hex101' as HeroDataSource, label: '101 国服' },
              ]"
              :key="opt.id"
              type="button"
              class="chamfer-sm cursor-pointer whitespace-nowrap border px-2.5 py-1 text-[11px] font-semibold transition-colors disabled:cursor-not-allowed disabled:opacity-45"
              :disabled="opt.id === 'highElo' && !hasHighEloHeroes"
              :class="
                heroSource === opt.id
                  ? 'border-[#d8b46a] bg-[#241d13] text-[#f0d9a0]'
                  : 'border-[#9a7b42]/25 bg-[#191613] text-[#a99e8e] hover:border-[#9a7b42]/55 hover:text-[#f5efe6]'
              "
              @click="heroSource = opt.id"
            >
              {{ opt.label }}
            </button>
          </div>
        </div>

        <div class="flex items-center gap-2 text-[11px]">
          <span class="num font-tech chamfer-sm whitespace-nowrap border border-[#9a7b42]/30 bg-[#191613] px-2.5 py-1 text-[#a99e8e]">
            {{
              subMode === "heroes" && usingHighEloHeroes
                ? `全球高分口径${snap.highEloVersion ? " · v" + snap.highEloVersion : ""}`
                : `101 全局口径 · ${formatDate(snap.dtstatdate)}`
            }}
          </span>
          <button
            type="button"
            class="chamfer-sm inline-flex h-7 cursor-pointer items-center gap-1.5 whitespace-nowrap border border-[#9a7b42]/45 bg-[#191613] px-2.5 font-semibold text-[#f5efe6] transition-colors hover:border-[#d8b46a] hover:bg-[#241d13] hover:text-[#f0d9a0] disabled:opacity-50"
            :disabled="matchesStore.hexLoading"
            @click="matchesStore.ensureHexData(true)"
          >
            <RefreshCw class="h-3 w-3" :class="matchesStore.hexLoading ? 'animate-spin' : ''" />
            刷新数据
          </button>
        </div>
      </div>
    </div>

    <!-- Secondary 5-Tier Filter Strip -->
    <div v-if="subMode === 'augments'" class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex flex-wrap items-center gap-1.5">
        <button
          v-for="t in tierOrder"
          :key="t"
          type="button"
          class="chamfer-sm inline-flex cursor-pointer items-center gap-1.5 whitespace-nowrap border px-2.5 py-1 text-[11.5px] font-semibold transition-all"
          :class="tierFilterBtnClass(t)"
          @click="tierFilter = t"
        >
          <span>{{ t === "all" ? "全部档位" : t }}</span>
          <span class="num font-tech text-[10.5px] opacity-85">{{ tierCounts[t] ?? 0 }}</span>
        </button>
      </div>
      <div class="flex items-center gap-1.5 text-[11px] text-[#a99e8e]">
        <Info class="h-3.5 w-3.5 shrink-0 text-[#d8b46a]" />
        <span>平均收益为全局胜率相对 50% 基准的差值（ΔWR）；点击任意强化可展开完整中文效果</span>
      </div>
    </div>

    <!-- Optional Snapshot Notice -->
    <div
      v-if="snap.notice"
      class="chamfer-sm border border-[#d8b46a]/50 bg-[#241b0b] px-3.5 py-2 text-[11.5px] text-[#f0d9a0]"
    >
      {{ snap.notice }}
    </div>

    <!-- Mode 1: Augment 5-Tier Value Table -->
    <div v-if="subMode === 'augments'" class="gilded-frame chamfer-md">
      <div class="chamfer-md overflow-x-auto bg-[#13110f]">
        <div
          class="grid grid-cols-[minmax(184px,1.4fr)_76px_88px_88px_78px_minmax(216px,1fr)] items-center gap-3 border-b border-[#9a7b42]/35 bg-[#0e0c0a] px-4 py-2.5 text-[11px] font-bold tracking-wide text-[#f0d9a0]"
        >
          <div class="flex items-center gap-2">
            <span class="diamond-rivet" />
            <span>海克斯强化</span>
          </div>
          <div class="text-center">五档评级</div>
          <button
            type="button"
            class="inline-flex cursor-pointer items-center justify-end gap-1 whitespace-nowrap transition-colors hover:text-[#f5efe6]"
            @click="toggleAugSort('winRate')"
          >
            <span>全局胜率</span>
            <ArrowUpDown class="h-3 w-3" :class="augSortKey === 'winRate' ? 'text-[#d8b46a]' : 'text-[#a99e8e]'" />
          </button>
          <button
            type="button"
            class="inline-flex cursor-pointer items-center justify-end gap-1 whitespace-nowrap transition-colors hover:text-[#f5efe6]"
            @click="toggleAugSort('avgValueDelta')"
          >
            <span>平均收益</span>
            <ArrowUpDown class="h-3 w-3" :class="augSortKey === 'avgValueDelta' ? 'text-[#d8b46a]' : 'text-[#a99e8e]'" />
          </button>
          <button
            type="button"
            class="inline-flex cursor-pointer items-center justify-end gap-1 whitespace-nowrap transition-colors hover:text-[#f5efe6]"
            @click="toggleAugSort('pickRate')"
          >
            <span>选取率</span>
            <ArrowUpDown class="h-3 w-3" :class="augSortKey === 'pickRate' ? 'text-[#d8b46a]' : 'text-[#a99e8e]'" />
          </button>
          <button
            type="button"
            class="inline-flex cursor-pointer items-center justify-start gap-1 whitespace-nowrap transition-colors hover:text-[#f5efe6]"
            @click="toggleAugSort('coveredHeroCount')"
          >
            <span>强适配英雄</span>
            <ArrowUpDown class="h-3 w-3" :class="augSortKey === 'coveredHeroCount' ? 'text-[#d8b46a]' : 'text-[#a99e8e]'" />
          </button>
        </div>

        <div v-if="matchesStore.hexLoading && filteredAugments.length === 0" class="px-6 py-14 text-center text-[12.5px] text-[#a99e8e]">
          正在拉取 101 海克斯强化价值榜与 gtimg 强化图标目录...
        </div>

        <div v-else-if="filteredAugments.length === 0" class="px-6 py-14 text-center text-[12.5px] text-[#a99e8e]">
          未找到匹配的海克斯强化
        </div>

        <div v-else class="divide-y divide-[#9a7b42]/15">
          <div v-for="row in pagedAugments" :key="row.augmentId">
            <div
              role="button"
              tabindex="0"
              :aria-expanded="expandedAugId === row.augmentId"
              class="grid cursor-pointer grid-cols-[minmax(184px,1.4fr)_76px_88px_88px_78px_minmax(216px,1fr)] items-center gap-3 px-4 py-2.5 transition-colors hover:bg-[#191613]/90 focus-visible:outline-1 focus-visible:outline-[#d8b46a]"
              :class="expandedAugId === row.augmentId ? 'bg-[#191613]/80' : ''"
              @click="expandedAugId = expandedAugId === row.augmentId ? null : row.augmentId"
              @keydown.enter.space.prevent="expandedAugId = expandedAugId === row.augmentId ? null : row.augmentId"
            >
              <div class="flex min-w-0 items-center gap-2.5">
                <div
                  class="chamfer-sm grid h-9 w-9 shrink-0 place-items-center overflow-hidden border p-0.5"
                  :class="rarityBorderClass(row.level)"
                >
                  <img
                    v-if="row.iconUrl"
                    :src="row.iconUrl"
                    :alt="row.name"
                    loading="lazy"
                    decoding="async"
                    class="h-full w-full object-contain"
                  />
                  <Flame v-else class="h-4 w-4 text-[#c084fc]" />
                </div>
                <div class="min-w-0">
                  <div class="flex items-center gap-1.5">
                    <span class="truncate text-[13px] font-bold text-[#f5efe6]">{{ row.name }}</span>
                    <span
                      class="shrink-0 whitespace-nowrap border px-1.5 py-0.5 text-[10.5px] font-semibold leading-none"
                      :class="rarityPillClass(row.level)"
                    >
                      {{ row.levelZh }}
                    </span>
                  </div>
                  <div class="mt-0.5 truncate text-[12px] text-[#a99e8e]">
                    {{ row.tooltip || "暂无效果说明" }}
                  </div>
                </div>
              </div>

              <div class="flex justify-center">
                <span
                  class="chamfer-sm inline-flex min-w-[54px] justify-center whitespace-nowrap border px-2 py-0.5 text-[11.5px] font-bold tracking-wide"
                  :class="valueTierBadgeClass(row.valueTier)"
                >
                  {{ row.valueTier }}
                </span>
              </div>

              <div
                class="num font-tech whitespace-nowrap text-right text-[13.5px] font-bold"
                :class="
                  row.winRate >= 0.55
                    ? 'text-[#f0d9a0]'
                    : row.winRate >= 0.515
                      ? 'text-[#52e0a8]'
                      : row.winRate <= 0.48
                        ? 'text-[#fda4af]'
                        : 'text-[#f5efe6]'
                "
              >
                {{ formatPct(row.winRate) }}
              </div>

              <div
                class="num font-tech whitespace-nowrap text-right text-[12.5px] font-bold"
                :class="row.avgValueDelta >= 0 ? 'text-[#52e0a8]' : 'text-[#fda4af]'"
              >
                {{ formatDelta(row.avgValueDelta) }}
              </div>

              <div class="num font-tech whitespace-nowrap text-right text-[12px] text-[#a99e8e]">
                {{ formatPct(row.pickRate) }}
              </div>

              <div class="flex items-center gap-1.5">
                <span class="num font-tech min-w-[44px] shrink-0 whitespace-nowrap text-[12px] text-[#a99e8e]">
                  {{ row.coveredHeroCount }} 席
                </span>
                <div class="flex items-center gap-1">
                  <template v-for="cid in row.bestHeroIds.slice(0, 6)" :key="cid">
                    <img
                      v-if="matchesStore.championMeta(cid)?.iconUrl"
                      :src="matchesStore.championMeta(cid)!.iconUrl"
                      :alt="matchesStore.championMeta(cid)!.name"
                      :title="matchesStore.championMeta(cid)!.name"
                      loading="lazy"
                      decoding="async"
                      class="h-6 w-6 border border-[#9a7b42]/35 object-cover"
                    />
                  </template>
                </div>
              </div>
            </div>

            <!-- Expanded Augment Detail Drawer -->
            <div
              v-if="expandedAugId === row.augmentId"
              class="border-t border-[#9a7b42]/20 border-l-[3px] border-l-[#d8b46a] bg-[#191613] px-4 py-3 text-[12px] text-[#f5efe6]"
            >
              <div class="leading-relaxed text-[#f5efe6]">{{ row.tooltip || "暂无官方效果文本" }}</div>
              <div class="mt-2.5 flex flex-wrap items-center gap-2 text-[11px] text-[#a99e8e]">
                <span class="num font-tech whitespace-nowrap text-[#f0d9a0]">胜率排名 #{{ row.winRank }}</span>
                <span>·</span>
                <span class="num font-tech whitespace-nowrap text-[#f0d9a0]">选取排名 #{{ row.pickRank }}</span>
                <span>·</span>
                <span>101 推荐强适配英雄（<span class="num font-tech">{{ row.coveredHeroCount }}</span> 位）：</span>
                <span
                  v-for="cid in row.bestHeroIds"
                  :key="cid"
                  class="chamfer-sm inline-flex items-center gap-1 whitespace-nowrap border border-[#9a7b42]/30 bg-[#13110f] px-1.5 py-0.5 text-[#f5efe6]"
                >
                  <img
                    v-if="matchesStore.championMeta(cid)?.iconUrl"
                    :src="matchesStore.championMeta(cid)!.iconUrl"
                    :alt="matchesStore.championMeta(cid)!.name"
                    loading="lazy"
                    decoding="async"
                    class="h-4 w-4 border border-[#9a7b42]/30 object-cover"
                  />
                  {{ matchesStore.championMeta(cid)?.name ?? ("#" + cid) }}
                </span>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- Mode 2: Hero Strength Table -->
    <div v-else-if="subMode === 'heroes'" class="gilded-frame chamfer-md">
      <div class="chamfer-md overflow-x-auto bg-[#13110f]">
        <div
          class="grid grid-cols-[64px_minmax(190px,1.2fr)_72px_104px_96px_minmax(240px,1.5fr)] items-center gap-3 border-b border-[#9a7b42]/35 bg-[#0e0c0a] px-4 py-2.5 text-[11px] font-bold tracking-wide text-[#f0d9a0]"
        >
          <button
            type="button"
            class="inline-flex cursor-pointer items-center gap-1 whitespace-nowrap transition-colors hover:text-[#f5efe6]"
            @click="toggleHeroSort('rank')"
          >
            <span>排名</span>
            <ArrowUpDown class="h-3 w-3" :class="heroSortKey === 'rank' ? 'text-[#d8b46a]' : 'text-[#a99e8e]'" />
          </button>
          <div class="flex items-center gap-2">
            <span class="diamond-rivet" />
            <span>海克斯英雄</span>
          </div>
          <div class="text-center">梯队</div>
          <button
            type="button"
            class="inline-flex cursor-pointer items-center justify-end gap-1 whitespace-nowrap transition-colors hover:text-[#f5efe6]"
            @click="toggleHeroSort('winRate')"
          >
            <span>海斗胜率</span>
            <ArrowUpDown class="h-3 w-3" :class="heroSortKey === 'winRate' ? 'text-[#d8b46a]' : 'text-[#a99e8e]'" />
          </button>
          <button
            type="button"
            class="inline-flex cursor-pointer items-center justify-end gap-1 whitespace-nowrap transition-colors hover:text-[#f5efe6]"
            @click="toggleHeroSort('pickRate')"
          >
            <span>选取率</span>
            <ArrowUpDown class="h-3 w-3" :class="heroSortKey === 'pickRate' ? 'text-[#d8b46a]' : 'text-[#a99e8e]'" />
          </button>
          <div>最佳组合搭档（101 胜率）</div>
        </div>

        <div v-if="matchesStore.hexLoading && filteredHeroes.length === 0" class="px-6 py-14 text-center text-[12.5px] text-[#a99e8e]">
          正在拉取 101 海克斯英雄强度榜...
        </div>

        <div v-else-if="filteredHeroes.length === 0" class="px-6 py-14 text-center text-[12.5px] text-[#a99e8e]">
          未找到匹配的英雄
        </div>

        <div v-else class="divide-y divide-[#9a7b42]/15">
          <div
            v-for="row in pagedHeroes"
            :key="row.championId"
            class="grid grid-cols-[64px_minmax(190px,1.2fr)_72px_104px_96px_minmax(240px,1.5fr)] items-center gap-3 px-4 py-2.5 transition-colors hover:bg-[#191613]/90"
          >
            <div
              class="num font-tech flex items-center gap-1.5 whitespace-nowrap text-[13px] font-bold"
              :class="row.rank <= 3 ? 'text-[#f0d9a0]' : 'text-[#a99e8e]'"
            >
              <span>#{{ row.rank }}</span>
            </div>

            <div class="flex min-w-0 items-center gap-2.5">
              <img
                v-if="matchesStore.championMeta(row.championId)?.iconUrl"
                :src="matchesStore.championMeta(row.championId)!.iconUrl"
                :alt="matchesStore.championMeta(row.championId)!.name"
                loading="lazy"
                decoding="async"
                class="h-9 w-9 shrink-0 border border-[#9a7b42]/40 object-cover"
              />
              <div class="min-w-0">
                <div class="truncate text-[13px] font-bold text-[#f5efe6]">
                  {{ matchesStore.championMeta(row.championId)?.name ?? ("英雄 #" + row.championId) }}
                </div>
                <div class="truncate text-[12px] text-[#a99e8e]">
                  {{ matchesStore.championMeta(row.championId)?.title ?? "" }}
                </div>
              </div>
            </div>

            <div class="flex justify-center">
              <span
                class="num font-tech chamfer-sm inline-flex min-w-[38px] justify-center whitespace-nowrap border px-2 py-0.5 text-[11.5px] font-bold"
                :class="heroTierClass(row.tierLabel)"
              >
                {{ row.tierLabel }}
              </span>
            </div>

            <div
              class="num font-tech whitespace-nowrap text-right text-[13.5px] font-bold"
              :class="
                row.winRate >= 0.54
                  ? 'text-[#f0d9a0]'
                  : row.winRate >= 0.51
                    ? 'text-[#52e0a8]'
                    : row.winRate <= 0.48
                      ? 'text-[#fda4af]'
                      : 'text-[#f5efe6]'
              "
            >
              {{ formatPct(row.winRate) }}
            </div>

            <div class="num font-tech whitespace-nowrap text-right text-[12px] text-[#a99e8e]">
              {{ formatPct(row.pickRate) }}
            </div>

            <div class="flex flex-wrap items-center gap-1.5">
              <div
                v-for="p in row.partners.slice(0, 5)"
                :key="p.championId"
                class="chamfer-sm inline-flex items-center gap-1 whitespace-nowrap border border-[#9a7b42]/25 bg-[#191613] px-1.5 py-0.5"
                :title="(matchesStore.championMeta(p.championId)?.name ?? p.championId) + ' 搭档胜率 ' + formatPct(p.winRate)"
              >
                <img
                  v-if="matchesStore.championMeta(p.championId)?.iconUrl"
                  :src="matchesStore.championMeta(p.championId)!.iconUrl"
                  :alt="matchesStore.championMeta(p.championId)!.name"
                  loading="lazy"
                  decoding="async"
                  class="h-5 w-5 border border-[#9a7b42]/30 object-cover"
                />
                <span class="num font-tech text-[12px] text-[#f5efe6]">{{ (p.winRate * 100).toFixed(1) }}%</span>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- Mode 3: Personal Augment Audit -->
    <div v-else-if="subMode === 'personal'" class="flex flex-col gap-3">
      <div class="gilded-frame chamfer-md">
        <div class="chamfer-md flex flex-wrap items-center justify-between gap-2 bg-[#13110f] px-4 py-3">
          <div>
            <div class="flex items-center gap-2">
              <span class="diamond-rivet" />
              <span class="text-[14px] font-bold tracking-wide text-[#f0d9a0]">我的个人海克斯符文胜率审计</span>
            </div>
            <div class="mt-0.5 text-[12px] text-[#a99e8e]">
              <template v-if="personalAudit && personalAudit.scannedGames > 0">
                统计口径：本地已存 <span class="num font-tech text-[#f5efe6]">{{ personalAudit.scannedGames }}</span> 场有效海斗对局（仅展示样本 ≥ <span class="num font-tech text-[#f5efe6]">{{ personalAudit.minGames }}</span> 场，共 <span class="num font-tech text-[#f0d9a0]">{{ personalAudit.qualifiedCount }}</span> 枚达标）
              </template>
              <template v-else>
                纯本地 SQLite 只读统计，零网络请求；先在「战绩查询」同步本账号海斗对局即可生成
              </template>
            </div>
          </div>
          <button
            type="button"
            class="chamfer-sm inline-flex h-7 cursor-pointer items-center gap-1.5 whitespace-nowrap border border-[#9a7b42]/45 bg-[#191613] px-2.5 text-[11.5px] font-semibold text-[#f5efe6] transition-colors hover:border-[#d8b46a] hover:bg-[#241d13] hover:text-[#f0d9a0] disabled:opacity-50"
            :disabled="personalLoading || !ownerPuuid"
            @click="loadPersonalAudit"
          >
            <RefreshCw class="h-3 w-3" :class="personalLoading ? 'animate-spin' : ''" />
            重新统计
          </button>
        </div>
      </div>

      <div v-if="personalError" class="gilded-frame-defeat chamfer-md">
        <div class="chamfer-md flex flex-wrap items-center justify-between gap-3 bg-[#141111] px-4 py-3.5 text-[12.5px] text-[#fda4af]">
          <span class="min-w-0">个人海克斯符文审计失败：{{ personalError }}</span>
          <button
            type="button"
            class="chamfer-sm inline-flex shrink-0 cursor-pointer items-center gap-1.5 whitespace-nowrap border border-[#d9778a]/55 bg-[#191613] px-3 py-1 text-[11.5px] font-semibold text-[#fda4af] transition-colors hover:bg-[#d9778a]/20 disabled:opacity-50"
            :disabled="personalLoading"
            @click="loadPersonalAudit"
          >
            <RefreshCw class="h-3.5 w-3.5" :class="personalLoading ? 'animate-spin' : ''" />
            重试
          </button>
        </div>
      </div>

      <div v-else-if="!personalAudit || personalAudit.qualifiedCount === 0" class="gilded-frame chamfer-md">
        <div class="chamfer-md bg-[#13110f] px-4 py-12 text-center text-[13px] text-[#a99e8e]">
          <template v-if="!ownerPuuid">请先登录英雄联盟客户端，再查看本账号的强化记录。</template>
          <template v-else-if="personalLoading">正在统计本地战绩库...</template>
          <template v-else>暂未找到样本 ≥ 5 场的海斗强化记录，请先在「战绩查询」同步本账号海斗战绩。</template>
        </div>
      </div>

      <div v-else class="grid grid-cols-1 gap-3 lg:grid-cols-2">
        <!-- Top 5 Best -->
        <div class="gilded-frame chamfer-md">
          <div class="chamfer-md bg-[#13110f] p-3.5">
            <div class="mb-2.5 flex items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <span class="diamond-rivet" />
                <span class="whitespace-nowrap text-[13px] font-bold tracking-wide text-[#52e0a8]">
                  ★ 我的本命神符（胜率 Top 5）
                </span>
              </div>
              <span class="num font-tech whitespace-nowrap text-[11px] text-[#a99e8e]">
                样本 ≥ {{ personalAudit.minGames }} 场
              </span>
            </div>
            <div class="flex flex-col gap-1.5">
              <div
                v-for="row in personalAudit.topBest"
                :key="row.augmentId"
                class="chamfer-sm flex items-center justify-between gap-2 border border-[#9a7b42]/25 bg-[#191613] px-2.5 py-2"
                :class="row.games >= 5 && row.games <= 9 ? 'border-dashed' : ''"
              >
                <div class="flex min-w-0 items-center gap-2">
                  <img
                    v-if="row.iconUrl"
                    :src="row.iconUrl"
                    :alt="row.name"
                    loading="lazy"
                    decoding="async"
                    class="h-7 w-7 shrink-0 border border-[#d8b46a]/45 object-cover"
                  />
                  <div class="min-w-0">
                    <div class="flex items-center gap-1.5">
                      <span class="truncate text-[12.5px] font-bold text-[#f5efe6]">{{ row.name }}</span>
                      <span
                        v-if="row.games >= 5 && row.games <= 9"
                        class="shrink-0 whitespace-nowrap border border-dashed border-[#d8b46a]/65 bg-[#241b0b] px-1.5 py-0 text-[10px] font-semibold text-[#f0d9a0]"
                      >
                        低样本
                      </span>
                    </div>
                    <div class="num font-tech whitespace-nowrap text-[11px] text-[#a99e8e]">
                      {{ row.levelZh }} · {{ row.games }} 场
                    </div>
                  </div>
                </div>
                <div class="num font-tech flex shrink-0 items-center gap-2 whitespace-nowrap">
                  <div class="h-1.5 w-20 overflow-hidden bg-[#221e19]">
                    <div class="h-full bg-[#52e0a8]" :style="{ width: `${Math.round(row.winRate * 100)}%` }" />
                  </div>
                  <span class="w-12 text-right text-[13px] font-bold text-[#52e0a8]">{{ formatPct(row.winRate) }}</span>
                  <span class="w-14 text-right text-[11px] text-[#a99e8e]">{{ row.wins }}胜{{ row.losses }}负</span>
                </div>
              </div>
            </div>
          </div>
        </div>

        <!-- Bottom 5 Traps -->
        <div class="gilded-frame-defeat chamfer-md">
          <div class="chamfer-md bg-[#141111] p-3.5">
            <div class="mb-2.5 flex items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <span class="diamond-rivet" />
                <span class="whitespace-nowrap text-[13px] font-bold tracking-wide text-[#fda4af]">
                  ⚠ 我的个人陷阱（胜率最低 5 枚）
                </span>
              </div>
              <span class="num font-tech whitespace-nowrap text-[11px] text-[#a99e8e]">
                样本 ≥ {{ personalAudit.minGames }} 场
              </span>
            </div>
            <div class="flex flex-col gap-1.5">
              <div
                v-for="row in personalAudit.topTraps"
                :key="row.augmentId"
                class="chamfer-sm flex items-center justify-between gap-2 border border-[#d9778a]/25 bg-[#191613] px-2.5 py-2"
                :class="row.games >= 5 && row.games <= 9 ? 'border-dashed' : ''"
              >
                <div class="flex min-w-0 items-center gap-2">
                  <img
                    v-if="row.iconUrl"
                    :src="row.iconUrl"
                    :alt="row.name"
                    loading="lazy"
                    decoding="async"
                    class="h-7 w-7 shrink-0 border border-[#d9778a]/45 object-cover"
                  />
                  <div class="min-w-0">
                    <div class="flex items-center gap-1.5">
                      <span class="truncate text-[12.5px] font-bold text-[#f5efe6]">{{ row.name }}</span>
                      <span
                        v-if="row.games >= 5 && row.games <= 9"
                        class="shrink-0 whitespace-nowrap border border-dashed border-[#d8b46a]/65 bg-[#241b0b] px-1.5 py-0 text-[10px] font-semibold text-[#f0d9a0]"
                      >
                        低样本
                      </span>
                    </div>
                    <div class="num font-tech whitespace-nowrap text-[11px] text-[#a99e8e]">
                      {{ row.levelZh }} · {{ row.games }} 场
                    </div>
                  </div>
                </div>
                <div class="num font-tech flex shrink-0 items-center gap-2 whitespace-nowrap">
                  <div class="h-1.5 w-20 overflow-hidden bg-[#221e19]">
                    <div class="h-full bg-[#d9778a]" :style="{ width: `${Math.round(row.winRate * 100)}%` }" />
                  </div>
                  <span class="w-12 text-right text-[13px] font-bold text-[#fda4af]">{{ formatPct(row.winRate) }}</span>
                  <span class="w-14 text-right text-[11px] text-[#a99e8e]">{{ row.wins }}胜{{ row.losses }}负</span>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- Pagination Bar -->
    <div
      v-if="subMode !== 'personal' && totalPages > 1"
      class="chamfer-sm flex items-center justify-between border border-[#9a7b42]/35 bg-[#13110f] px-4 py-2.5 text-[12px] text-[#a99e8e]"
    >
      <span class="num font-tech whitespace-nowrap">共 {{ totalItems }} 条 · 第 {{ safePage }} / {{ totalPages }} 页（每页 {{ pageSize }} 条）</span>
      <div class="flex items-center gap-1.5">
        <button
          type="button"
          class="chamfer-sm inline-flex cursor-pointer items-center gap-1 whitespace-nowrap border border-[#9a7b42]/35 bg-[#191613] px-2.5 py-1 text-[12px] font-semibold text-[#f5efe6] transition-colors hover:border-[#d8b46a] hover:bg-[#241d13] hover:text-[#f0d9a0] disabled:cursor-not-allowed disabled:opacity-40"
          :disabled="safePage <= 1"
          @click="page = Math.max(1, safePage - 1)"
        >
          <ChevronLeft class="h-3.5 w-3.5" />
          上一页
        </button>
        <button
          type="button"
          class="chamfer-sm inline-flex cursor-pointer items-center gap-1 whitespace-nowrap border border-[#9a7b42]/35 bg-[#191613] px-2.5 py-1 text-[12px] font-semibold text-[#f5efe6] transition-colors hover:border-[#d8b46a] hover:bg-[#241d13] hover:text-[#f0d9a0] disabled:cursor-not-allowed disabled:opacity-40"
          :disabled="safePage >= totalPages"
          @click="page = Math.min(totalPages, safePage + 1)"
        >
          下一页
          <ChevronRight class="h-3.5 w-3.5" />
        </button>
      </div>
    </div>
  </div>
</template>
