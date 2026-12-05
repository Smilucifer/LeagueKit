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
  source: "wegame-process" | "lockfile" | "none";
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
  win32Error: number;
  recommendedRole: string | null;
  conflictHint: string | null;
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
}
