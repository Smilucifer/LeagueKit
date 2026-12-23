<script setup lang="ts">
import { onMounted } from "vue";
import { useAppStore } from "@/stores/app";
import { useLiveStore } from "@/stores/live";
import { useMatchesStore } from "@/stores/matches";
import type { SurfaceName } from "@/types/ipc";
import MainWindow from "@/windows/main/MainWindow.vue";
import OverlayAugments from "@/windows/overlays/OverlayAugments.vue";
import OverlayDeath from "@/windows/overlays/OverlayDeath.vue";
import OverlayBuild from "@/windows/overlays/OverlayBuild.vue";
import OverlayPlayers from "@/windows/overlays/OverlayPlayers.vue";
import OverlayDraft from "@/windows/overlays/OverlayDraft.vue";

const props = defineProps<{ surface: SurfaceName }>();
const store = useAppStore();
const liveStore = useLiveStore();
const matchesStore = useMatchesStore();

onMounted(() => {
  void liveStore.bootstrap(props.surface);
  if (props.surface === "main") {
    void store.bootstrap();
    void matchesStore.ensureAutoSyncListener();
  } else {
    // Only preload DDragon / HexData on overlay WebViews that actually render them
    if (
      props.surface === "overlay-build" ||
      props.surface === "overlay-players" ||
      props.surface === "overlay-draft"
    ) {
      void matchesStore.ensureDDragon();
    }
    if (props.surface === "overlay-draft" || props.surface === "overlay-build") {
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
