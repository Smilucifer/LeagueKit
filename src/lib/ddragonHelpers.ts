import { useMatchesStore } from "@/stores/matches";
import type { ChampionMeta, ItemMeta } from "@/types/ipc";

/** Normalize Arena / KIWI / Ornn item variant IDs (e.g. 223089 -> 3089). */
export function normalizeItemId(id: number): number {
  return id >= 10000 ? id % 10000 : id;
}

/** Shared DDragon lookup helpers backed by `useMatchesStore` (eliminates duplicate SFC boilerplate). */
export function useDDragonHelpers() {
  const matchesStore = useMatchesStore();

  function champMeta(id: number): ChampionMeta | null {
    return matchesStore.championMeta(id);
  }

  function champIcon(id: number): string {
    return matchesStore.championMeta(id)?.iconUrl ?? "";
  }

  function champName(id: number): string {
    return matchesStore.championMeta(id)?.name ?? (id > 0 ? `#${id}` : "—");
  }

  function itemMeta(id: number): ItemMeta | null {
    return matchesStore.itemMeta(id);
  }

  function itemIcon(id: number): string {
    return matchesStore.itemMeta(id)?.iconUrl ?? "";
  }

  function itemName(id: number): string {
    return matchesStore.itemMeta(id)?.name ?? `#${normalizeItemId(id)}`;
  }

  return {
    normalizeItemId,
    champMeta,
    champIcon,
    champName,
    itemMeta,
    itemIcon,
    itemName,
  };
}
