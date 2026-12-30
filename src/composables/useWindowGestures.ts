import { onBeforeUnmount } from "vue";
import { dragMainWindow, isTauriRuntime, toggleMaximizeMainWindow, type DragDelta } from "@/lib/tauri";
import "@/styles/windowGestures.css";

// A component-local counter would restart when the main shell replaces the
// startup shell. The time origin also keeps IDs ordered across document reloads.
let lastGesture = 0;

// Wry enables ICoreWebView2Settings9 on WebView2 123+. Plain Chromium
// also understands the CSS property, but cannot move a native window.
function hasNativeCaption() {
  const chrome = (window as Window & { chrome?: { webview?: unknown } }).chrome;
  const runtime = navigator.userAgent.match(/Edg\/(\d+)/) ?? navigator.userAgent.match(/Chrome\/(\d+)/);
  return isTauriRuntime() && !!chrome?.webview && Number(runtime?.[1]) >= 123 &&
    CSS.supports("app-region", "drag");
}

function dragArea(event: MouseEvent) {
  if (event.button !== 0 || !(event.target instanceof Element)) return null;
  const area = event.target.closest("[data-window-drag],button,a,input,select,textarea,form,[role=button],[contenteditable]");
  return area instanceof HTMLElement && area.dataset.windowDrag === "deep" ? area : null;
}

export function useWindowGestures(onError: (error: unknown) => void = console.error) {
  const native = hasNativeCaption();
  document.documentElement.toggleAttribute("data-native-drag", native);

  let stopPress: (() => void) | undefined;
  let lastArea: HTMLElement | null = null;
  let taps = 0;
  function cancelGesture() {
    stopPress?.();
    lastArea = null;
    taps = 0;
  }

  // Older engines keep the original pointer captured. Send only measured
  // movement, never an instruction to start dragging at a later mouse press.
  function prepareDrag(event: PointerEvent) {
    if (native) return;
    const area = dragArea(event);
    if (stopPress || !area || lastArea !== area) cancelGesture();
    if (!area || !event.isPrimary) return;
    const { pointerId, screenX: startX, screenY: startY } = event;
    area.setPointerCapture(pointerId);
    const listeners = new AbortController();
    const { signal } = listeners;
    const gesture = Math.max(lastGesture + 1, Math.floor((performance.timeOrigin + performance.now()) * 1000));
    lastGesture = gesture;
    const anchorX = event.clientX / window.innerWidth;
    const anchorY = event.clientY;
    let sequence = 0;
    let x = startX, y = startY;
    let sentX = x, sentY = y;
    let moved = false;
    let sending = false;
    let frame: number | undefined;
    stopPress = finish;

    function packet(phase: DragDelta["phase"], screenX: number, screenY: number): DragDelta {
      return {
        gesture, sequence: ++sequence, phase, anchorX, anchorY,
        x: screenX - startX, y: screenY - startY,
      };
    }

    function finish(release?: PointerEvent) {
      stopPress = undefined;
      listeners.abort();
      if (frame !== undefined) cancelAnimationFrame(frame);
      if (area?.hasPointerCapture(pointerId)) area.releasePointerCapture(pointerId);
      if (!moved) return;
      // The last move can still be in flight. Commit the actual release now,
      // or invalidate the gesture without flushing queued movement on cancel.
      const final = release
        ? packet("end", release.screenX, release.screenY)
        : packet("cancel", sentX, sentY);
      void dragMainWindow(final).catch(onError);
    }

    function schedule() {
      if (!signal.aborted && !sending && frame === undefined && (x !== sentX || y !== sentY)) {
        frame = requestAnimationFrame(send);
      }
    }
    async function send() {
      frame = undefined;
      if (signal.aborted || (x === sentX && y === sentY)) return;
      sentX = x;
      sentY = y;
      sending = true;
      try {
        await dragMainWindow(packet("move", x, y));
      } catch (error) {
        if (!signal.aborted) {
          cancelGesture();
          onError(error);
        }
      } finally {
        sending = false;
        schedule();
      }
    }

    window.addEventListener("pointermove", (e) => {
      if (e.pointerId !== pointerId) return;
      if (!(e.buttons & 1)) return cancelGesture();
      x = e.screenX;
      y = e.screenY;
      if (moved) return schedule();
      if (Math.max(Math.abs(x - sentX), Math.abs(y - sentY)) < 4) return;
      moved = true;
      void send();
    }, { signal });
    window.addEventListener("pointerup", (e) => {
      if (e.pointerId !== pointerId) return;
      if (e.button !== 0) return cancelGesture();
      lastArea = moved ? null : area;
      taps = moved ? 0 : taps + 1;
      finish(e);
    }, { signal });
    const onCancel = (e: PointerEvent) => {
      if (e.pointerId === pointerId) cancelGesture();
    };
    window.addEventListener("pointercancel", onCancel, { signal });
    area.addEventListener("lostpointercapture", onCancel, { signal });
    window.addEventListener("blur", cancelGesture, { signal });
    window.addEventListener("keydown", (e) => {
      if (e.key === "Escape") cancelGesture();
    }, { signal, capture: true });
  }

  function onTitleDoubleClick(event: MouseEvent) {
    if (native) return;
    const maximize = taps >= 2 && lastArea === dragArea(event);
    cancelGesture();
    if (maximize) void toggleMaximizeMainWindow().catch(onError);
  }

  onBeforeUnmount(cancelGesture);
  return { prepareDrag, onTitleDoubleClick, cancelGesture };
}
