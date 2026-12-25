export interface AnnualReportStatus {
  puuid: string;
  year: number;
  localGames: number;
  upgradedGames: number;
  lastSyncMs: number | null;
  lastDeepSyncMs: number | null;
  deepSyncCooldownRemainingSec: number;
  todayDeepSyncUsed: number;
  dailyDeepSyncLimit: number;
  canDeepSyncToday: boolean;
  quotaUnlimited?: boolean;
}

export interface AnnualSyncProgressEvent {
  puuid: string;
  year: number;
  stage: string;
  pagesFetched: number;
  syncedNewOrUpgraded: number;
  inYearCount: number;
  earliestDate: string | null;
  pct: number;
  done: boolean;
  notice: string | null;
}

export interface AnnualSyncMeta {
  mode: "deep" | "incremental" | "cache_only" | "quota_limited" | "cancelled" | "offline" | string;
  syncedCount: number;
  quotaLimited: boolean;
  quotaUnlimited?: boolean;
  cancelled: boolean;
  hitMatchCap: boolean;
  notice: string | null;
  todayDeepSyncUsed: number;
  dailyDeepSyncLimit: number;
}

export interface AnnualChampBrief {
  id: number;
  key: string;
  name: string;
  iconUrl: string;
  splashUrl: string;
}

export interface AnnualAugmentItem {
  id: number;
  name: string;
  level: string;
  iconUrl: string;
  games: number;
  winRate: number;
}

export interface AnnualMonthlyPoint {
  month: number;
  games: number;
  wins: number;
  winRate: number;
  avgScore: number | null;
}

export interface AnnualOverview {
  games: number;
  wins: number;
  winRate: number;
  totalHours: number;
  kda: number;
  penta: number;
  quadra: number;
  triple: number;
  double: number;
  maxWinStreak: number;
  dateRange: string;
  avgScore: number | null;
  avgKp: number | null;
  lowSample: boolean;
}

export interface AnnualRhythmSection {
  sessionCount: number;
  endOnWinPct: number;
  stubbornWinSessions: number;
  busiestDay: string;
  busiestGames: number;
  busiestHours: number;
  monthly: AnnualMonthlyPoint[];
}

export interface AnnualMmrSection {
  estMmr: number | null;
  tierLabel: string;
  tierStepIndex: number;
  rankedPoolSize: number;
  poolPercentile: number | null;
  bestFormMonth: number | null;
  bestFormScore: number | null;
}

export interface LatestWinBrief {
  timeStr: string;
  champName: string;
  kda: string;
}

export interface AnnualScheduleSection {
  hourly: number[];
  peakHour: number;
  peakHourGames: number;
  lateNightGames: number;
  bestWeekday: string;
  bestWeekdayWr: number;
  latestWin: LatestWinBrief | null;
  deadHours: number;
  deadMovies: number;
}

export interface ContrastChampCard {
  champ: AnnualChampBrief;
  games: number;
  wins: number;
  winRate: number;
  avgKda: number;
  avgScore: number | null;
  bestKda: string;
  bestDate: string;
  bestScore: number | null;
  topAugments: AnnualAugmentItem[];
}

export interface AnnualChampContrastSection {
  top: ContrastChampCard | null;
  carry: ContrastChampCard | null;
  trap: ContrastChampCard | null;
  headlineKicker: string;
  sameAsCarry: boolean;
  minSampleThreshold: number;
}

export interface AnnualAugmentsSection {
  favorite: AnnualAugmentItem | null;
  prismaticPct: number;
  goldPct: number;
  silverPct: number;
  best: AnnualAugmentItem[];
  worst: AnnualAugmentItem[];
  minSampleThreshold: number;
}

export interface AnnualItemUsage {
  id: number;
  name: string;
  iconUrl: string;
  games: number;
  winRate: number;
}

export interface AnnualPlaystyleSpotlight {
  mode: "dmg" | "hs" | "tank" | string;
  accent: "gold" | "emerald" | "sky" | string;
  games: number;
  sampleGames: number;
  winRate: number;
  titleSuffix: string;
  metricLabel: string;
  compareBadge: string | null;
}

export interface AnnualRoleStat {
  role: string;
  games: number;
  sharePct: number;
  winRate: number;
  avgScore: number;
  avgKp: number;
  primaryMetricText: string;
  topChamps: string[];
  tag: string | null;
  tagTone: "emerald" | "gold" | "rose" | string | null;
}

export interface AnnualPlaystyleSection {
  personaTitle: string;
  personaSubtitle: string;
  dmgTopGames: number;
  dmgTopWr: number;
  relDmgPct: number;
  relTankPct: number;
  relDeathPct: number;
  spotlight: AnnualPlaystyleSpotlight;
  roles: AnnualRoleStat[];
  topItems: AnnualItemUsage[];
}

export interface QuirkDossierEntry {
  badge: string;
  tone: "red" | "gold" | "emerald" | string;
  statText: string;
  copy: string;
}

export interface AnnualQuirksSection {
  stamp: string;
  headline: string;
  entries: QuirkDossierEntry[];
}

export interface SingleMatchRecord {
  value: number;
  displayValue: string;
  champName: string;
  date: string;
}

export interface BestMatchHighlight {
  champ: AnnualChampBrief;
  kda: string;
  date: string;
  score: number;
  win: boolean;
}

export interface AnnualHighlightsSection {
  bestGame: BestMatchHighlight | null;
  maxKills: SingleMatchRecord | null;
  maxDmg: SingleMatchRecord | null;
  maxTank: SingleMatchRecord | null;
  maxAssists: SingleMatchRecord | null;
  maxAllyHs: SingleMatchRecord | null;
  maxTurret: SingleMatchRecord | null;
}

export interface AnnualClutchSection {
  upgradedGames: number;
  totalGames: number;
  maxCrit: SingleMatchRecord | null;
  longestLifeSec: number;
  longestLifeChamp: string;
  longestLifeDate: string;
  survivedSingleDigitHp: number;
  survivedThreeImmobilizes: number;
  maxThreeImmobilizesInGame: number;
  outnumberedKills: number;
  maxOutnumberedInGame: number;
  multikillsAfterFlash: number;
}

export interface AnnualMechanicsSection {
  upgradedGames: number;
  snowballsHit: number;
  snowballGames: number;
  avgSnowballsPerGame: number;
  skillshotsDodged: number;
  flawlessAces: number;
  soloKills: number;
  totalCcMin: number;
  qCasts: number;
  wCasts: number;
  eCasts: number;
  rCasts: number;
  flashKey: string;
  flashKeyGames: number;
}

export interface SquadPersonStat {
  name: string;
  games: number;
  winRate: number;
}

export interface TopDuoCard {
  name: string;
  games: number;
  winRate: number;
  favChamp: AnnualChampBrief | null;
}

export interface FearedEnemyChamp {
  champ: AnnualChampBrief;
  games: number;
  winRate: number;
}

export interface AnnualSocialSection {
  partyPct: number;
  duo1: TopDuoCard | null;
  duo2: SquadPersonStat | null;
  luckyStranger: SquadPersonStat | null;
  nemesis: SquadPersonStat | null;
  fearedChamps: FearedEnemyChamp[];
}

export interface AnnualReportPayload {
  year: number;
  puuid: string;
  gameName: string;
  tagLine: string;
  coverChamp: AnnualChampBrief | null;
  syncMeta: AnnualSyncMeta;
  overview: AnnualOverview;
  rhythm: AnnualRhythmSection;
  mmr: AnnualMmrSection;
  schedule: AnnualScheduleSection;
  champs: AnnualChampContrastSection;
  augments: AnnualAugmentsSection;
  playstyle: AnnualPlaystyleSection;
  quirks: AnnualQuirksSection;
  highlights: AnnualHighlightsSection;
  clutch: AnnualClutchSection;
  mechanics: AnnualMechanicsSection;
  social: AnnualSocialSection;
}
