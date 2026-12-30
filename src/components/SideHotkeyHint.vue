<script setup lang="ts">
defineProps<{ combo: string; label: string }>();
</script>

<template>
  <span v-if="combo" class="side-hint">
    <kbd>{{ combo }}</kbd>
    {{ label }}
  </span>
</template>

<style scoped>
.side-hint {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  flex: none;
  max-width: 100%;
  pointer-events: none;
  white-space: nowrap;
  color: #e3d9c8;
  font-size: 12px;
  font-weight: 500;
  line-height: 1.2;
}
kbd {
  padding: 2px 6px;
  border: 1px solid #bd9755;
  border-radius: 4px;
  box-shadow: inset 0 -2px #71562c;
  background: #282012;
  color: #ffe4a6;
  font: 700 13px/16px Consolas, monospace;
  white-space: normal;
  overflow-wrap: anywhere;
}
</style>
