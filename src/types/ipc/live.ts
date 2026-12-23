import type { GameflowPhase } from "./system";
import type { AggregatedPlayerEval, PlayerFunTag, QueueFilter } from "./matches";

export interface LiveRecentMatch {
  gameId: number;
  queueId: number;
  gameCreationMs: number;
  gameDurationSec: number;
  championId: number;
  win: boolean;
  isRemake: boolean;
  kills: number;
  deaths: number;
  assists: number;
  finalScore: number | null;
  isMvp: boolean;
  isSvp: boolean;
}

export interface PersonalChampionMemory {
  championId: number;
  games: number;
  wins: number;
  winRate: number;
  avgScore: number | null;
  status: "ace" | "trap" | "normal" | string;
}

export interface FamiliarEncounter {
  puuid: string;
  allyGames: number;
  allyWins: number;
  enemyGames: number;
  enemyWins: number;
  lastSeenMs: number;
}

export interface LivePlayerCard {
  teamId: number;
  cellId: number;
  puuid: string;
  gameName: string;
  tagLine: string;
  championId: number;
  assignedPosition: string;
  spell1Id: number;
  spell2Id: number;
  isSelf: boolean;
  isLoading: boolean;
  premadeGroup: number | null;
  cachedRankedTier: string | null;
  playerNote: string | null;
  recentWins: number;
  recentLosses: number;
  totalStored: number;
  evaluation: AggregatedPlayerEval | null;
  funTags: PlayerFunTag[];
  recentMatches: LiveRecentMatch[];
  familiar?: FamiliarEncounter | null;
}

export interface LiveGameSnapshot {
  phase: GameflowPhase;
  queueId: number | null;
  queueFilter: QueueFilter | string;
  modeLabel: string;
  myTeamId: number;
  localPuuid: string | null;
  localChampionId: number;
  offeredChampionIds?: number[];
  benchChampionIds: number[];
  myBans?: number[];
  theirBans?: number[];
  blueTeam: LivePlayerCard[];
  redTeam: LivePlayerCard[];
  personalChampionStats?: Record<string, PersonalChampionMemory>;
  loadingPlayers: boolean;
  updatedAtMs: number;
}

export interface LiveClientPlayerState {
  riotId: string;
  gameName: string;
  tagLine: string;
  championName: string;
  team: string;
  level: number;
  isDead: boolean;
  respawnTimer: number;
  kills: number;
  deaths: number;
  assists: number;
  creepScore: number;
  itemIds: number[];
}

export interface NextItemGoal {
  itemId: number;
  itemName: string;
  iconUrl: string;
  totalCost: number;
  goldDeficit: number;
}

export type KiwiArchetype = "tank" | "bruiser" | "assassin" | "pokeMage" | "marksman" | "enchanter";
export type DamageProfile = "ap" | "ad" | "hybrid" | "tank";

export interface LiveTeamTactics {
  allySummary: string;
  enemySummary: string;
  enemyDamageHint: string;
  selfArchetype: KiwiArchetype;
  selfDamageProfile: DamageProfile;
  selfArchetypeLabel: string;
  enemyTanks: number;
  enemyBruisers: number;
  enemySquishies: number;
  enemyPoke: number;
  enemyEnchanters: number;
  enemyApCount: number;
  enemyAdCount: number;
  enemyStackedArmor: number;
  enemyStackedMr: number;
  allyFrontlineCount: number;
  enemySustainCount?: number;
  enemyHpStackers?: number;
  enemyShieldCount?: number;
  enemyCritCount?: number;
  enemyCcCount?: number;
  enemyArmorNames?: string[];
  enemyMrNames?: string[];
  enemySustainNames?: string[];
  enemyShieldNames?: string[];
  enemyCritNames?: string[];
  threatTags?: string[];
}

export interface BuildAdvisory {
  id: string;
  kind:
    | "destiny_weapon"
    | "special"
    | "augment_synergy"
    | "penetration"
    | "hp_shred"
    | "grievous"
    | "anti_shield"
    | "defense"
    | string;
  title: string;
  detail: string;
  itemIds: number[];
  priorityBeforeCore: boolean;
  satisfied: boolean;
  urgency?: "high" | "medium" | "info" | string;
  triggerSource?: "augment" | "death_audit" | "enemy_items" | string;
}

export interface LiveChampionStats {
  currentHealth: number;
  maxHealth: number;
  critChance: number;
  abilityHaste: number;
  armorPenPercent: number;
  bonusArmorPenPercent: number;
  physicalLethality: number;
  magicPenFlat: number;
  magicPenPercent: number;
}

export interface LiveEconomyHint {
  kind: "reset_buy" | "bounty_hold" | string;
  hpPct: number;
  killStreak: number;
  headline: string;
  detail: string;
}

export interface LiveStatWarning {
  severity: "danger" | "warn" | "info" | string;
  title: string;
  detail: string;
}

export interface LiveClientSnapshot {
  connected: boolean;
  gameTime: number;
  gameMode: string;
  activeRiotId: string;
  activeChampionName: string;
  activeChampionId: number;
  activeLevel: number;
  currentGold: number;
  isDead: boolean;
  respawnTimer: number;
  ownedItemIds: number[];
  nextItemGoal: NextItemGoal | null;
  activeArchetypeKey?: string | null;
  archetypeSwitchNotice?: string | null;
  tactics: LiveTeamTactics | null;
  buildAdvisories: BuildAdvisory[];
  pickedAugments: number[];
  currentRound: number;
  deathAuditCount?: number;
  lastDeathAuditTime?: number;
  liveStats?: LiveChampionStats;
  killStreak?: number;
  economyHint?: LiveEconomyHint | null;
  statWarnings?: LiveStatWarning[];
  players: LiveClientPlayerState[];
  updatedAtMs: number;
}

export interface OcrAugmentSlot {
  slotIndex: number;
  rawText: string;
  matched: boolean;
  matchConfidence: number;
  augmentId: number | null;
  name: string | null;
  level: string | null;
  levelZh: string | null;
  iconUrl: string | null;
  tooltip: string | null;
  globalValueTier: string | null;
  globalWinRate: number | null;
  globalPickRate: number | null;
  heroRank: number | null;
  heroGrade: string | null;
  heroPickRate: number | null;
  verdict: "strong" | "good" | "conflict" | "late_trap" | "neutral" | string;
  verdictLabel: string;
  isBestPick: boolean;
  stageWinRate: number | null;
  stagePickRate: number | null;
  stageTier: string | null;
  stageSampleCount: number;
  stageScope?: "hero_stage" | "hero_all" | "global_stage" | null;
  synergyReason: string;
  specialBuildHint: string | null;
  equivalentGold?: number;
  baseGoldValue?: number;
  bonusGoldValue?: number;
  bonusGoldNote?: string | null;
  comboPartnerName?: string | null;
  comboWinRate?: number | null;
  comboSampleCount?: number;
  personalGames?: number;
  personalWinRate?: number | null;
}

export interface OcrAugmentResultEvent {
  timestampMs: number;
  elapsedMs: number;
  source: string;
  windowFound: boolean;
  heroChampionId: number;
  currentRound: number;
  bigDataMatches: number;
  enemySummary: string | null;
  selfArchetypeLabel: string | null;
  error: string | null;
  cardCount?: number;
  slots: OcrAugmentSlot[];
}
