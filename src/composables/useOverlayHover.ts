import { onMounted, onUnmounted, ref } from "vue";
import { safeListen } from "@/lib/tauri";
import type { OverlayCursorEvent } from "@/types/ipc";

/**
 * Click-through hover hit-tester for `WS_EX_TRANSPARENT` overlay windows.
 *
 * Subscribes to backend read-only Win32 cursor coordinates (`overlay:cursor`) and maps
 * `(nx, ny)` against all mounted `[data-patch-tip-id]` elements with a generous pixel halo
 * so hovering small buff/nerf/adjust triangles opens rich detail cards without ever
 * blocking mouse clicks to the League client underneath.
 */
export function useOverlayHover(haloPx = 8) {
  const hoveredTipId = ref<string | null>(null);
  let unlisten: (() => void) | null = null;
  let disposed = false;

  function hitTest(ev: OverlayCursorEvent) {
    if (!ev.inside || ev.nx < 0 || ev.ny < 0) {
      hoveredTipId.value = null;
      return;
    }
    const cx = ev.nx * window.innerWidth;
    const cy = ev.ny * window.innerHeight;
    const nodes = document.querySelectorAll<HTMLElement>("[data-patch-tip-id]");
    let matched: string | null = null;
    for (const el of nodes) {
      const r = el.getBoundingClientRect();
      if (r.width <= 0 || r.height <= 0) continue;
      if (
        cx >= r.left - haloPx &&
        cx <= r.right + haloPx &&
        cy >= r.top - haloPx &&
        cy <= r.bottom + haloPx
      ) {
        matched = el.dataset.patchTipId ?? null;
        break;
      }
    }
    hoveredTipId.value = matched;
  }

  onMounted(async () => {
    const fn = await safeListen<OverlayCursorEvent>("overlay:cursor", hitTest);
    if (disposed) {
      fn();
      return;
    }
    unlisten = fn;
  });

  onUnmounted(() => {
    disposed = true;
    if (unlisten) {
      unlisten();
      unlisten = null;
    }
  });

  return {
    hoveredTipId,
  };
}
