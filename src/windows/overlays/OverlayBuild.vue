<script setup lang="ts">
import { useOverlayLayout } from "@/composables/useOverlayLayout";

const { layout } = useOverlayLayout();
</script>

<template>
  <div
    class="flex h-full w-full flex-col justify-between rounded-xl border border-[#38d9e8]/35 bg-[#0a0e15]/88 p-3 shadow-2xl backdrop-blur-md"
    :style="{ opacity: layout.opacity }"
  >
    <div class="flex items-center justify-between border-b border-white/10 pb-2">
      <span class="rounded border border-[#38d9e8]/40 bg-[#38d9e8]/15 px-2 py-0.5 text-[10.5px] font-bold text-[#38d9e8]">
        实时流派参考
      </span>
      <span class="num text-[10.5px] text-[#6c788b]">101 海斗实测 · {{ layout.toggleSideHotkey }}</span>
    </div>
    <div class="flex flex-1 flex-col items-center justify-center text-center text-xs text-[#a9b5c6]">
      <div class="font-semibold text-[#f2f5f9]">进局后自动加载本英雄出装与加点</div>
      <div class="mt-1 text-[11px] text-[#6c788b]">已购装备自动亮绿 · 海斗无符文字段显式留空</div>
    </div>
    <div class="border-t border-white/8 pt-1.5 text-[10px] text-[#6c788b]">
      点击穿透 · 退局 100ms 移至 (-32000, -32000)
    </div>
  </div>
</template>
