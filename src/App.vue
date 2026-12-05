<script setup lang="ts">
import { onMounted } from "vue";
import { useAppStore } from "@/stores/app";
import type { SurfaceName } from "@/types/ipc";
import MainWindow from "@/windows/main/MainWindow.vue";
import OverlayAugments from "@/windows/overlays/OverlayAugments.vue";
import OverlayDeath from "@/windows/overlays/OverlayDeath.vue";
import OverlayBuild from "@/windows/overlays/OverlayBuild.vue";
import OverlayPlayers from "@/windows/overlays/OverlayPlayers.vue";
import OverlayDraft from "@/windows/overlays/OverlayDraft.vue";

const props = defineProps<{ surface: SurfaceName }>();
const store = useAppStore();

onMounted(() => {
  if (props.surface === "main") {
    void store.bootstrap();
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
