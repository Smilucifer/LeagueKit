export type QueueFilter = "kiwi" | "ranked" | "aram";
export type DataSourceKind = "sgpFull" | "lcuDetailFallback";
export type MainTier = "insufficientSample" | "tierS" | "tierA" | "tierB" | "tierC" | "tierD";
export type ConfidenceLevel = "insufficient" | "low" | "normal" | "high";


export interface SingleMatchScore {
  performanceScore: number;
  finalScore: number;
  killParticipation: number;
  dominantRole: string;
  matchGrade: string;
  isMvp: boolean;
  isSvp: boolean;
  win: boolean;
}

export interface FlashAudit {
  flashGames: number;
  flashOnD: number;
  flashOnF: number;
  suspicious: boolean;
}

export interface AggregatedPlayerEval {
  sampleCount: number;
  shrunkScore: number | null;
  rawWeightedScore: number | null;
  scoreCiHalf: number | null;
  mainTier: MainTier;
  confidence: ConfidenceLevel;
  winContrastSuffix: string | null;
  momentumTag: string | null;
  partyRoleTag: string | null;
  isHunzi: boolean;
  hunziReason: string | null;
  lcuDegradedGames: number;
  flashAudit: FlashAudit;
}

export interface ScoredParticipant {
  puuid: string;
  gameName: string;
  tagLine: string;
  championId: number;
  teamId: number;
  win: boolean;
  kills: number;
  deaths: number;
  assists: number;
  champLevel: number;
  damageToChampions: number;
  damageTaken: number;
  damageSelfMitigated: number;
  damageToTurrets: number;
  timeCcingOthers: number;
  enemyChampionImmobilizations: number | null;
  healsOnTeammates: number | null;
  shieldedOnTeammates: number | null;
  goldEarned: number;
  goldSpent: number;
  totalTimeSpentDeadSec: number;
  cs: number;
  visionScore: number;
  damageToObjectives: number;
  teamPosition: string;
  pentaKills: number;
  quadraKills: number;
  firstBloodKill: boolean;
  doubleKills: number;
  tripleKills: number;
  totalHeal: number;
  magicDamageToChampions: number;
  physicalDamageToChampions: number;
  trueDamageToChampions: number;
  soloKills: number;
  knockEnemyIntoTeamAndKill: number;
  killsNearEnemyTurret: number;
  killsUnderOwnTurret: number;
  spell1Id: number;
  spell2Id: number;
  items: number[];
  augments: number[];
  score: SingleMatchScore | null;
}

export interface QueueRankBrief {
  tier: string;
  tierZh: string;
  division: string;
  lp: number;
  wins: number;
  losses: number;
}

export interface PlayerRankedSummary {
  expiresAtMs: number;
  solo: QueueRankBrief | null;
  flex: QueueRankBrief | null;
}

export interface MatchInsightItem {
  tone: "danger" | "warn" | "info" | "positive" | string;
  text: string;
}

export interface WeaknessBucket {
  label: string;
  games: number;
  wins: number;
  winRate: number;
  isWeak: boolean;
  isStrong: boolean;
}

export interface WeaknessProfile {
  sampleGames: number;
  durationBuckets: WeaknessBucket[];
  enemyCompBuckets: WeaknessBucket[];
}

export interface SoloVsPartyBucket {
  label: string;
  games: number;
  wins: number;
  winRate: number;
  avgScore: number | null;
}

export interface RolePairChemistry {
  myRole: string;
  mateRole: string;
  games: number;
  wins: number;
  winRate: number;
  tag: string;
  tone: "positive" | "teal" | "danger" | "muted" | string;
}

export interface ChampPairStat {
  myChampionId: number;
  mateChampionId: number;
  games: number;
  wins: number;
}

export interface DuoPartnerChemistry {
  puuid: string;
  gameName: string;
  tagLine: string;
  games: number;
  wins: number;
  losses: number;
  winRate: number;
  myAvgScore: number | null;
  mateAvgScore: number | null;
  verdict: string;
  rolePairs: RolePairChemistry[];
  champPairs: ChampPairStat[];
}

export interface DuoChemistryReport {
  puuid: string;
  queueFilter: string;
  scannedGames: number;
  solo: SoloVsPartyBucket;
  duo: SoloVsPartyBucket;
  trioPlus: SoloVsPartyBucket;
  bestFormula: string | null;
  partners: DuoPartnerChemistry[];
}

export interface ScoredMatchItem {
  gameId: number;
  platformMatchId: string;
  queueId: number;
  gameCreationMs: number;
  gameDurationSec: number;
  gameMode: string;
  isRemake: boolean;
  dataSource: DataSourceKind;
  me: ScoredParticipant;
  participants: ScoredParticipant[];
  insights?: MatchInsightItem[];
}

export interface HaidouMmrEstimate {
  available: boolean;
  estimatedScore: number | null;
  tierLabel: string | null;
  tierStepIndex: number | null;
  validKiwiGames: number;
  coveredGames: number;
  totalOpponents: number;
  rankedAnchors: number;
  coveragePct: number;
  pendingLookups: number;
  reason: string;
  soloAnchors: number;
  flexAnchors: number;
  prevSeasonAnchors: number;
  partyGamePct: number;
  sampleQuality: "high" | "medium" | "low" | "insufficient" | "";
  lowerQuartile: number | null;
  upperQuartile: number | null;
  oldestRankMs: number | null;
  newestRankMs: number | null;
}

export interface ChampionUsageStat {
  championId: number;
  games: number;
  wins: number;
  losses: number;
  avgKills: number;
  avgDeaths: number;
  avgAssists: number;
  avgScore: number | null;
}

export interface RecentTeammateStat {
  puuid: string;
  gameName: string;
  tagLine: string;
  games: number;
  wins: number;
  losses: number;
}

export interface RecentProfileStats {
  sampleGames: number;
  wins: number;
  losses: number;
  avgKills: number;
  avgDeaths: number;
  avgAssists: number;
  kdaRatio: number;
  avgKpPct: number;
  avgDmgSharePct: number;
  avgTankSharePct: number;
  avgGoldSharePct: number;
  avgCsPerMin: number;
  avgVisionPerMin: number;
  blueWins: number;
  blueLosses: number;
  redWins: number;
  redLosses: number;
  topChampions: ChampionUsageStat[];
  recentTeammates: RecentTeammateStat[];
  funTags: PlayerFunTag[];
  weaknessProfile?: WeaknessProfile | null;
}

export type FunTagTone = "highlight" | "style" | "meme";

export interface PlayerFunTag {
  id: string;
  label: string;
  tone: FunTagTone;
  detail: string;
}

export interface PlayerMatchOverview {
  puuid: string;
  queueFilter: QueueFilter;
  channelUsed: "sgp" | "lcu-fallback" | "sqlite-cache";
  channelNotice: string | null;
  syncedNewMatches: number;
  totalStoredInQueue: number;
  canLoadMore: boolean;
  recentWins: number;
  recentLosses: number;
  profileStats: RecentProfileStats;
  evaluation: AggregatedPlayerEval;
  rankedSummary: PlayerRankedSummary | null;
  haidouMmr: HaidouMmrEstimate | null;
  playerNote: string | null;
  matches: ScoredMatchItem[];
}

export interface RanksReadyEvent {
  puuid: string;
  shared: boolean;
}

/** Players from the old and new KIWI rosters of one committed batch. */
export type LobbyInvalidatedEvent = string[];

export interface MatchesAutoSyncedEvent {
  puuid: string;
  queueFilter: QueueFilter | "all";
  syncedNewMatches: number;
  channelUsed: "sgp" | "lcu-fallback" | "sqlite-cache";
  timestampMs: number;
}

export interface TimelineFrameSummary {
  timestampMs: number;
  blueGold: number;
  redGold: number;
  goldDiff: number;
}

export interface TimelineEventItem {
  timestampMs: number;
  eventType: string;
  killerId: number;
  victimId: number;
  assistingIds: number[];
  detail: string;
}

export interface SkillLevelEvent {
  skillSlot: number;
  levelUpType: string;
  timestampMs: number;
}

export interface ItemBuyGroup {
  timestampMs: number;
  itemIds: number[];
}

export interface ParticipantBuildTimeline {
  participantId: number;
  skillOrder: SkillLevelEvent[];
  itemGroups: ItemBuyGroup[];
}

export interface MatchTimelinePayload {
  gameId: number;
  source: string;
  frames: TimelineFrameSummary[];
  events: TimelineEventItem[];
  builds: ParticipantBuildTimeline[];
}

