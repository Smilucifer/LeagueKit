import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function safeInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T | null> {
  if (!isTauriRuntime()) {
    return null;
  }
  return invoke<T>(cmd, args);
}

export async function safeListen<T>(
  event: string,
  handler: (payload: T) => void
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<T>(event, (e) => handler(e.payload));
}

export interface DragDelta {
  gesture: number;
  sequence: number;
  phase: "move" | "end" | "cancel";
  // Total CSS displacement since the press, plus its original titlebar anchor.
  x: number;
  y: number;
  anchorX: number;
  anchorY: number;
}

// Dispatch titlebar controls separately from asynchronous game and database work.
function windowAction(action: "minimize" | "toggle_maximize" | "close" | "drag", delta?: DragDelta): Promise<void> {
  return isTauriRuntime() ? invoke<void>("main_window_action", { action, delta }) : Promise.resolve();
}

export const minimizeMainWindow = () => windowAction("minimize");
export const toggleMaximizeMainWindow = () => windowAction("toggle_maximize");
export const dragMainWindow = (delta: DragDelta) => windowAction("drag", delta);

export async function closeMainWindow(): Promise<void> {
  try {
    // Rust intercepts CloseRequested for both the titlebar and Alt+F4.
    await windowAction("close");
  } catch (error) {
    console.warn("[window] Close request failed, minimizing instead", error);
    await minimizeMainWindow();
  }
}
