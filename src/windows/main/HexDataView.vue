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

async function loadPersonalAudit() {
  personalLoading.value = true;
  try {
    const puuid =
      matchesStore.activePuuid || appStore.connection.summoner?.puuid || undefined;
    const res = await safeInvoke<PersonalAugmentAudit>("get_personal_augment_audit", {
      puuid,
      minGames: 5,
    });
    if (res) {
      const rewrite = <T extends { iconUrl: string }>(rows: T[]) =>
        rows.map((r) => (r.iconUrl ? { ...r, iconUrl: cachedIconUrl(r.iconUrl) } : r));
      res.topBest = rewrite(res.topBest);
      res.topTraps = rewrite(res.topTraps);
      res.allQualified = rewrite(res.allQualified);
      personalAudit.value = res;
    }
  } finally {
    personalLoading.value = false;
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

watch(subMode, (mode) => {
  query.value = "";
  page.value = 1;
  expandedAugId.value = null;
  if (mode === "personal") {
    void loadPersonalAudit();
  }
});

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

function rarityBorderClass(level: string): string {
  if (level === "kPrismatic") return "border-[#d8b4fe]/60 bg-[#a855f7]/15";
  if (level === "kGold") return "border-[#f5c97a]/55 bg-[#f5c97a]/15";
  return "border-[#94a3b8]/45 bg-[#64748b]/15";
}

function rarityPillClass(level: string): string {
  return hexRarityBadgeClass(level);
}

function heroTierClass(tier: string): string {
  switch (tier) {
    case "T0":
      return "border-[#f5c97a]/50 bg-[#f5c97a]/18 text-[#fcd34d]";
    case "T1":
      return "border-[#c084fc]/45 bg-[#c084fc]/16 text-[#e9d5ff]";
    case "T2":
      return "border-[#38bdf8]/35 bg-[#38bdf8]/14 text-[#7dd3fc]";
    case "T3":
      return "border-white/12 bg-white/[0.06] text-[#a3aec0]";
    default:
      return "border-[#ff453a]/35 bg-[#ff453a]/12 text-[#ff8a80]";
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
  <div class="mx-auto flex max-w-[1280px] flex-col gap-4">
    <div class="mac-card flex flex-wrap items-center justify-between gap-3 px-4 py-3">
      <div class="flex flex-wrap items-center gap-3">
        <div class="mac-segmented">
          <button
            type="button"
            :class="subMode === 'augments' ? 'is-active' : ''"
            @click="subMode = 'augments'"
          >
            <span class="inline-flex items-center gap-1.5">
              <Sparkles class="h-3.5 w-3.5" />
              强化价值五档榜
            </span>
          </button>
          <button
            type="button"
            :class="subMode === 'heroes' ? 'is-active' : ''"
            @click="subMode = 'heroes'"
          >
            <span class="inline-flex items-center gap-1.5">
              <Trophy class="h-3.5 w-3.5" />
              英雄强度榜
            </span>
          </button>
          <button
            type="button"
            :class="subMode === 'personal' ? 'is-active' : ''"
            @click="subMode = 'personal'"
          >
            <span class="inline-flex items-center gap-1.5">
              <BarChart3 class="h-3.5 w-3.5" />
              个人符文审计
            </span>
          </button>
        </div>

        <div class="relative flex items-center">
          <Search class="pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-[#707b8f]" />
          <input
            v-model="query"
            type="text"
            :placeholder="subMode === 'augments' ? '搜索强化名 / 效果 / 适配英雄...' : '搜索英雄名 / 称号...'"
            class="h-8 w-60 rounded-lg border border-white/[0.08] bg-black/30 pl-8 pr-3 text-[12px] text-white placeholder-[#6b7689] outline-none transition-colors focus:border-[#c084fc]/50"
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
            class="cursor-pointer rounded-lg border px-2.5 py-1 text-[11px] font-medium transition-colors"
            :class="
              rarityFilter === opt.id
                ? 'border-white/20 bg-white/[0.12] text-white'
                : 'border-white/[0.06] bg-white/[0.03] text-[#8d98ab] hover:text-white'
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
            class="cursor-pointer rounded-lg border px-2.5 py-1 text-[11px] font-medium transition-colors disabled:opacity-45"
            :disabled="opt.id === 'highElo' && !hasHighEloHeroes"
            :class="
              heroSource === opt.id
                ? 'border-[#5eead4]/40 bg-[#5eead4]/14 text-[#5eead4]'
                : 'border-white/[0.06] bg-white/[0.03] text-[#8d98ab] hover:text-white'
            "
            @click="heroSource = opt.id"
          >
            {{ opt.label }}
          </button>
        </div>
      </div>

      <div class="flex items-center gap-2 text-[11px]">
        <span class="num rounded-lg border border-white/[0.08] bg-white/[0.04] px-2.5 py-1 text-[#9aa5b8]">
          {{
            subMode === "heroes" && usingHighEloHeroes
              ? `全球高分口径${snap.highEloVersion ? " · v" + snap.highEloVersion : ""}`
              : `101 全局口径 · ${formatDate(snap.dtstatdate)}`
          }}
        </span>
        <button
          type="button"
          class="inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-lg border border-white/[0.08] bg-white/[0.05] px-2.5 font-medium text-[#d5dce8] transition-colors hover:bg-white/[0.1] hover:text-white disabled:opacity-50"
          :disabled="matchesStore.hexLoading"
          @click="matchesStore.ensureHexData(true)"
        >
          <RefreshCw class="h-3 w-3" :class="matchesStore.hexLoading ? 'animate-spin' : ''" />
          刷新数据
        </button>
      </div>
    </div>

    <div v-if="subMode === 'augments'" class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex flex-wrap items-center gap-1.5">
        <button
          v-for="t in tierOrder"
          :key="t"
          type="button"
          class="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border px-2.5 py-1 text-[11.5px] font-semibold transition-all"
          :class="[
            t === 'all'
              ? tierFilter === 'all'
                ? 'border-white/20 bg-white/[0.12] text-white'
                : 'border-white/[0.06] bg-white/[0.03] text-[#8d98ab] hover:text-white'
              : valueTierBadgeClass(t),
            tierFilter === t ? 'ring-1 ring-white/35' : 'opacity-75 hover:opacity-100',
          ]"
          @click="tierFilter = t"
        >
          <span>{{ t === "all" ? "全部档位" : t }}</span>
          <span class="num text-[10px] opacity-80">{{ tierCounts[t] ?? 0 }}</span>
        </button>
      </div>
      <div class="flex items-center gap-1.5 text-[11px] text-[#7c879b]">
        <Info class="h-3.5 w-3.5 text-[#7dd3fc]" />
        <span>平均收益为全局胜率相对 50% 基准的差值（ΔWR）；点击任意强化可展开完整中文效果</span>
      </div>
    </div>

    <div
      v-if="snap.notice"
      class="rounded-xl border border-[#ffd60a]/30 bg-[#ffd60a]/10 px-3.5 py-2 text-[11.5px] text-[#ffe57f]"
    >
      {{ snap.notice }}
    </div>

    <div v-if="subMode === 'augments'" class="mac-card overflow-hidden">
      <div
        class="grid grid-cols-[minmax(220px,1.4fr)_86px_104px_104px_92px_minmax(190px,1fr)] items-center gap-3 border-b border-white/[0.07] bg-white/[0.025] px-4 py-2.5 text-[11px] font-semibold text-[#8d98ab]"
      >
        <div>海克斯强化</div>
        <div class="text-center">五档评级</div>
        <button
          type="button"
          class="inline-flex cursor-pointer items-center justify-end gap-1 hover:text-white"
          @click="toggleAugSort('winRate')"
        >
          <span>全局胜率</span>
          <ArrowUpDown class="h-3 w-3" :class="augSortKey === 'winRate' ? 'text-[#5eead4]' : ''" />
        </button>
        <button
          type="button"
          class="inline-flex cursor-pointer items-center justify-end gap-1 hover:text-white"
          @click="toggleAugSort('avgValueDelta')"
        >
          <span>平均收益</span>
          <ArrowUpDown class="h-3 w-3" :class="augSortKey === 'avgValueDelta' ? 'text-[#5eead4]' : ''" />
        </button>
        <button
          type="button"
          class="inline-flex cursor-pointer items-center justify-end gap-1 hover:text-white"
          @click="toggleAugSort('pickRate')"
        >
          <span>选取率</span>
          <ArrowUpDown class="h-3 w-3" :class="augSortKey === 'pickRate' ? 'text-[#5eead4]' : ''" />
        </button>
        <button
          type="button"
          class="inline-flex cursor-pointer items-center justify-start gap-1 hover:text-white"
          @click="toggleAugSort('coveredHeroCount')"
        >
          <span>强适配英雄</span>
          <ArrowUpDown class="h-3 w-3" :class="augSortKey === 'coveredHeroCount' ? 'text-[#5eead4]' : ''" />
        </button>
      </div>

      <div v-if="matchesStore.hexLoading && filteredAugments.length === 0" class="px-6 py-14 text-center text-[12.5px] text-[#8d98ab]">
        正在拉取 101 海克斯强化价值榜与 gtimg 强化图标目录...
      </div>

      <div v-else-if="filteredAugments.length === 0" class="px-6 py-14 text-center text-[12.5px] text-[#8d98ab]">
        未找到匹配的海克斯强化
      </div>

      <div v-else class="divide-y divide-white/[0.05]">
        <div v-for="row in pagedAugments" :key="row.augmentId">
          <div
            class="grid cursor-pointer grid-cols-[minmax(220px,1.4fr)_86px_104px_104px_92px_minmax(190px,1fr)] items-center gap-3 px-4 py-2.5 transition-colors hover:bg-white/[0.03]"
            @click="expandedAugId = expandedAugId === row.augmentId ? null : row.augmentId"
          >
            <div class="flex min-w-0 items-center gap-2.5">
              <div
                class="grid h-9 w-9 shrink-0 place-items-center overflow-hidden rounded-lg border p-0.5"
                :class="rarityBorderClass(row.level)"
              >
                <img
                  v-if="row.iconUrl"
                  :src="row.iconUrl"
                  :alt="row.name"
                  loading="lazy"
                  class="h-full w-full rounded object-contain"
                />
                <Flame v-else class="h-4 w-4 text-[#c084fc]" />
              </div>
              <div class="min-w-0">
                <div class="flex items-center gap-1.5">
                  <span class="truncate text-[13px] font-semibold text-white">{{ row.name }}</span>
                  <span
                    class="shrink-0 rounded border px-1.5 py-0.5 text-[11px] font-medium leading-none"
                    :class="rarityPillClass(row.level)"
                  >
                    {{ row.levelZh }}
                  </span>
                </div>
                <div class="mt-0.5 truncate text-[12px] text-[#8d98ab]">
                  {{ row.tooltip || "暂无效果说明" }}
                </div>
              </div>
            </div>

            <div class="flex justify-center">
              <span
                class="inline-flex min-w-[54px] justify-center rounded-md border px-2 py-0.5 text-[12px] font-bold tracking-wide"
                :class="valueTierBadgeClass(row.valueTier)"
              >
                {{ row.valueTier }}
              </span>
            </div>

            <div
              class="num text-right text-[13px] font-semibold"
              :class="
                row.winRate >= 0.55
                  ? 'text-[#fcd34d]'
                  : row.winRate >= 0.515
                    ? 'text-[#5eead4]'
                    : row.winRate <= 0.48
                      ? 'text-[#ff8a80]'
                      : 'text-[#e5ebf5]'
              "
            >
              {{ formatPct(row.winRate) }}
            </div>

            <div
              class="num text-right text-[12.5px] font-semibold"
              :class="row.avgValueDelta >= 0 ? 'text-[#6ee7b7]' : 'text-[#ff8a80]'"
            >
              {{ formatDelta(row.avgValueDelta) }}
            </div>

            <div class="num text-right text-[12px] text-[#b4bfd2]">
              {{ formatPct(row.pickRate) }}
            </div>

            <div class="flex items-center gap-1.5">
              <span class="num min-w-[48px] shrink-0 whitespace-nowrap text-[12px] text-[#8d98ab]">{{ row.coveredHeroCount }} 席</span>
              <div class="flex items-center gap-1">
                <template v-for="cid in row.bestHeroIds.slice(0, 6)" :key="cid">
                  <img
                    v-if="matchesStore.championMeta(cid)?.iconUrl"
                    :src="matchesStore.championMeta(cid)!.iconUrl"
                    :title="matchesStore.championMeta(cid)!.name"
                    loading="lazy"
                    class="h-6 w-6 rounded-md border border-white/10 object-cover"
                  />
                </template>
              </div>
            </div>
          </div>

          <div
            v-if="expandedAugId === row.augmentId"
            class="border-t border-white/[0.06] bg-black/25 px-4 py-3 text-[12px] text-[#c7d0de]"
          >
            <div class="leading-relaxed text-[#dbe3ef]">{{ row.tooltip || "暂无官方效果文本" }}</div>
            <div class="mt-2.5 flex flex-wrap items-center gap-2 text-[11px] text-[#8d98ab]">
              <span class="num">胜率排名 #{{ row.winRank }}</span>
              <span>·</span>
              <span class="num">选取排名 #{{ row.pickRank }}</span>
              <span>·</span>
              <span>101 推荐强适配英雄（{{ row.coveredHeroCount }} 位）：</span>
              <span
                v-for="cid in row.bestHeroIds"
                :key="cid"
                class="inline-flex items-center gap-1 rounded-md border border-white/[0.08] bg-white/[0.04] px-1.5 py-0.5 text-[#dbe3ef]"
              >
                <img
                  v-if="matchesStore.championMeta(cid)?.iconUrl"
                  :src="matchesStore.championMeta(cid)!.iconUrl"
                  class="h-4 w-4 rounded object-cover"
                />
                {{ matchesStore.championMeta(cid)?.name ?? ("#" + cid) }}
              </span>
            </div>
          </div>
        </div>
      </div>
    </div>

    <div v-else-if="subMode === 'heroes'" class="mac-card overflow-hidden">
      <div
        class="grid grid-cols-[64px_minmax(190px,1.2fr)_72px_104px_96px_minmax(240px,1.5fr)] items-center gap-3 border-b border-white/[0.07] bg-white/[0.025] px-4 py-2.5 text-[11px] font-semibold text-[#8d98ab]"
      >
        <button
          type="button"
          class="inline-flex cursor-pointer items-center gap-1 hover:text-white"
          @click="toggleHeroSort('rank')"
        >
          <span>排名</span>
          <ArrowUpDown class="h-3 w-3" :class="heroSortKey === 'rank' ? 'text-[#5eead4]' : ''" />
        </button>
        <div>海克斯英雄</div>
        <div class="text-center">梯队</div>
        <button
          type="button"
          class="inline-flex cursor-pointer items-center justify-end gap-1 hover:text-white"
          @click="toggleHeroSort('winRate')"
        >
          <span>海斗胜率</span>
          <ArrowUpDown class="h-3 w-3" :class="heroSortKey === 'winRate' ? 'text-[#5eead4]' : ''" />
        </button>
        <button
          type="button"
          class="inline-flex cursor-pointer items-center justify-end gap-1 hover:text-white"
          @click="toggleHeroSort('pickRate')"
        >
          <span>选取率</span>
          <ArrowUpDown class="h-3 w-3" :class="heroSortKey === 'pickRate' ? 'text-[#5eead4]' : ''" />
        </button>
        <div>最佳组合搭档（101 胜率）</div>
      </div>

      <div v-if="matchesStore.hexLoading && filteredHeroes.length === 0" class="px-6 py-14 text-center text-[12.5px] text-[#8d98ab]">
        正在拉取 101 海克斯英雄强度榜...
      </div>

      <div v-else-if="filteredHeroes.length === 0" class="px-6 py-14 text-center text-[12.5px] text-[#8d98ab]">
        未找到匹配的英雄
      </div>

      <div v-else class="divide-y divide-white/[0.05]">
        <div
          v-for="row in pagedHeroes"
          :key="row.championId"
          class="grid grid-cols-[64px_minmax(190px,1.2fr)_72px_104px_96px_minmax(240px,1.5fr)] items-center gap-3 px-4 py-2.5 transition-colors hover:bg-white/[0.03]"
        >
          <div class="num flex items-center gap-1.5 text-[12.5px] font-semibold text-[#c7d0de]">
            <span>#{{ row.rank }}</span>
          </div>

          <div class="flex min-w-0 items-center gap-2.5">
            <img
              v-if="matchesStore.championMeta(row.championId)?.iconUrl"
              :src="matchesStore.championMeta(row.championId)!.iconUrl"
              :alt="matchesStore.championMeta(row.championId)!.name"
              loading="lazy"
              class="h-9 w-9 shrink-0 rounded-lg border border-white/10 object-cover"
            />
            <div class="min-w-0">
              <div class="truncate text-[13px] font-semibold text-white">
                {{ matchesStore.championMeta(row.championId)?.name ?? ("英雄 #" + row.championId) }}
              </div>
              <div class="truncate text-[12px] text-[#8d98ab]">
                {{ matchesStore.championMeta(row.championId)?.title ?? "" }}
              </div>
            </div>
          </div>

          <div class="flex justify-center">
            <span
              class="num inline-flex min-w-[38px] justify-center rounded-md border px-2 py-0.5 text-[12px] font-bold"
              :class="heroTierClass(row.tierLabel)"
            >
              {{ row.tierLabel }}
            </span>
          </div>

          <div
            class="num text-right text-[13px] font-semibold"
            :class="
              row.winRate >= 0.54
                ? 'text-[#fcd34d]'
                : row.winRate >= 0.51
                  ? 'text-[#5eead4]'
                  : row.winRate <= 0.48
                    ? 'text-[#ff8a80]'
                    : 'text-[#e5ebf5]'
            "
          >
            {{ formatPct(row.winRate) }}
          </div>

          <div class="num text-right text-[12px] text-[#b4bfd2]">
            {{ formatPct(row.pickRate) }}
          </div>

          <div class="flex flex-wrap items-center gap-1.5">
            <div
              v-for="p in row.partners.slice(0, 5)"
              :key="p.championId"
              class="inline-flex items-center gap-1 rounded-md border border-white/[0.07] bg-white/[0.03] px-1.5 py-0.5"
              :title="(matchesStore.championMeta(p.championId)?.name ?? p.championId) + ' 搭档胜率 ' + formatPct(p.winRate)"
            >
              <img
                v-if="matchesStore.championMeta(p.championId)?.iconUrl"
                :src="matchesStore.championMeta(p.championId)!.iconUrl"
                loading="lazy"
                class="h-5 w-5 rounded object-cover"
              />
              <span class="num text-[12px] text-[#c7d0de]">{{ (p.winRate * 100).toFixed(1) }}%</span>
            </div>
          </div>
        </div>
      </div>
    </div>

    <div v-else-if="subMode === 'personal'" class="flex flex-col gap-3">
      <div class="mac-card flex flex-wrap items-center justify-between gap-2 px-4 py-3">
        <div>
          <div class="text-[14px] font-bold text-white">我的个人海克斯符文胜率审计</div>
          <div class="mt-0.5 text-[12px] text-[#8d98ab]">
            <template v-if="personalAudit && personalAudit.scannedGames > 0">
              统计口径：本地已存 {{ personalAudit.scannedGames }} 场有效海斗对局（仅展示样本 ≥ {{ personalAudit.minGames }} 场，共 {{ personalAudit.qualifiedCount }} 枚达标）
            </template>
            <template v-else>
              纯本地 SQLite 只读统计，零网络请求；先在「战绩查询」同步本账号海斗对局即可生成
            </template>
          </div>
        </div>
        <button
          type="button"
          class="inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-lg border border-white/[0.08] bg-white/[0.05] px-2.5 text-[11px] font-medium text-[#d5dce8] transition-colors hover:bg-white/[0.1] hover:text-white disabled:opacity-50"
          :disabled="personalLoading"
          @click="loadPersonalAudit"
        >
          <RefreshCw class="h-3 w-3" :class="personalLoading ? 'animate-spin' : ''" />
          重新统计
        </button>
      </div>

      <div
        v-if="!personalAudit || personalAudit.qualifiedCount === 0"
        class="mac-card px-4 py-12 text-center text-[13px] text-[#8d98ab]"
      >
        {{ personalLoading ? "正在统计本地战绩库..." : "暂未找到样本 ≥ 5 场的海斗强化记录，请先在「战绩查询」同步本账号海斗战绩。" }}
      </div>

      <div v-else class="grid grid-cols-1 gap-3 lg:grid-cols-2">
        <div class="mac-card p-3.5">
          <div class="mb-2.5 flex items-center justify-between">
            <span class="text-[13px] font-extrabold text-[#6ee7b7]">★ 我的本命神符（胜率 Top 5）</span>
            <span class="text-[11px] text-[#8d98ab]">样本 ≥ {{ personalAudit.minGames }} 场</span>
          </div>
          <div class="flex flex-col gap-1.5">
            <div
              v-for="row in personalAudit.topBest"
              :key="row.augmentId"
              class="flex items-center justify-between gap-2 rounded-lg border border-white/[0.06] bg-black/25 px-2.5 py-2"
            >
              <div class="flex min-w-0 items-center gap-2">
                <img
                  v-if="row.iconUrl"
                  :src="row.iconUrl"
                  :alt="row.name"
                  class="h-7 w-7 shrink-0 rounded-md border border-white/15 object-cover"
                />
                <div class="min-w-0">
                  <div class="truncate text-[12.5px] font-bold text-white">{{ row.name }}</div>
                  <div class="num text-[11px] text-[#8d98ab]">{{ row.levelZh }} · {{ row.games }} 场</div>
                </div>
              </div>
              <div class="num flex shrink-0 items-center gap-2">
                <div class="h-1.5 w-20 overflow-hidden rounded-full bg-white/[0.08]">
                  <div class="h-full rounded-full bg-[#34d399]" :style="{ width: `${Math.round(row.winRate * 100)}%` }" />
                </div>
                <span class="w-12 text-right text-[12.5px] font-extrabold text-[#6ee7b7]">{{ formatPct(row.winRate) }}</span>
                <span class="w-14 text-right text-[11px] text-[#8d98ab]">{{ row.wins }}胜{{ row.losses }}负</span>
              </div>
            </div>
          </div>
        </div>

        <div class="mac-card p-3.5">
          <div class="mb-2.5 flex items-center justify-between">
            <span class="text-[13px] font-extrabold text-[#fda4af]">⚠ 我的个人陷阱（胜率最低 5 枚）</span>
            <span class="text-[11px] text-[#8d98ab]">样本 ≥ {{ personalAudit.minGames }} 场</span>
          </div>
          <div class="flex flex-col gap-1.5">
            <div
              v-for="row in personalAudit.topTraps"
              :key="row.augmentId"
              class="flex items-center justify-between gap-2 rounded-lg border border-white/[0.06] bg-black/25 px-2.5 py-2"
            >
              <div class="flex min-w-0 items-center gap-2">
                <img
                  v-if="row.iconUrl"
                  :src="row.iconUrl"
                  :alt="row.name"
                  class="h-7 w-7 shrink-0 rounded-md border border-white/15 object-cover"
                />
                <div class="min-w-0">
                  <div class="truncate text-[12.5px] font-bold text-white">{{ row.name }}</div>
                  <div class="num text-[11px] text-[#8d98ab]">{{ row.levelZh }} · {{ row.games }} 场</div>
                </div>
              </div>
              <div class="num flex shrink-0 items-center gap-2">
                <div class="h-1.5 w-20 overflow-hidden rounded-full bg-white/[0.08]">
                  <div class="h-full rounded-full bg-[#fb7185]" :style="{ width: `${Math.round(row.winRate * 100)}%` }" />
                </div>
                <span class="w-12 text-right text-[12.5px] font-extrabold text-[#fda4af]">{{ formatPct(row.winRate) }}</span>
                <span class="w-14 text-right text-[11px] text-[#8d98ab]">{{ row.wins }}胜{{ row.losses }}负</span>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>

    <div
      v-if="subMode !== 'personal' && totalPages > 1"
      class="mac-card flex items-center justify-between px-4 py-2.5 text-[12px] text-[#9aa5b8]"
    >
      <span class="num">共 {{ totalItems }} 条 · 第 {{ safePage }} / {{ totalPages }} 页（每页 {{ pageSize }} 条）</span>
      <div class="flex items-center gap-1.5">
        <button
          type="button"
          class="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-white/[0.08] bg-white/[0.04] px-2.5 py-1 text-[12px] text-white/85 transition-colors hover:bg-white/[0.1] disabled:cursor-not-allowed disabled:opacity-40"
          :disabled="safePage <= 1"
          @click="page = Math.max(1, safePage - 1)"
        >
          <ChevronLeft class="h-3.5 w-3.5" />
          上一页
        </button>
        <button
          type="button"
          class="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-white/[0.08] bg-white/[0.04] px-2.5 py-1 text-[12px] text-white/85 transition-colors hover:bg-white/[0.1] disabled:cursor-not-allowed disabled:opacity-40"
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
