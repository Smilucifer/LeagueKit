import { onMounted, onUnmounted, ref } from "vue";
import { safeInvoke, safeListen } from "@/lib/tauri";
import { DEFAULT_LAYOUT } from "@/stores/app";
import type { OverlayLayoutConfig } from "@/types/ipc";

export function useOverlayLayout() {
  const layout = ref<OverlayLayoutConfig>(structuredClone(DEFAULT_LAYOUT));
  let unlisten: (() => void) | null = null;
  let disposed = false;

  onMounted(async () => {
    const initial = await safeInvoke<OverlayLayoutConfig>("get_overlay_layout");
    if (disposed) return;
    if (initial) {
      layout.value = initial;
    }
    const fn = await safeListen<OverlayLayoutConfig>("overlay:layout", (next) => {
      layout.value = next;
    });
    if (disposed) {
      fn();
    } else {
      unlisten = fn;
    }
  });

  onUnmounted(() => {
    disposed = true;
    if (unlisten) {
      unlisten();
      unlisten = null;
    }
  });

  return { layout };
}
