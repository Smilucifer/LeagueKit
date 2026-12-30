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
  <div
    v-if="nextGoal || connected"
    class="flex shrink-0 items-center justify-between gap-2 border-b border-white/10 pb-1.5 text-[13px] leading-tight"
  >
    <div v-if="nextGoal" class="flex min-w-0 flex-1 items-center gap-1.5">
      <img
        v-if="nextGoal.iconUrl || itemIcon(nextGoal.itemId)"
        :src="nextGoal.iconUrl || itemIcon(nextGoal.itemId)"
        alt=""
        decoding="async"
        class="size-[20px] shrink-0 rounded border border-white/20 object-cover"
      />
      <span class="hidden shrink-0 text-[#c2b7a7] min-[320px]:inline">下一件</span>
      <strong class="truncate text-[#f8fafc]">{{ nextGoal.itemName }}</strong>
      <span v-if="nextGoal.goldDeficit <= 0" class="shrink-0 font-bold text-[#52e0a8]">可购买</span>
      <span v-else class="num shrink-0 font-bold text-[#fde68a]">
        差 {{ Math.ceil(nextGoal.goldDeficit).toLocaleString("en-US") }} G
      </span>
    </div>
    <span v-else class="text-[#c2b7a7]">当前金币</span>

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
