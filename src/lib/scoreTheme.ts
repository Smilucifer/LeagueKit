import type {
  AugmentCatalogItem,
  ConfidenceLevel,
  FunTagTone,
  GameflowPhase,
  MainTier,
} from "@/types/ipc";

export type AugmentMetaLike = Pick<AugmentCatalogItem, "name" | "level" | "levelZh" | "tooltip">;

/** Single source of truth for 101 five-tier Hextech augment/hero value badge colors. */
export function hexValueTierClass(tier: string | null | undefined): string {
  switch (tier) {
    case "夯":
      return "border-[#f5c97a]/55 bg-[#f5c97a]/18 text-[#fcd34d]";
    case "顶级":
      return "border-[#c084fc]/55 bg-[#a855f7]/18 text-[#e9d5ff]";
    case "人上人":
      return "border-[#34d399]/50 bg-[#34d399]/15 text-[#6ee7b7]";
    case "NPC":
      return "border-[#38bdf8]/45 bg-[#38bdf8]/14 text-[#7dd3fc]";
    case "拉完了":
      return "border-[#f43f5e]/45 bg-[#f43f5e]/14 text-[#fda4af]";
    default:
      return "border-white/15 bg-white/[0.06] text-[#cbd5e1]";
  }
}

export function hexRarityBadgeClass(level: string | null | undefined): string {
  if (level === "kPrismatic") return "border-[#d8b4fe]/50 bg-[#a855f7]/18 text-[#e9d5ff]";
  if (level === "kGold") return "border-[#f5c97a]/50 bg-[#f5c97a]/16 text-[#fcd34d]";
  return "border-[#94a3b8]/45 bg-[#64748b]/18 text-[#cbd5e1]";
}

export function formatGameflowPhase(phase: GameflowPhase | string | null | undefined): string {
  switch (phase) {
    case "Disconnected":
      return "未连接客户端";
    case "None":
      return "大厅空闲";
    case "Lobby":
      return "组队房间中";
    case "Matchmaking":
      return "正在匹配";
    case "ReadyCheck":
      return "等待接受对局";
    case "ChampSelect":
      return "选人中";
    case "InProgress":
      return "对局中";
    case "WaitingForStats":
      return "等待结算";
    case "EndOfGame":
      return "对局结束";
    case "Reconnect":
      return "等待重连";
    default:
      return phase || "未知状态";
  }
}

export function funTagChipClass(tone: FunTagTone): string {
  switch (tone) {
    case "highlight":
      return "border-[#f5c97a]/45 bg-[#f5c97a]/14 text-[#fcd34d]";
    case "style":
      return "border-[#38bdf8]/40 bg-[#38bdf8]/12 text-[#7dd3fc]";
    case "meme":
    default:
      return "border-[#c084fc]/40 bg-[#a855f7]/14 text-[#e9d5ff]";
  }
}

export function isKiwiQueue(queueId: number): boolean {
  return queueId === 2400 || queueId === 3270;
}

export function isSrRankedQueue(queueId: number): boolean {
  return queueId === 420 || queueId === 440;
}

export function augmentBorderClass(meta: AugmentMetaLike | null | undefined): string {
  if (!meta) return "border-white/20 bg-[#27272d]";
  if (meta.level === "kPrismatic") return "border-[#d8b4fe]/75 bg-[#581c87]/35";
  if (meta.level === "kGold") return "border-[#f5c97a]/70 bg-[#78350f]/35";
  return "border-[#94a3b8]/60 bg-[#334155]/35";
}

export function augmentTooltip(augId: number, meta: AugmentMetaLike | null | undefined): string {
  if (!meta) return "海克斯强化 #" + augId;
  return meta.name + " [" + meta.levelZh + "]\n" + (meta.tooltip || "");
}

export interface TierBadgeStyle {
  label: string;
  cls: string;
}

/** 5-tier score-driven main skill badge (OP.GG 0.0–10.0 calibrated scale, center 7.00). */
export function tierBadge(tier: MainTier, confidence?: ConfidenceLevel): TierBadgeStyle {
  const dashed = confidence === "low" ? " border-dashed" : "";
  switch (tier) {
    case "tierS":
      return {
        label: "S · 大腿",
        cls: "border-[#f5c97a]/50 bg-[#f5c97a]/15 text-[#fcd34d]" + dashed,
      };
    case "tierA":
      return {
        label: "A · 上等马",
        cls: "border-[#34d399]/45 bg-[#34d399]/14 text-[#6ee7b7]" + dashed,
      };
    case "tierB":
      return {
        label: "B · 中等马",
        cls: "border-[#38bdf8]/40 bg-[#38bdf8]/12 text-[#7dd3fc]" + dashed,
      };
    case "tierC":
      return {
        label: "C · 下等马",
        cls: "border-[#fb923c]/45 bg-[#fb923c]/14 text-[#fdba74]" + dashed,
      };
    case "tierD":
      return {
        label: "D · 混子",
        cls: "border-[#f43f5e]/45 bg-[#f43f5e]/14 text-[#fda4af]" + dashed,
      };
    default:
      return {
        label: "样本不足",
        cls: "border-white/15 bg-white/[0.05] text-white/65",
      };
  }
}

/** Color scale for 30-match aggregated scores (cutpoints: 7.50 / 7.25 / 6.75 / 6.50). */
export function aggregateScoreColor(score: number | null | undefined): string {
  if (score === null || score === undefined) return "text-white/50";
  if (score >= 7.5) return "text-[#f5c97a]";
  if (score >= 7.25) return "text-[#6ee7b7]";
  if (score >= 6.75) return "text-[#7dd3fc]";
  if (score >= 6.5) return "text-[#fdba74]";
  return "text-[#fb7185]";
}

/** Color scale for single-match OP.GG 10-point scores (cutpoints: 8.1 / 7.4 / 6.6 / 5.9). */
export function singleMatchScoreColor(score: number | null | undefined): string {
  if (score === null || score === undefined) return "text-white/45";
  if (score >= 8.1) return "text-[#f5c97a]";
  if (score >= 7.4) return "text-[#6ee7b7]";
  if (score >= 6.6) return "text-[#7dd3fc]";
  if (score >= 5.9) return "text-[#fdba74]";
  return "text-[#fb7185]";
}

export function formatSingleScore(score: number | null | undefined): string {
  if (score === null || score === undefined) return "—";
  return score.toFixed(1);
}

export function formatAggregateScore(score: number | null | undefined): string {
  if (score === null || score === undefined) return "—";
  return score.toFixed(2);
}
