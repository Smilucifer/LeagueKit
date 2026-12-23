import { onMounted, onUnmounted, ref } from "vue";
import { safeInvoke, safeListen } from "@/lib/tauri";
import { DEFAULT_LAYOUT } from "@/stores/app";
import type { OverlayLayoutConfig } from "@/types/ipc";

export function useOverlayLayout() {
  const layout = ref<OverlayLayoutConfig>(structuredClone(DEFAULT_LAYOUT));
  const previewActive = ref(false);
  let unlisteners: Array<() => void> = [];
  let disposed = false;

  onMounted(async () => {
    const [fnLayout, fnPreview] = await Promise.all([
      safeListen<OverlayLayoutConfig>("overlay:layout", (next) => {
        layout.value = next;
      }),
      safeListen<boolean>("overlay:preview", (active) => {
        previewActive.value = Boolean(active);
      }),
    ]);
    if (disposed) {
      fnLayout();
      fnPreview();
      return;
    }
    unlisteners = [fnLayout, fnPreview];

    const [initial, initialPreview] = await Promise.all([
      safeInvoke<OverlayLayoutConfig>("get_overlay_layout"),
      safeInvoke<boolean>("get_overlay_preview_active"),
    ]);
    if (disposed) return;
    if (initial) {
      layout.value = initial;
    }
    if (typeof initialPreview === "boolean") {
      previewActive.value = initialPreview;
    }
  });

  onUnmounted(() => {
    disposed = true;
    for (const fn of unlisteners) {
      fn();
    }
    unlisteners = [];
  });

  return { layout, previewActive };
}
