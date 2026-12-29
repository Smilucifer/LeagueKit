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
      return "border-[#d8b46a]/75 bg-[#d8b46a]/20 text-[#f0d9a0]";
    case "A":
      return "border-[#52e0a8]/60 bg-[#52e0a8]/15 text-[#52e0a8]";
    case "B":
      return "border-[#7aa2f7]/60 bg-[#7aa2f7]/16 text-[#93c5fd]";
    case "C":
      return "border-[#fdba74]/55 bg-[#fdba74]/15 text-[#fdba74]";
    case "D":
      return "border-[#d9778a]/60 bg-[#d9778a]/16 text-[#fda4af]";
    default:
      return "border-[#9a7b42]/40 bg-[#a99e8e]/12 text-[#a99e8e]";
  }
}

export function gradeWinColor(grade: string, wr: number | null): string {
  if (wr !== null && wr >= 0.53) return "text-[#f0d9a0]";
  if (grade === "S") return "text-[#f0d9a0]";
  if (grade === "A") return "text-[#52e0a8]";
  if (grade === "B") return "text-[#93c5fd]";
  if (grade === "C") return "text-[#fdba74]";
  if (grade === "D") return "text-[#fda4af]";
  return "text-[#a99e8e]";
}
