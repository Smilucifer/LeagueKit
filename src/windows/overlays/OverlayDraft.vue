<script setup lang="ts">
import { useOverlayLayout } from "@/composables/useOverlayLayout";

const { layout } = useOverlayLayout();
</script>

<template>
  <div
    class="flex h-full w-full flex-col justify-between rounded-2xl border border-[#38d9e8]/40 bg-[#0b1018]/90 p-4 shadow-2xl backdrop-blur-md"
    :style="{ opacity: layout.opacity }"
  >
    <div class="flex items-center justify-between border-b border-white/10 pb-2">
      <span class="rounded border border-[#38d9e8]/45 bg-[#38d9e8]/15 px-2.5 py-0.5 text-[11px] font-bold text-[#38d9e8]">
        选人覆盖层 · overlay-draft
      </span>
      <span class="text-xs text-[#a9b5c6]">ChampSelect 自动呼出 · 与局内四面互斥</span>
    </div>
    <div class="flex flex-1 items-center justify-center text-sm text-[#a9b5c6]">
      进入选人阶段后显示我方 5 槽 + 备战席 101 海斗胜率排序（峡谷自动切 10 人分路板）
    </div>
  </div>
</template>
