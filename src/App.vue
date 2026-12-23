<script setup lang="ts">
import { defineAsyncComponent, onMounted } from "vue";
import { useAppStore } from "@/stores/app";
import { useLiveStore } from "@/stores/live";
import { useMatchesStore } from "@/stores/matches";
import type { SurfaceName } from "@/types/ipc";

// Surface-level async code-splitting: each WebView2 process ONLY loads & parses its own bundle
const MainWindow = defineAsyncComponent(() => import("@/windows/main/MainWindow.vue"));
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
