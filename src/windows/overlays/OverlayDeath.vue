<script setup lang="ts">
import { computed } from "vue";
import { useOverlayLayout } from "@/composables/useOverlayLayout";
import { useLiveStore } from "@/stores/live";

const { layout, previewActive } = useOverlayLayout();
const liveStore = useLiveStore();

const isDeadMode = computed(
  () => liveStore.client.connected && liveStore.client.isDead && liveStore.client.respawnTimer > 0.5
);

const ecoHint = computed(() => (!isDeadMode.value ? liveStore.client.economyHint ?? null : null));
const isBountyHold = computed(() => ecoHint.value?.kind === "bounty_hold");

const respawnText = computed(() => {
  const sec = liveStore.client.respawnTimer;
  if (!isDeadMode.value) {
    return "等待复活倒计时";
  }
  return `复活倒计时 ${sec.toFixed(1)}s`;
});

const goal = computed(() => liveStore.client.nextItemGoal);

const containerBorderCls = computed(() => {
  if (isDeadMode.value) return "border-[#fb7185]/55 bg-[#0a0e15]/95";
  if (isBountyHold.value) {
    return "border-[#fbbf24]/75 bg-gradient-to-r from-[#3a1f07]/95 via-[#181410]/95 to-[#0c111b]/95";
  }
  return "border-[#f5c97a]/60 bg-[#0a0e15]/95";
});
</script>

<template>
  <div
    v-if="previewActive || isDeadMode || ecoHint"
    class="flex h-full w-full items-center justify-between gap-2 rounded-xl border px-3 text-[12px]"
    :class="containerBorderCls"
    :style="layout.opacity < 0.98 ? { opacity: layout.opacity } : undefined"
  >
    <!-- Alive ARAM/KIWI Reset-to-Buy or High-Bounty Warning Mode -->
    <template v-if="ecoHint">
      <div class="flex shrink-0 items-center gap-2 whitespace-nowrap">
        <span
          class="rounded border px-2 py-0.5 font-bold"
          :class="
            isBountyHold
              ? 'border-[#fb7185]/55 bg-[#fb7185]/20 text-[#fda4af]'
              : 'border-[#f5c97a]/55 bg-[#f5c97a]/18 text-[#fde68a]'
          "
        >
          {{ ecoHint.headline }}
        </span>
        <span class="num font-bold text-[#fcd34d]">
          {{ Math.floor(liveStore.client.currentGold).toLocaleString("en-US") }} G
        </span>
        <span class="num font-semibold text-[#fda4af]">
          血量 {{ ecoHint.hpPct }}%
        </span>
      </div>

      <div class="flex min-w-0 items-center gap-1.5">
        <img
          v-if="goal?.iconUrl"
          :src="goal.iconUrl"
          :alt="goal.itemName"
          decoding="async"
          width="20"
          height="20"
          class="h-5 w-5 shrink-0 rounded border border-white/20 object-cover"
        />
        <span
          class="truncate font-semibold"
          :class="isBountyHold ? 'text-[#fef3c7]' : 'text-[#6ee7b7]'"
        >
          {{ ecoHint.detail }}
        </span>
      </div>
    </template>

    <!-- Standard Death Countdown & Buy Deficit Mode -->
    <template v-else>
      <div class="flex shrink-0 items-center gap-2 whitespace-nowrap">
        <span class="rounded border border-[#fb7185]/45 bg-[#fb7185]/18 px-2 py-0.5 font-bold text-[#fda4af]">
          阵亡提示
        </span>
        <span class="num font-bold text-white">{{ respawnText }}</span>
        <span v-if="liveStore.client.connected" class="num text-[#fcd34d]">
          {{ Math.floor(liveStore.client.currentGold).toLocaleString("en-US") }} G
        </span>
      </div>

      <div v-if="goal" class="flex min-w-0 items-center gap-1.5">
        <img
          v-if="goal.iconUrl"
          :src="goal.iconUrl"
          :alt="goal.itemName"
          decoding="async"
          width="20"
          height="20"
          class="h-5 w-5 shrink-0 rounded border border-white/20 object-cover"
        />
        <span v-if="goal.goldDeficit === 0" class="truncate font-semibold text-[#6ee7b7]">
          ✓ 金币已够「{{ goal.itemName }}」
        </span>
        <span v-else class="num truncate text-[#cbd5e1]">
          距「{{ goal.itemName }}」差 <b class="text-[#fcd34d]">{{ goal.goldDeficit }} G</b>
        </span>
      </div>
      <span v-else class="truncate text-[#a9b5c6]">下一件大件金币差额实时提示</span>
    </template>
  </div>
</template>
