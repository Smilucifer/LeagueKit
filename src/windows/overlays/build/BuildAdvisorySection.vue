<script setup lang="ts">
import { useDDragonHelpers } from "@/lib/ddragonHelpers";
import {
  counterCardCls,
  counterKindLabel,
  counterKindPillCls,
  counterTitleCls,
} from "@/lib/buildStyleMap";
import type { BuildAdvisory } from "@/types/ipc";

const props = defineProps<{
  augmentAdvisories: BuildAdvisory[];
  counterAdvisories: BuildAdvisory[];
  ownedSet: Set<number>;
  isDense: boolean;
}>();

const { itemIcon, itemName } = useDDragonHelpers();

function isItemOwned(iid: number): boolean {
  if (!iid || iid <= 0) return false;
  return props.ownedSet.has(iid) || props.ownedSet.has(iid % 10000);
}
</script>

<template>
  <!-- Section A: 符文联动出装 (Augment-Linked Synergy) -->
  <div
    v-if="augmentAdvisories.length"
    :data-build-row="augmentAdvisories[0].kind === 'destiny_weapon' && !augmentAdvisories[0].satisfied ? 'locked' : 'synergy'"
    class="flex shrink-0 flex-col gap-1"
  >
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
      v-for="(adv, index) in augmentAdvisories"
      :key="adv.id"
      :data-build-row="index ? 'synergy2' : undefined"
      class="rounded-lg border px-2 shadow-[inset_0_1px_0_rgba(254,240,138,0.16)]"
      :class="[
        adv.kind === 'destiny_weapon' && !adv.satisfied
          ? 'border-[#fbbf24]/85 bg-gradient-to-r from-[#3a2207] via-[#24190c] to-[#121622]'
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
              {{ adv.kind === "destiny_weapon" ? "已锁定" : "已配齐" }}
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
  <div v-if="counterAdvisories.length" data-build-row="counter" class="flex shrink-0 flex-col gap-1">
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
      v-for="(adv, index) in counterAdvisories"
      :key="adv.id"
      :data-build-row="index ? 'counter' + (index + 1) : undefined"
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
</template>
