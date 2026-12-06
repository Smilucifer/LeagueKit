<script setup lang="ts">
import { computed } from "vue";
import { useOverlayLayout } from "@/composables/useOverlayLayout";
import { useLiveStore } from "@/stores/live";

const { layout } = useOverlayLayout();
const liveStore = useLiveStore();

const respawnText = computed(() => {
  const sec = liveStore.client.respawnTimer;
  if (!liveStore.client.connected || !liveStore.client.isDead || sec <= 0.5) {
    return "等待复活倒计时";
  }
  return `复活倒计时 ${sec.toFixed(1)}s`;
});

const goal = computed(() => liveStore.client.nextItemGoal);
</script>

<template>
  <div
    class="flex h-full w-full items-center justify-between gap-2 rounded-xl border border-[#fb7185]/50 bg-[#0a0e15]/95 px-3 text-[12px] shadow-xl"
    :style="{ opacity: layout.opacity }"
  >
    <div class="flex shrink-0 items-center gap-2 whitespace-nowrap">
      <span class="rounded border border-[#fb7185]/45 bg-[#fb7185]/18 px-2 py-0.5 font-bold text-[#fda4af]">
        阵亡提示
      </span>
      <span class="num font-bold text-white">{{ respawnText }}</span>
      <span v-if="liveStore.client.connected" class="num text-[#fcd34d]">
        {{ Math.floor(liveStore.client.currentGold) }} G
      </span>
    </div>

    <div v-if="goal" class="flex min-w-0 items-center gap-1.5">
      <img
        v-if="goal.iconUrl"
        :src="goal.iconUrl"
        :alt="goal.itemName"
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
  </div>
</template>
