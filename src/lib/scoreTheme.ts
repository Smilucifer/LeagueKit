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
      return "border-[#d8b46a]/65 bg-[#d8b46a]/20 text-[#f0d9a0]";
    case "顶级":
      return "border-[#c084fc]/60 bg-[#c084fc]/18 text-[#e9d5ff]";
    case "人上人":
      return "border-[#52e0a8]/55 bg-[#52e0a8]/14 text-[#52e0a8]";
    case "NPC":
      return "border-[#7aa2f7]/50 bg-[#7aa2f7]/15 text-[#93c5fd]";
    case "拉完了":
      return "border-[#d9778a]/55 bg-[#d9778a]/16 text-[#fda4af]";
    default:
      return "border-[#9a7b42]/40 bg-[#a99e8e]/12 text-[#a99e8e]";
  }
}

export function hexRarityBadgeClass(level: string | null | undefined): string {
  if (level === "kPrismatic") return "border-[#c084fc]/60 bg-[#1e132b] text-[#e9d5ff]";
  if (level === "kGold") return "border-[#d8b46a]/60 bg-[#241b0b] text-[#f0d9a0]";
  return "border-[#a99e8e]/50 bg-[#191613] text-[#f5efe6]";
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
      return "border-[#d8b46a]/50 bg-[#d8b46a]/15 text-[#f0d9a0]";
    case "style":
      return "border-[#9a7b42]/45 bg-[#191613] text-[#f5efe6]";
    case "meme":
    default:
      return "border-[#c084fc]/45 bg-[#c084fc]/15 text-[#e9d5ff]";
  }
}

export function isKiwiQueue(queueId: number): boolean {
  return queueId === 2400 || queueId === 3270;
}

export function isSrRankedQueue(queueId: number): boolean {
  return queueId === 420 || queueId === 440;
}

export function augmentBorderClass(meta: AugmentMetaLike | null | undefined): string {
  if (!meta) return "border-[#9a7b42]/30 bg-[#191613]";
  if (meta.level === "kPrismatic") return "border-[#c084fc] bg-[#1e132b]";
  if (meta.level === "kGold") return "border-[#d8b46a] bg-[#241b0b]";
  return "border-[#a99e8e]/65 bg-[#191613]";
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
        cls: "border-[#d8b46a]/70 bg-[#d8b46a]/18 text-[#f0d9a0]" + dashed,
      };
    case "tierA":
      return {
        label: "A · 上等马",
        cls: "border-[#52e0a8]/55 bg-[#52e0a8]/14 text-[#52e0a8]" + dashed,
      };
    case "tierB":
      return {
        label: "B · 中等马",
        cls: "border-[#7aa2f7]/55 bg-[#7aa2f7]/14 text-[#93c5fd]" + dashed,
      };
    case "tierC":
      return {
        label: "C · 下等马",
        cls: "border-[#fdba74]/50 bg-[#fdba74]/14 text-[#fdba74]" + dashed,
      };
    case "tierD":
      return {
        label: "D · 混子",
        cls: "border-[#d9778a]/55 bg-[#d9778a]/15 text-[#fda4af]" + dashed,
      };
    default:
      return {
        label: "样本不足",
        cls: "border-[#9a7b42]/40 bg-[#a99e8e]/12 text-[#a99e8e]",
      };
  }
}

/** Color scale for 30-match aggregated scores (cutpoints: 7.50 / 7.25 / 6.75 / 6.50). */
export function aggregateScoreColor(score: number | null | undefined): string {
  if (score === null || score === undefined) return "text-[#a99e8e]/70";
  if (score >= 7.5) return "text-[#f0d9a0]";
  if (score >= 7.25) return "text-[#52e0a8]";
  if (score >= 6.75) return "text-[#93c5fd]";
  if (score >= 6.5) return "text-[#fdba74]";
  return "text-[#fda4af]";
}

/** Color scale for single-match OP.GG 10-point scores (cutpoints: 8.1 / 7.4 / 6.6 / 5.9). */
export function singleMatchScoreColor(score: number | null | undefined): string {
  if (score === null || score === undefined) return "text-[#a99e8e]/70";
  if (score >= 8.1) return "text-[#f0d9a0]";
  if (score >= 7.4) return "text-[#52e0a8]";
  if (score >= 6.6) return "text-[#93c5fd]";
  if (score >= 5.9) return "text-[#fdba74]";
  return "text-[#fda4af]";
}

export function formatSingleScore(score: number | null | undefined): string {
  if (score === null || score === undefined) return "—";
  return score.toFixed(1);
}

export function formatAggregateScore(score: number | null | undefined): string {
  if (score === null || score === undefined) return "—";
  return score.toFixed(2);
}
