<script setup lang="ts">
import { defineAsyncComponent, onMounted } from "vue";
import { useAppStore } from "@/stores/app";
import { useLiveStore } from "@/stores/live";
import { useMatchesStore } from "@/stores/matches";
import type { SurfaceName } from "@/types/ipc";
import StartupWindow from "@/components/StartupWindow.vue";

// Vue replaces the loading shell on both success and failure. Keep its
// controls alive through the browser's click, which follows pointerup / Space.
async function loadMainWindow() {
  const controller = new AbortController();
  const options = { capture: true, signal: controller.signal };
  const inHeader = (e: Event) =>
    e.target instanceof Element && e.target.closest("[data-window-boot] header");
  const pressed = new Set<number | "Space">();
  let finish: (() => void) | undefined;

  function release(key?: number | "Space") {
    if (key === undefined) pressed.clear();
    else pressed.delete(key);
    if (finish && !pressed.size) window.setTimeout(() => {
      if (!pressed.size) finish?.();
    }, 0);
  }

  window.addEventListener("pointerdown", (e) => {
    if (e.isPrimary && e.button === 0 && inHeader(e)) pressed.add(e.pointerId);
  }, options);
  window.addEventListener("pointerup", (e) => release(e.pointerId), options);
  window.addEventListener("pointercancel", (e) => release(e.pointerId), options);
  window.addEventListener("keydown", (e) => {
    if (e.key === " " && inHeader(e)) pressed.add("Space");
  }, options);
  window.addEventListener("keyup", (e) => {
    if (e.key === " ") release("Space");
  }, options);
  window.addEventListener("blur", () => release(), { signal: controller.signal });

  try {
    return await import("@/windows/main/MainWindow.vue");
  } finally {
    if (pressed.size) {
      // Windows can swallow a release during a native move or focus change.
      await new Promise<void>((resolve) => {
        const limit = window.setTimeout(resolve, 2000);
        finish = () => {
          window.clearTimeout(limit);
          resolve();
        };
      });
    }
    controller.abort();
  }
}

// Surface-level async code-splitting: each WebView2 process ONLY loads & parses its own bundle
const MainWindow = defineAsyncComponent({
  loader: loadMainWindow,
  // Keep a working titlebar in the entry bundle if either lazy asset stalls.
  loadingComponent: StartupWindow,
  errorComponent: StartupWindow,
  delay: 120,
});
const OverlayAugments = defineAsyncComponent(
  () => import("@/windows/overlays/OverlayAugments.vue")
);
const OverlayDeath = defineAsyncComponent(() => import("@/windows/overlays/OverlayDeath.vue"));
const OverlayBuild = defineAsyncComponent(() => import("@/windows/overlays/OverlayBuild.vue"));
const OverlayPlayers = defineAsyncComponent(() => import("@/windows/overlays/OverlayPlayers.vue"));
const OverlayDraft = defineAsyncComponent(() => import("@/windows/overlays/OverlayDraft.vue"));

const props = defineProps<{ surface: SurfaceName }>();

onMounted(() => {
  if (props.surface === "main") {
    void useLiveStore().bootstrap("main");
    void useAppStore().bootstrap();
    void useMatchesStore().ensureAutoSyncListener();
  } else if (props.surface === "overlay-players") {
    // Dormant empty shell while disabled by default: OverlayPlayers lazily bootstraps liveStore
    // & DDragon ONLY if layout.players.enabled or previewActive becomes true.
  } else {
    void useLiveStore().bootstrap(props.surface);
    if (props.surface === "overlay-build" || props.surface === "overlay-draft") {
      const matchesStore = useMatchesStore();
      void matchesStore.ensureDDragon();
      void matchesStore.ensureHexData(false);
    }
  }
});
</script>

<template>
  <MainWindow v-if="surface === 'main'" />
  <OverlayAugments v-else-if="surface === 'overlay-augments'" />
  <OverlayDeath v-else-if="surface === 'overlay-death'" />
  <OverlayBuild v-else-if="surface === 'overlay-build'" />
  <OverlayPlayers v-else-if="surface === 'overlay-players'" />
  <OverlayDraft v-else-if="surface === 'overlay-draft'" />
</template>
