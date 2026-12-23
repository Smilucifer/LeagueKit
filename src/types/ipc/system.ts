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

