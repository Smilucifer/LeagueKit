import type { HexHeroRankRow } from "@/types/ipc";

export function heroGradeFromRow(row?: HexHeroRankRow): string {
  if (!row) return "—";
  if (row.grade && ["S", "A", "B", "C", "D"].includes(row.grade)) return row.grade;
  switch (row.tierLabel) {
    case "T0":
      return "S";
    case "T1":
      return "A";
    case "T2":
      return "B";
    case "T3":
      return "C";
    case "T4":
      return "D";
    default:
      return "B";
  }
}

export function gradeBadgeCls(grade: string): string {
  switch (grade) {
    case "S":
      return "border-[#f5c97a]/85 bg-gradient-to-b from-[#f5c97a]/35 to-[#d97706]/30 text-[#fde68a]";
    case "A":
      return "border-[#34d399]/75 bg-[#10b981]/24 text-[#6ee7b7]";
    case "B":
      return "border-[#38bdf8]/70 bg-[#0284c7]/24 text-[#7dd3fc]";
    case "C":
      return "border-[#fb923c]/70 bg-[#ea580c]/22 text-[#fdba74]";
    case "D":
      return "border-[#fb7185]/70 bg-[#e11d48]/22 text-[#fda4af]";
    default:
      return "border-white/20 bg-white/[0.08] text-[#94a3b8]";
  }
}

export function gradeWinColor(grade: string, wr: number | null): string {
  if (wr !== null && wr >= 0.53) return "text-[#fde68a]";
  if (grade === "S") return "text-[#fde68a]";
  if (grade === "A") return "text-[#6ee7b7]";
  if (grade === "B") return "text-[#7dd3fc]";
  if (grade === "C") return "text-[#fdba74]";
  if (grade === "D") return "text-[#fda4af]";
  return "text-[#cbd5e1]";
}
