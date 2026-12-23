<script setup lang="ts">
import { computed } from "vue";
import { useLiveStore } from "@/stores/live";
import { useDDragonHelpers } from "@/lib/ddragonHelpers";

const liveStore = useLiveStore();
const { itemIcon } = useDDragonHelpers();

const nextGoal = computed(() => liveStore.client.nextItemGoal);
const connected = computed(() => liveStore.client.connected);
const formattedCurrentGold = computed(() =>
  Math.floor(liveStore.client.currentGold || 0).toLocaleString("en-US")
);
</script>

<template>
  <!-- 4. Footer: Live Next Item Goal + Tabular Gold (isolated reactive boundary) -->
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
        <span v-if="nextGoal.goldDeficit <= 0" class="font-extrabold text-[#34d399]">
          可购 ✓
        </span>
        <span v-else class="num font-bold text-[#fde68a]">
          差 {{ Math.ceil(nextGoal.goldDeficit).toLocaleString("en-US") }}G
        </span>
      </span>
    </div>
    <span v-else class="truncate text-[#94a3b8]">点击穿透 · 退局即隐</span>

    <span
      v-if="connected"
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
</template>
