<script setup lang="ts">
import { useOverlayLayout } from "@/composables/useOverlayLayout";

const { layout } = useOverlayLayout();
</script>

<template>
  <div
    class="flex h-full w-full flex-col justify-between rounded-xl border border-[#38d9e8]/35 bg-[#0a0e15]/88 p-3 shadow-2xl backdrop-blur-md"
    :style="{ opacity: layout.opacity }"
  >
    <div class="flex items-center justify-between border-b border-white/10 pb-1.5">
      <span class="rounded border border-[#38d9e8]/40 bg-[#38d9e8]/15 px-2 py-0.5 text-[10.5px] font-bold text-[#38d9e8]">
        本局十人速览
      </span>
      <span class="num text-[10px] text-[#6c788b]">热键 {{ layout.toggleSideHotkey }} 显隐</span>
    </div>
    <div class="flex flex-1 items-center justify-center text-center text-xs text-[#a9b5c6]">
      进局后展示 10 名玩家分定位评分 v2 与闪现异位提示
    </div>
    <div class="border-t border-white/8 pt-1 text-[10px] text-[#6c788b]">
      无数据时保持空态 · 绝不冒充上一局阵容
    </div>
  </div>
</template>
