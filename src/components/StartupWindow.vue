<script setup lang="ts">
import { onUnmounted, ref } from "vue";
import { useWindowGestures } from "@/composables/useWindowGestures";
import { closeMainWindow, minimizeMainWindow, toggleMaximizeMainWindow } from "@/lib/tauri";

defineProps<{ error?: Error }>();
const slow = ref(false);
const controlError = ref(false);
const { prepareDrag, onTitleDoubleClick } = useWindowGestures(() => { controlError.value = true; });
// Keep waiting for the original import. A late success replaces this shell.
const timer = window.setTimeout(() => { slow.value = true; }, 8000);
onUnmounted(() => window.clearTimeout(timer));

async function run(action: () => Promise<void>) {
  try {
    await action();
  } catch {
    controlError.value = true;
  }
}

function reload() {
  // A failed dynamic import or CSS preload can stay cached for this document.
  window.location.reload();
}
</script>

<template>
  <div
    data-window-boot
    class="obsidian-bg flex h-screen flex-col"
    @pointerdown="prepareDrag"
    @dblclick="onTitleDoubleClick"
  >
    <header
      data-window-drag="deep"
      class="flex h-[46px] shrink-0 items-center border-b border-[#9a7b42]/30 bg-[#0e0c0a] pl-5 text-[#a99e8e]"
    >
      <span class="font-display flex-1 font-bold tracking-wider text-[#f5efe6]">LEAGUEKIT</span>
      <button
        type="button" title="最小化" aria-label="最小化"
        class="size-[46px] cursor-pointer text-[18px] hover:bg-[#191613] hover:text-[#f0d9a0]"
        @click="run(minimizeMainWindow)"
      >−</button>
      <button
        type="button" title="最大化 / 还原" aria-label="最大化 / 还原"
        class="size-[46px] cursor-pointer text-[15px] hover:bg-[#191613] hover:text-[#f0d9a0]"
        @click="run(toggleMaximizeMainWindow)"
      >□</button>
      <button
        type="button" title="隐藏到托盘" aria-label="隐藏到托盘"
        class="size-[46px] cursor-pointer text-[18px] hover:bg-[#d9778a]/30 hover:text-[#f5efe6]"
        @click="run(closeMainWindow)"
      >×</button>
    </header>
    <main class="flex flex-1 flex-col items-center justify-center gap-4 text-[14px]">
      <p v-if="error || slow" role="alert">{{ error ? "主窗口加载失败" : "主窗口加载超时" }}</p>
      <p v-else role="status">正在打开 LeagueKit…</p>
      <p v-if="controlError" role="alert">窗口操作失败，请使用托盘菜单</p>
      <button
        v-if="error || slow || controlError" type="button"
        class="cursor-pointer border border-[#9a7b42] px-4 py-1.5 text-[#f0d9a0] hover:bg-[#241d13]"
        @click="reload"
      >重新加载</button>
    </main>
  </div>
</template>
