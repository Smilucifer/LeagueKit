import type { LiveClientSnapshot } from "@/types/ipc";

// Owned augments are independent of the number of choices on a single card screen.
export const MAX_AUGMENTS = 6;

export function ownedAugments(ids: readonly number[]) {
  return [...new Set(ids.filter(id => Number.isInteger(id) && id > 0))].slice(0, MAX_AUGMENTS);
}

// Only use the initial award count for snapshots without per-source progress.
export function transmuteCount(sourceId: number) {
  if (sourceId === 1243) return 2;
  if (sourceId === 1237 || sourceId === 1238) return 1;
  return null;
}

export function pendingAugmentGrants(snap: Pick<LiveClientSnapshot, "pendingTransmutes" | "pendingGrants">) {
  return snap.pendingGrants ?? (snap.pendingTransmutes ?? []).map(sourceId => ({
    sourceId, remaining: transmuteCount(sourceId),
  }));
}
