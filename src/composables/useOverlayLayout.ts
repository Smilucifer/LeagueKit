import { computed, onMounted, onUnmounted, ref } from "vue";
import { safeInvoke, safeListen } from "@/lib/tauri";
import { DEFAULT_LAYOUT, useHotkeyStatus } from "@/stores/app";
import type { HotkeyBindStatus, OverlayLayoutConfig, OverlayLayoutSnapshot } from "@/types/ipc";

export function useOverlayLayout(sideSurface?: "players" | "draft" | "build") {
  const layout = ref<OverlayLayoutConfig>(structuredClone(DEFAULT_LAYOUT));
  const previewActive = ref(false);
  let unlisteners: Array<() => void> = [];
  let disposed = false;

  let receivedLayout = false;
  let layoutRevision = 0;
  let previewVersion = 0;
  const { hotkeyStatus, accept, refresh } = useHotkeyStatus();
  const sideHotkey = computed(() => {
    if (!sideSurface || previewActive.value || layout.value[sideSurface]?.enabled === false) return "";
    const key = layout.value.toggleSideHotkey?.trim();
    const status = hotkeyStatus.value;
    return key && status?.sideBound && status.sideCombo === key ? key : "";
  });

  async function applyLayout({ layoutRevision: revision, hotkeyStatus: status, ...next }: OverlayLayoutSnapshot) {
    if (revision != null && revision < layoutRevision) return;
    if (revision != null) layoutRevision = revision;
    receivedLayout = true;
    layout.value = next;
    if (!sideSurface) return;
    if (status) {
      accept(status);
    } else if (next[sideSurface]?.enabled !== false && next.toggleSideHotkey?.trim()) {
      // Compatibility with layouts sent without a binding snapshot.
      await refresh(false).catch(() => null);
    }
  }

  onMounted(async () => {
    const listeners = await Promise.all([
      safeListen<OverlayLayoutSnapshot>("overlay:layout", (next) => {
        void applyLayout(next);
      }),
      safeListen<boolean>("overlay:preview", (active) => {
        previewVersion++;
        previewActive.value = Boolean(active);
      }),
      ...(sideSurface ? [safeListen<HotkeyBindStatus>("hotkeys:status", accept)] : []),
    ]);
    if (disposed) {
      for (const fn of listeners) fn();
      return;
    }
    unlisteners = listeners;

    const [initial, initialPreview] = await Promise.all([
      safeInvoke<OverlayLayoutSnapshot>("get_overlay_layout"),
      safeInvoke<boolean>("get_overlay_preview_active"),
    ]);
    if (disposed) return;
    if (previewVersion === 0 && typeof initialPreview === "boolean") {
      previewActive.value = initialPreview;
    }
    if (!receivedLayout) await applyLayout(initial ?? layout.value);
  });

  onUnmounted(() => {
    disposed = true;
    for (const fn of unlisteners) {
      fn();
    }
    unlisteners = [];
  });

  return { layout, previewActive, sideHotkey };
}
