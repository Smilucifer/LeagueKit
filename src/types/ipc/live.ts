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
  blueTeam: LivePlayerCard[];
  redTeam: LivePlayerCard[];
  personalChampionStats?: Record<string, PersonalChampionMemory>;
  loadingPlayers: boolean;
  updatedAtMs: number;
}

export interface NextItemGoal {
  itemId: number;
  itemName: string;
  iconUrl: string;
  totalCost: number;
  goldDeficit: number;
}

export interface LiveTeamTactics {
  allySummary: string;
  enemySummary: string;
  enemyDamageHint: string;
  selfArchetypeLabel: string;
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

export interface LiveAugmentStatus {
  liveSequence: number;
  canCorrectAugments: boolean;
  hasPending: boolean;
  pendingAugmentCount: number | null;
}

export interface LiveClientSnapshot {
  liveSequence?: number;
  canCorrectAugments?: boolean;
  connected: boolean;
  gameTime: number;
  activeChampionId: number;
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
  pendingTransmutes?: number[];
  pendingGrants?: { sourceId: number; remaining: number | null }[];
  pendingAugmentCount?: number | null;
  augmentRevision?: number;
  currentRound: number;
  deathAuditCount?: number;
  economyHint?: LiveEconomyHint | null;
  statWarnings?: LiveStatWarning[];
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
