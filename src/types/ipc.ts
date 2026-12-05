export type SurfaceName =
  | "main"
  | "overlay-draft"
  | "overlay-augments"
  | "overlay-build"
  | "overlay-players"
  | "overlay-death";

export type GameflowPhase =
  | "Disconnected"
  | "None"
  | "Lobby"
  | "Matchmaking"
  | "ReadyCheck"
  | "ChampSelect"
  | "InProgress"
  | "WaitingForStats"
  | "EndOfGame"
  | "Unknown";

export interface SummonerBrief {
  puuid: string;
  gameName: string;
  tagLine: string;
  summonerLevel: number;
  profileIconId: number;
}

export interface ConnectionSnapshot {
  connected: boolean;
  source: "wegame-process" | "lockfile" | "ux-log" | "none";
  transport: "websocket" | "http-poll" | "none";
  port: number | null;
  phase: GameflowPhase;
  queueId: number | null;
  sgpReady: boolean;
  sgpRegion: string | null;
  summoner: SummonerBrief | null;
  lastError: string | null;
  updatedAtMs: number;
}

export interface HotkeyProbeItem {
  id: string;
  label: string;
  keyCombo: string;
  free: boolean;
  ownedBySelf: boolean;
  win32Error: number;
  recommendedRole: string | null;
  conflictHint: string | null;
}

export interface HotkeyBindStatus {
  ocrCombo: string;
  ocrBound: boolean;
  ocrError: number;
  sideCombo: string;
  sideBound: boolean;
  sideError: number;
}

export interface WindowModeCheck {
  found: boolean;
  configPath: string | null;
  windowMode: number | null;
  modeLabel: string;
  overlayCompatible: boolean;
  advisory: string;
}

export interface OverlayBox {
  x: number;
  y: number;
  w: number;
  h: number;
  enabled: boolean;
}

export interface OverlayLayoutConfig {
  opacity: number;
  ocrHotkey: string;
  toggleSideHotkey: string;
  augments: OverlayBox;
  death: OverlayBox;
  build: OverlayBox;
  players: OverlayBox;
  draft: OverlayBox;
}

export interface OverlayStateEvent {
  previewActive: boolean;
  previewRemainingSec: number;
  visibleSurfaces: SurfaceName[];
  phase: GameflowPhase;
  gameWindowFound: boolean;
  sideOverlaysVisible: boolean;
  augmentsActive: boolean;
}

export interface OcrTriggerEvent {
  timestampMs: number;
  phase: GameflowPhase;
  preview: boolean;
}

export type QueueFilter = "kiwi" | "ranked" | "aram";
export type DataSourceKind = "sgpFull" | "lcuDetailFallback";
export type MainTier = "insufficientSample" | "topHorse" | "midHorse" | "lowHorse";

export interface ChampionMeta {
  id: number;
  key: string;
  name: string;
  title: string;
  tags: string[];
  iconUrl: string;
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

export interface SingleMatchScore {
  performanceScore: number;
  finalScore: number;
  coreOutputScore: number;
  killParticipation: number;
  turretShare: number;
  goldUtilization: number;
  dominantRole: string;
  lcuShieldDegraded: boolean;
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
  shrunkWinRate: number | null;
  mainTier: MainTier;
  winContrastSuffix: string | null;
  isHunzi: boolean;
  lowConfidence: boolean;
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
  solo: QueueRankBrief | null;
  flex: QueueRankBrief | null;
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
}

export interface HaidouMmrEstimate {
  available: boolean;
  estimatedScore: number | null;
  confidenceHalfWidth: number | null;
  tierLabel: string | null;
  validKiwiGames: number;
  totalCoplayers: number;
  rankedAnchors: number;
  coveragePct: number;
  pendingLookups: number;
  reason: string;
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
  winRate: number;
  pickRate: number;
  partners: HexSynergyPartner[];
}

export interface HexDataSnapshot {
  dtstatdate: string;
  fetchedAtMs: number;
  catalog: Record<string, AugmentCatalogItem>;
  augments: HexAugmentRankRow[];
  heroes: HexHeroRankRow[];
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
