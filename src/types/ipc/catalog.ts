export type BalanceDirection = "buff" | "nerf" | "adjust";

export interface PatchChangeLine {
  scope: string;
  text: string;
  direction: BalanceDirection;
}

export interface EntityPatchNote {
  name: string;
  direction: BalanceDirection;
  changes: PatchChangeLine[];
}

export interface PatchNotesSnapshot {
  patchVersion: string;
  patchTitle: string;
  publishedAt: string;
  sourceUrl: string;
  fetchedAtMs: number;
  champions: Record<string, EntityPatchNote>;
  augments: Record<string, EntityPatchNote>;
}


export interface ChampionMeta {
  id: number;
  key: string;
  name: string;
  title: string;
  tags: string[];
  iconUrl: string;
  attackRating?: number;
  magicRating?: number;
}

export interface ItemMeta {
  id: number;
  name: string;
  goldTotal: number;
  tags: string[];
  iconUrl: string;
}

export interface DDragonCatalog {
  version: string;
  champions: Record<string, ChampionMeta>;
  items: Record<string, ItemMeta>;
}


export interface AugmentCatalogItem {
  id: number;
  name: string;
  nameEn: string;
  level: string;
  levelZh: string;
  tooltip: string;
  iconUrl: string;
  smallIconUrl: string;
}

export interface HexAugmentRankRow {
  augmentId: number;
  name: string;
  level: string;
  levelZh: string;
  tooltip: string;
  iconUrl: string;
  valueTier: "夯" | "顶级" | "人上人" | "NPC" | "拉完了" | string;
  winRate: number;
  avgValueDelta: number;
  pickRate: number;
  winRank: number;
  pickRank: number;
  bestHeroIds: number[];
  coveredHeroCount: number;
}

export interface HexSynergyPartner {
  championId: number;
  pickRate: number;
  winRate: number;
  rank: number;
}

export interface HexHeroRankRow {
  championId: number;
  rank: number;
  rankChange: string;
  tierLabel: string;
  grade?: string;
  winRate: number;
  pickRate: number;
  partners: HexSynergyPartner[];
}

export interface PersonalAugmentStatRow {
  augmentId: number;
  name: string;
  level: string;
  levelZh: string;
  iconUrl: string;
  games: number;
  wins: number;
  losses: number;
  winRate: number;
}

export interface PersonalAugmentAudit {
  puuid: string;
  scannedGames: number;
  minGames: number;
  qualifiedCount: number;
  topBest: PersonalAugmentStatRow[];
  topTraps: PersonalAugmentStatRow[];
  allQualified: PersonalAugmentStatRow[];
}

export interface HexDataSnapshot {
  dtstatdate: string;
  fetchedAtMs: number;
  catalog: Record<string, AugmentCatalogItem>;
  augments: HexAugmentRankRow[];
  heroes: HexHeroRankRow[];
  highEloHeroes?: HexHeroRankRow[];
  highEloVersion?: string | null;
  notice: string | null;
}

export interface PlayerTab {
  puuid: string;
  gameName: string;
  tagLine: string;
  summonerLevel: number;
  profileIconId: number;
  isSelf: boolean;
}

export interface HexHeroAugmentPick {
  augmentId: number;
  rank: number;
  level: string;
  tier: string;
  pickRate: number;
  grade: string;
}

export interface HexBuildItemRow {
  itemIds: number[];
  pickRate: number | null;
  winRate: number | null;
}

export interface HexSkillPlan {
  qwe: string[];
  seq: string[];
  pickRate: number | null;
  winRate: number | null;
}

export interface HeroKiwiGuideSummary {
  skillMainLabel: string;
  skillOrder: string[];
  sourceLabel: string;
  isCurated: boolean;
  skillReason?: string | null;
  playTip?: string | null;
  avoidTip?: string | null;
  ludenFiltered: boolean;
  dataVersion?: string | null;
}

export interface HexAugmentCombo {
  augmentIds: [number, number];
  sampleCount: number;
  pickRate: number;
  winRate: number;
}

export interface HexSummonerPair {
  spellIds: [number, number];
  sampleCount: number;
  pickRate: number;
  winRate: number;
}

export interface HexBuildArchetype {
  key: string;
  label: string;
  pickRate: number;
  winRate: number;
  core: HexBuildItemRow[];
}

export interface HexHeroBuildDetail {
  championId: number;
  dtstatdate: string;
  fetchedAtMs: number;
  augments: HexHeroAugmentPick[];
  starter: HexBuildItemRow[];
  boots: HexBuildItemRow[];
  core: HexBuildItemRow[];
  firstItems: HexBuildItemRow[];
  situational: HexBuildItemRow[];
  skills: HexSkillPlan[];
  partners: HexSynergyPartner[];
  guide?: HeroKiwiGuideSummary | null;
  augmentCombos?: HexAugmentCombo[];
  summoners?: HexSummonerPair[];
  buildArchetypes?: HexBuildArchetype[];
  notice: string | null;
}

