import { onMounted, onUnmounted, ref } from "vue";
import { safeInvoke, safeListen } from "@/lib/tauri";
import { DEFAULT_LAYOUT } from "@/stores/app";
import type { OverlayLayoutConfig } from "@/types/ipc";

export function useOverlayLayout() {
  const layout = ref<OverlayLayoutConfig>(structuredClone(DEFAULT_LAYOUT));
  let unlisten: (() => void) | null = null;

  onMounted(async () => {
    const initial = await safeInvoke<OverlayLayoutConfig>("get_overlay_layout");
    if (initial) {
      layout.value = initial;
    }
    unlisten = await safeListen<OverlayLayoutConfig>("overlay:layout", (next) => {
      layout.value = next;
    });
  });

  onUnmounted(() => {
    if (unlisten) {
      unlisten();
      unlisten = null;
    }
  });

  return { layout };
}
