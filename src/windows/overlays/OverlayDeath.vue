<script setup lang="ts">
import { useOverlayLayout } from "@/composables/useOverlayLayout";

const { layout } = useOverlayLayout();
</script>

<template>
  <div
    class="flex h-full w-full items-center justify-between rounded-xl border border-[#fb7185]/45 bg-[#0a0e15]/90 px-3.5 text-xs shadow-xl backdrop-blur-md"
    :style="{ opacity: layout.opacity }"
  >
    <div class="flex items-center gap-2">
      <span class="rounded border border-[#fb7185]/45 bg-[#fb7185]/15 px-2 py-0.5 text-[10px] font-bold text-[#fb7185]">
        阵亡提示
      </span>
      <span class="num font-bold text-[#f2f5f9]">等待 Live Client 复活倒计时</span>
    </div>
    <span class="text-[11px] text-[#a9b5c6]">下一件大件差额实时计算</span>
  </div>
</template>
