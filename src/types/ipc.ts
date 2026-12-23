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
  rawInputActive?: boolean;
  selfElevated?: boolean;
  riotElevated?: boolean;
}

export interface OcrEngineStatus {
  engine: string;
  paddleReady: boolean;
  downloading: boolean;
  modelPath: string;
  iconTemplatesCount: number;
  lastError: string | null;
}

export interface UpdateCheckResult {
  currentVersion: string;
  latestVersion: string;
  updateAvailable: boolean;
  releaseTag: string;
  releaseName: string;
  releaseNotes: string;
  publishedAt: string | null;
  htmlUrl: string;
  setupAssetName: string | null;
  setupDownloadUrl: string | null;
  setupSizeBytes: number;
  expectedSha256: string | null;
  isInstalledMode: boolean;
  error: string | null;
}

export interface UpdateProgressEvent {
  stage: "checking" | "downloading" | "verifying" | "installing" | "error" | string;
  downloadedBytes: number;
  totalBytes: number;
  percent: number;
  message: string;
}

export interface ChangelogEntry {
  version: string;
  date: string;
  highlights: string[];
}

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

export interface OverlayCursorEvent {
  inside: boolean;
  nx: number;
  ny: number;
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

export interface TacticalRuleGroupMeta {
  id: string;
  category: string;
  title: string;
  detail: string;
  gateBadge: string;
  ruleCount: number;
}

export interface SpecialBuildRule {
  id: string;
  enabled: boolean;
  title: string;
  augmentKeywords: string[];
  tooltipAllKeywords: string[];
  recommendedItemIds: number[];
  advice: string;
  priorityBeforeCore: boolean;
}

export interface OverlayLayoutConfig {
  layoutSchemaVersion?: number;
  opacity: number;
  ocrHotkey: string;
  toggleSideHotkey: string;
  autoDetectAugments: boolean;
  draftRatingSource?: "highElo" | "hex101" | string;
  buildDock?: "right" | "left" | string;
  disabledTacticalRuleGroups?: string[];
  specialBuildRules: SpecialBuildRule[];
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
export type MainTier = "insufficientSample" | "tierS" | "tierA" | "tierB" | "tierC" | "tierD";
export type ConfidenceLevel = "insufficient" | "low" | "normal" | "high";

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
  confidenceHalfWidth: number | null;
  tierLabel: string | null;
  validKiwiGames: number;
  totalCoplayers: number;
  rankedAnchors: number;
  coveragePct: number;
  pendingLookups: number;
  reason: string;
  lobbyBaselineScore?: number | null;
  performanceDelta?: number;
  soloAnchors?: number;
  prevSeasonAnchors?: number;
  partyGamePct?: number;
  confidenceLevel?: "high" | "medium" | "low" | "insufficient" | string;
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
