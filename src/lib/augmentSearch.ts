import type { AugmentCatalogItem } from "@/types/ipc";
import { transmuteCount } from "@/lib/augmentLoadout";

type Pinyin = typeof import("pinyin-pro").pinyin;

const aliases = new Map([
  ["珠光护手", ["法爆", "法暴", "珠光户手"]],
  ["钢化你心", ["心之钢"]],
  ["物理转魔法", ["ad转ap"]],
  ["魔法转物理", ["ap转ad"]],
]);

export function searchKey(text: string) {
  return text.normalize("NFKC").toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");
}

export function isTransmuteQuery(key: string) {
  return /^(?:质变|(?:aram)?transmute|zhibian)/.test(key) || transmuteCount(Number(key)) != null;
}

export function isHeldAugment(id: number, item: AugmentCatalogItem | null) {
  if (!Number.isInteger(id) || id <= 0 || id === 3176 || transmuteCount(id) != null) return false;
  // An outage must not erase an already held ID from the user's draft.
  if (!item) return true;
  return ![item.name, item.nameEn].some(value => {
    const key = searchKey(value || "");
    return isTransmuteQuery(key) || /blankname|placeholder/.test(key);
  });
}

// Called once per catalog, never once per keystroke. Keep the pinyin dictionary
// behind the editor's dynamic import so HUD windows do not load it.
export function indexAugments(items: AugmentCatalogItem[], pinyin?: Pinyin) {
  // Unnamed entries aren't searchable, but the current loadout can still
  // contain one when the catalog is partially loaded.
  return items.filter(item => item.name?.trim() && isHeldAugment(item.id, item)).map(item => {
    const name = searchKey(item.name);
    const english = searchKey(item.nameEn || "");
    const syllables = pinyin?.(name, { type: "array", toneType: "none", v: true }) ?? [];
    return {
      item,
      names: [String(item.id), name, english, english.replace(/^aram/, "")],
      aliases: aliases.get(name) ?? [],
      spelling: syllables.join(""),
      initials: syllables.map(word => word[0]).join(""),
    };
  });
}

type Entry = ReturnType<typeof indexAugments>[number];

function rank(entry: Entry, key: string) {
  if (entry.names.includes(key)) return 0;
  if (entry.names.some(name => name.startsWith(key))) return 1;
  if (entry.aliases.includes(key)) return 2;
  if (entry.spelling.startsWith(key)) return 3;
  if (entry.initials.startsWith(key)) return 4;
  if (entry.names.some(name => name.includes(key))) return 5;
  if (entry.spelling.includes(key) || entry.initials.includes(key)) return 6;
  return -1;
}

export function searchAugments(index: Entry[], key: string, owned: number[]) {
  const available = index.filter(({ item }) => !owned.includes(item.id));
  if (!key) return available.map(({ item }) => item);
  if (isTransmuteQuery(key)) return [];
  return available
    .map(entry => ({ item: entry.item, score: rank(entry, key) }))
    .filter(match => match.score >= 0)
    .sort((a, b) => a.score - b.score || a.item.id - b.item.id)
    .map(({ item }) => item);
}
