<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import { useOverlayLayout } from "@/composables/useOverlayLayout";
import { safeListen } from "@/lib/tauri";
import type { OcrTriggerEvent } from "@/types/ipc";

const { layout } = useOverlayLayout();
const lastTriggerText = ref<string | null>(null);
let unlistenTrigger: (() => void) | null = null;

onMounted(async () => {
  unlistenTrigger = await safeListen<OcrTriggerEvent>("hotkey:ocr-trigger", (ev) => {
    const dt = new Date(ev.timestampMs);
    const hh = String(dt.getHours()).padStart(2, "0");
    const mm = String(dt.getMinutes()).padStart(2, "0");
    const ss = String(dt.getSeconds()).padStart(2, "0");
    lastTriggerText.value = `已响应 ${layout.value.ocrHotkey} (${hh}:${mm}:${ss}) · M2 接入 WinRT OCR`;
  });
});

onUnmounted(() => {
  if (unlistenTrigger) {
    unlistenTrigger();
    unlistenTrigger = null;
  }
});
</script>

<template>
  <div
    class="flex h-full w-full flex-col justify-between rounded-[11px] border border-[#e5c07b]/50 bg-[#0a0e15]/90 px-2.5 py-1.5 shadow-2xl backdrop-blur-md"
    :style="{ opacity: layout.opacity }"
  >
    <div class="flex items-center justify-between border-b border-white/10 pb-1 text-[10px] text-[#a9b5c6]">
      <div class="flex items-center gap-2">
        <span class="rounded border border-[#38d9e8]/40 bg-[#38d9e8]/15 px-1.5 py-0.5 font-bold text-[#38d9e8]">
          强化推荐 · 紧凑贴顶
        </span>
        <span v-if="lastTriggerText" class="text-[#63e2b7]">{{ lastTriggerText }}</span>
        <span v-else>
          等待对局内按 <b class="text-[#f2f5f9]">{{ layout.ocrHotkey }}</b> 触发 WinRT OCR
        </span>
      </div>
      <span class="num text-[#6c788b]">101 全局胜率 + 本命 irank · Esc/15s 收起</span>
    </div>
    <div class="grid flex-1 grid-cols-3 gap-2.5 pt-1.5">
      <div
        v-for="slot in ['左卡槽', '中卡槽', '右卡槽']"
        :key="slot"
        class="flex flex-col justify-center rounded-lg border border-dashed border-white/15 bg-[#121823]/80 px-2.5 py-1.5"
      >
        <div class="text-[11px] font-bold text-[#f2f5f9]">{{ slot }} · 1:1 对齐</div>
        <div class="text-[10px] text-[#6c788b]">触发 OCR 后显示评级 / 胜率 / 选取率 / 理由</div>
      </div>
    </div>
  </div>
</template>
