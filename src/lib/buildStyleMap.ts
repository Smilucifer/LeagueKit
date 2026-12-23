import type { BuildAdvisory, ItemMeta } from "@/types/ipc";
import { normalizeItemId } from "@/lib/ddragonHelpers";

// Known LoL/ARAM/KIWI base IDs for boots, starter/consumable, and archetype situational filtering
export const BOOT_BASE_IDS = new Set<number>([
  1001, 2422, 3005, 3006, 3009, 3010, 3013, 3020, 3047, 3111, 3117, 3158,
]);

export const STARTER_BASE_IDS = new Set<number>([
  1054, 1055, 1056, 1082, 1083, 2003, 2031, 2051, 2055, 3112, 3177, 3184, 3802,
]);

export const ENCHANTER_BASES = new Set<number>([
  6617, 2526, 6616, 3504, 6621, 3107, 3222, 6620, 4005, 2065, 3109, 3190, 4011,
]);
export const ON_HIT_BASES = new Set<number>([3153, 3124, 3091, 3302, 6672, 3115]);
export const LETHALITY_BASES = new Set<number>([
  3142, 6696, 3814, 6701, 6697, 6695, 6694, 3179, 6698,
]);
export const BRUISER_SPECIAL_BASES = new Set<number>([6333, 3156, 6692]);

export const URGENCY_RANK: Record<string, number> = {
  high: 0,
  medium: 1,
  info: 2,
};

export function pct(v: number | null | undefined): string {
  return typeof v === "number" && v > 0 ? `${(v * 100).toFixed(1)}%` : "—";
}

export function isAugmentAdvisory(adv: BuildAdvisory): boolean {
  return (
    adv.triggerSource === "augment" ||
    adv.kind === "destiny_weapon" ||
    adv.kind === "special" ||
    adv.kind === "augment_synergy"
  );
}

export function urgencyScore(urgency?: string): number {
  if (!urgency) return 1;
  return URGENCY_RANK[urgency] ?? 1;
}

export function augmentRarityBorderCls(level: string): string {
  if (level === "kPrismatic") {
    return "border-[#d8b4fe]/90 bg-[#25133b]";
  }
  if (level === "kGold") {
    return "border-[#f5c97a]/90 bg-[#2b200d]";
  }
  if (level === "kSilver") {
    return "border-[#cbd5e1]/80 bg-[#1e293b]";
  }
  return "border-[#d4a853]/45 bg-[#151c2c]";
}

export function threatTagCls(tag: string): string {
  if (tag.includes("叠甲")) {
    return "border-[#fb7185]/45 bg-[#36111c]/90 text-[#fda4af]";
  }
  if (tag.includes("魔抗")) {
    return "border-[#f472b6]/45 bg-[#331126]/90 text-[#f9a8d4]";
  }
  if (tag.includes("回复")) {
    return "border-[#34d399]/45 bg-[#0a2f25]/90 text-[#6ee7b7]";
  }
  if (tag.includes("暴击")) {
    return "border-[#fbbf24]/50 bg-[#362109]/90 text-[#fde68a]";
  }
  if (tag.includes("高盾")) {
    return "border-[#c084fc]/50 bg-[#271238]/90 text-[#e9d5ff]";
  }
  if (tag.includes("强控")) {
    return "border-[#38bdf8]/45 bg-[#0c2940]/90 text-[#7dd3fc]";
  }
  return "border-white/15 bg-white/[0.06] text-[#cbd5e1]";
}

export function counterKindLabel(kind: string): string {
  switch (kind) {
    case "penetration":
      return "穿透";
    case "grievous":
      return "重伤";
    case "defense":
      return "防装";
    case "hp_shred":
      return "切坦";
    case "anti_shield":
      return "破盾";
    default:
      return "针对";
  }
}

export function counterCardCls(kind: string, satisfied: boolean): string {
  if (satisfied) {
    return "border-[#34d399]/40 bg-gradient-to-r from-[#0b231b] to-[#111622]";
  }
  switch (kind) {
    case "penetration":
      return "border-[#fb7185]/55 bg-gradient-to-r from-[#281119] to-[#121622]";
    case "grievous":
      return "border-[#34d399]/50 bg-gradient-to-r from-[#0f241f] via-[#1c131c] to-[#121622]";
    case "defense":
      return "border-[#38bdf8]/50 bg-gradient-to-r from-[#0e1f33] via-[#141930] to-[#121622]";
    case "hp_shred":
      return "border-[#f59e0b]/55 bg-gradient-to-r from-[#261a0b] to-[#121622]";
    case "anti_shield":
      return "border-[#c084fc]/55 bg-gradient-to-r from-[#211330] to-[#121622]";
    default:
      return "border-[#38bdf8]/40 bg-gradient-to-r from-[#131d2d] to-[#121622]";
  }
}

export function counterKindPillCls(kind: string, satisfied: boolean): string {
  if (satisfied) {
    return "border-[#34d399]/60 bg-[#064e3b]/85 text-[#6ee7b7]";
  }
  switch (kind) {
    case "penetration":
      return "border-[#fb7185]/65 bg-[#4c0d1f]/90 text-[#fda4af]";
    case "grievous":
      return "border-[#34d399]/65 bg-[#0b3b2c]/90 text-[#a7f3d0]";
    case "defense":
      return "border-[#38bdf8]/60 bg-[#0c3554]/90 text-[#7dd3fc]";
    case "hp_shred":
      return "border-[#fbbf24]/65 bg-[#452708]/90 text-[#fde68a]";
    case "anti_shield":
      return "border-[#c084fc]/65 bg-[#33154d]/90 text-[#e9d5ff]";
    default:
      return "border-[#38bdf8]/50 bg-[#0e2d47]/85 text-[#7dd3fc]";
  }
}

export function counterTitleCls(kind: string, satisfied: boolean): string {
  if (satisfied) return "text-[#6ee7b7]";
  switch (kind) {
    case "penetration":
      return "text-[#ffe4e6]";
    case "grievous":
      return "text-[#d1fae5]";
    case "defense":
      return "text-[#e0f2fe]";
    case "hp_shred":
      return "text-[#fef3c7]";
    case "anti_shield":
      return "text-[#f3e8ff]";
    default:
      return "text-[#f1f5f9]";
  }
}

export function archHasAny(archKey: string, preds: string[]): boolean {
  const k = archKey.trim().toLowerCase();
  const tokens = k.split(/[_\-\s/]+/);
  return preds.some((p) => k === p || tokens.includes(p));
}

export function itemFitsArchetypeFrontend(
  id: number,
  archKey: string,
  meta: ItemMeta | null
): boolean {
  const base = normalizeItemId(id);
  const tags = meta?.tags ?? [];
  if (archHasAny(archKey, ["utility", "support", "enchanter"])) {
    return ENCHANTER_BASES.has(base);
  }
  if (archHasAny(archKey, ["ap", "mage"])) {
    return !ENCHANTER_BASES.has(base) && tags.includes("SpellDamage");
  }
  if (archHasAny(archKey, ["tank"])) {
    return (
      !ENCHANTER_BASES.has(base) &&
      !tags.includes("SpellDamage") &&
      !tags.includes("Damage") &&
      (tags.includes("Health") || tags.includes("Armor") || tags.includes("SpellBlock"))
    );
  }
  if (archHasAny(archKey, ["crit"])) {
    return tags.includes("CriticalStrike");
  }
  if (archHasAny(archKey, ["on_hit", "onhit"])) {
    return ON_HIT_BASES.has(base) || tags.includes("OnHit") || tags.includes("AttackSpeed");
  }
  if (archHasAny(archKey, ["lethality", "assassin"])) {
    return LETHALITY_BASES.has(base) || tags.includes("ArmorPenetration");
  }
  if (archHasAny(archKey, ["ad"])) {
    return tags.includes("Damage") || tags.includes("ArmorPenetration");
  }
  if (archHasAny(archKey, ["bruiser", "fighter"])) {
    return BRUISER_SPECIAL_BASES.has(base) || (tags.includes("Damage") && tags.includes("Health"));
  }
  return true;
}
