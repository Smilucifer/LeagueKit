import { onMounted, onUnmounted, ref } from "vue";
import { safeListen } from "@/lib/tauri";
import type { OverlayCursorEvent } from "@/types/ipc";

interface CachedTipBox {
  tipId: string;
  left: number;
  right: number;
  top: number;
  bottom: number;
}

/**
 * Click-through hover hit-tester for `WS_EX_TRANSPARENT` overlay windows.
 *
 * Subscribes to backend read-only Win32 cursor coordinates (`overlay:cursor`) and maps
 * `(nx, ny)` against cached `[data-patch-tip-id]` bounding rects refreshed ONLY when the DOM
 * or viewport resizes (via MutationObserver + ResizeObserver), avoiding per-tick `querySelectorAll`
 * and forced synchronous layout (`getBoundingClientRect`) over active LoL frames.
 */
export function useOverlayHover(haloPx = 8) {
  const hoveredTipId = ref<string | null>(null);
  let unlisten: (() => void) | null = null;
  let observer: MutationObserver | null = null;
  let resizeObserver: ResizeObserver | null = null;
  let disposed = false;
  let dirty = true;
  let rafScheduled = false;
  let cachedBoxes: CachedTipBox[] = [];

  function rebuildBoxes() {
    dirty = false;
    rafScheduled = false;
    const nodes = document.querySelectorAll<HTMLElement>("[data-patch-tip-id]");
    if (nodes.length === 0) {
      cachedBoxes = [];
      return;
    }
    const next: CachedTipBox[] = [];
    for (const el of nodes) {
      const r = el.getBoundingClientRect();
      if (r.width <= 0 || r.height <= 0) continue;
      const tipId = el.dataset.patchTipId;
      if (!tipId) continue;
      next.push({
        tipId,
        left: r.left - haloPx,
        right: r.right + haloPx,
        top: r.top - haloPx,
        bottom: r.bottom + haloPx,
      });
    }
    cachedBoxes = next;
  }

  function markDirty() {
    dirty = true;
    if (!rafScheduled && !disposed) {
      rafScheduled = true;
      requestAnimationFrame(() => {
        if (!disposed && dirty) {
          rebuildBoxes();
        } else {
          rafScheduled = false;
        }
      });
    }
  }

  function isInsidePopup(node: Node | null): boolean {
    if (!node) return false;
    const el = node instanceof Element ? node : node.parentElement;
    return el !== null && el.closest("[data-patch-tip-popup]") !== null;
  }

  function isPopupOnlyNode(node: Node): boolean {
    if (node.nodeType === Node.COMMENT_NODE) return true;
    return node instanceof Element && node.hasAttribute("data-patch-tip-popup");
  }

  function isPurePopupMutation(m: MutationRecord): boolean {
    if (isInsidePopup(m.target)) return true;
    if (m.type === "childList") {
      const total = m.addedNodes.length + m.removedNodes.length;
      if (total > 0) {
        for (const n of Array.from(m.addedNodes)) {
          if (!isPopupOnlyNode(n)) return false;
        }
        for (const n of Array.from(m.removedNodes)) {
          if (!isPopupOnlyNode(n)) return false;
        }
        return true;
      }
    }
    return false;
  }

  function hitTest(ev: OverlayCursorEvent) {
    if (!ev.inside || ev.nx < 0 || ev.ny < 0) {
      if (hoveredTipId.value !== null) {
        hoveredTipId.value = null;
      }
      return;
    }
    if (dirty) {
      rebuildBoxes();
    }
    if (cachedBoxes.length === 0) {
      if (hoveredTipId.value !== null) {
        hoveredTipId.value = null;
      }
      return;
    }
    const cx = ev.nx * window.innerWidth;
    const cy = ev.ny * window.innerHeight;
    let matched: string | null = null;
    for (const box of cachedBoxes) {
      if (cx >= box.left && cx <= box.right && cy >= box.top && cy <= box.bottom) {
        matched = box.tipId;
        break;
      }
    }
    if (hoveredTipId.value !== matched) {
      hoveredTipId.value = matched;
    }
  }

  onMounted(async () => {
    markDirty();
    observer = new MutationObserver((records) => {
      for (const m of records) {
        if (!isPurePopupMutation(m)) {
          markDirty();
          return;
        }
      }
    });
    observer.observe(document.body, {
      childList: true,
      subtree: true,
      characterData: true,
      attributes: true,
      attributeFilter: ["data-patch-tip-id", "style", "class"],
    });
    if (typeof ResizeObserver !== "undefined") {
      resizeObserver = new ResizeObserver(markDirty);
      resizeObserver.observe(document.documentElement);
    }

    const fn = await safeListen<OverlayCursorEvent>("overlay:cursor", hitTest);
    if (disposed) {
      fn();
      return;
    }
    unlisten = fn;
  });

  onUnmounted(() => {
    disposed = true;
    observer?.disconnect();
    observer = null;
    resizeObserver?.disconnect();
    resizeObserver = null;
    if (unlisten) {
      unlisten();
      unlisten = null;
    }
  });

  return {
    hoveredTipId,
  };
}
