import type { ScoredMatchItem, ScoredParticipant } from "@/types/ipc";
import { isSrRankedQueue } from "@/lib/scoreTheme";

export interface SingleMatchPill {
  key: string;
  label: string;
  cls: string;
  title: string;
  priority: number;
}

function fmtTimes(label: string, n: number): string {
  return n > 1 ? label + "×" + n : label;
}

/** Compute LeagueAkari-style single-match highlight pills for a participant (max 6). */
export function computeSingleMatchPills(
  m: ScoredMatchItem,
  p: ScoredParticipant,
  maxPills = 6
): SingleMatchPill[] {
  const all = m.participants;
  const team = all.filter((x) => x.teamId === p.teamId);
  if (team.length === 0) return [];

  const teamKills = Math.max(1, team.reduce((s, x) => s + x.kills, 0));
  const teamDmg = Math.max(1, team.reduce((s, x) => s + x.damageToChampions, 0));
  const teamTaken = Math.max(1, team.reduce((s, x) => s + x.damageTaken, 0));
  const teamTower = Math.max(1, team.reduce((s, x) => s + x.damageToTurrets, 0));
  const teamGold = Math.max(1, team.reduce((s, x) => s + x.goldEarned, 0));

  const kpOf = (x: ScoredParticipant) => {
    const tk = Math.max(1, all.filter((y) => y.teamId === x.teamId).reduce((s, y) => s + y.kills, 0));
    return (x.kills + x.assists) / tk;
  };
  const dgeOf = (x: ScoredParticipant) => (x.goldEarned > 0 ? x.damageToChampions / x.goldEarned : 0);

  const maxAll = (fn: (x: ScoredParticipant) => number) => Math.max(0, ...all.map(fn));
  const maxTeam = (fn: (x: ScoredParticipant) => number) => Math.max(0, ...team.map(fn));

  const pills: SingleMatchPill[] = [];

  // 0. Score-driven MVP / SVP badges (highest visual priority)
  if (p.score?.isMvp) {
    pills.push({
      key: "mvp",
      label: "MVP",
      cls: "bg-[#d8b46a] text-[#0b0a09] font-bold",
      title: "本局胜方评分第一（纯表现分 " + p.score.performanceScore.toFixed(2) + "）",
      priority: 30000,
    });
  } else if (p.score?.isSvp) {
    pills.push({
      key: "svp",
      label: "SVP",
      cls: "bg-[#c084fc] text-[#0b0a09] font-bold",
      title: "本局败方评分第一（纯表现分 " + p.score.performanceScore.toFixed(2) + "）",
      priority: 25000,
    });
  }

  // 1. Multi-kills (Riot counters are inclusive, take direct non-negative diffs)
  const penta = p.pentaKills ?? 0;
  const rawQuadra = p.quadraKills ?? 0;
  const rawTriple = p.tripleKills ?? 0;
  const rawDouble = p.doubleKills ?? 0;
  const quadra = Math.max(0, rawQuadra - penta);
  const triple = Math.max(0, rawTriple - rawQuadra);
  const dbl = Math.max(0, rawDouble - rawTriple);
  if (penta > 0) {
    pills.push({
      key: "penta",
      label: "★ " + fmtTimes("五杀", penta),
      cls: "border border-[#f5e2b0]/85 bg-gradient-to-br from-[#f5e2b0] via-[#d8b46a] to-[#b98934] text-[#0b0a09] font-extrabold tracking-wide shadow-[0_0_10px_rgba(216,180,106,0.38)]",
      title: "本局五杀",
      priority: 20000,
    });
  } else if (quadra > 0) {
    pills.push({
      key: "quadra",
      label: fmtTimes("四杀", quadra),
      cls: "border border-[#d8b46a]/85 bg-[#d8b46a]/25 text-[#f0d9a0] font-bold",
      title: "本局四杀",
      priority: 1300,
    });
  } else if (triple > 0) {
    pills.push({ key: "triple", label: fmtTimes("三杀", triple), cls: "border border-[#d9778a]/55 bg-[#d9778a]/15 text-[#fda4af]", title: "本局三杀", priority: 400 + triple * 15 });
  } else if (dbl > 0) {
    pills.push({ key: "double", label: fmtTimes("双杀", dbl), cls: "border border-[#d9778a]/55 bg-[#d9778a]/15 text-[#fda4af]", title: "本局双杀", priority: 150 + dbl * 10 });
  }

  // 2. Damage to champions
  if (p.damageToChampions > 0) {
    const pct = ((p.damageToChampions / teamDmg) * 100).toFixed(1);
    if (p.damageToChampions === maxAll((x) => x.damageToChampions)) {
      pills.push({ key: "dmg", label: "★ 伤害", cls: "border border-[#d8b46a]/55 bg-[#d8b46a]/15 text-[#f0d9a0]", title: "全场最高伤害：" + Math.round(p.damageToChampions).toLocaleString() + "（占队内 " + pct + "%）", priority: 1800 });
    } else if (p.damageToChampions === maxTeam((x) => x.damageToChampions)) {
      pills.push({ key: "dmg", label: "伤害", cls: "border border-[#d8b46a]/55 bg-[#d8b46a]/15 text-[#f0d9a0]", title: "队内最高伤害：" + Math.round(p.damageToChampions).toLocaleString() + "（占队内 " + pct + "%）", priority: 1750 });
    }
  }

  // 3. Damage-to-Gold Efficiency (伤转率)
  const myDge = dgeOf(p);
  if (myDge > 0) {
    const rate = (myDge * 100).toFixed(1) + "%";
    if (myDge === maxAll(dgeOf)) {
      pills.push({ key: "dge", label: "★ 伤转率", cls: "border border-[#d8b46a]/55 bg-[#d8b46a]/15 text-[#f0d9a0]", title: "全场最高伤害转化率：" + rate, priority: 1790 });
    } else if (myDge === maxTeam(dgeOf)) {
      pills.push({ key: "dge", label: "伤转率", cls: "border border-[#d8b46a]/55 bg-[#d8b46a]/15 text-[#f0d9a0]", title: "队内最高伤害转化率：" + rate, priority: 930 });
    }
  }

  // 4. Kills
  if (p.kills > 0) {
    if (p.kills === maxAll((x) => x.kills)) {
      pills.push({ key: "kills", label: "★ 击杀", cls: "border border-[#d9778a]/55 bg-[#d9778a]/15 text-[#fda4af]", title: "全场最高击杀：" + p.kills, priority: 1200 });
    } else if (p.kills === maxTeam((x) => x.kills)) {
      pills.push({ key: "kills", label: "击杀", cls: "border border-[#d9778a]/55 bg-[#d9778a]/15 text-[#fda4af]", title: "队内最高击杀：" + p.kills, priority: 1150 });
    }
  }

  // 5. Kill participation (参团)
  const myKp = (p.kills + p.assists) / teamKills;
  if (myKp > 0) {
    const kpPct = (myKp * 100).toFixed(1) + "%";
    if (myKp >= maxAll(kpOf) - 1e-6) {
      pills.push({ key: "kp", label: "★ 参团", cls: "border border-[#7aa2f7]/50 bg-[#7aa2f7]/15 text-[#93c5fd]", title: "全场最高参团率：" + kpPct, priority: 1100 });
    } else if (myKp >= maxTeam(kpOf) - 1e-6) {
      pills.push({ key: "kp", label: "参团", cls: "border border-[#7aa2f7]/50 bg-[#7aa2f7]/15 text-[#93c5fd]", title: "队内最高参团率：" + kpPct, priority: 1050 });
    }
  }

  // 6. Damage taken (承伤)
  if (p.damageTaken > 0) {
    const pct = ((p.damageTaken / teamTaken) * 100).toFixed(1);
    if (p.damageTaken === maxAll((x) => x.damageTaken)) {
      pills.push({ key: "taken", label: "★ 承伤", cls: "border border-[#7aa2f7]/50 bg-[#7aa2f7]/15 text-[#93c5fd]", title: "全场最高承伤：" + Math.round(p.damageTaken).toLocaleString() + "（占队内 " + pct + "%）", priority: 1650 });
    } else if (p.damageTaken === maxTeam((x) => x.damageTaken)) {
      pills.push({ key: "taken", label: "承伤", cls: "border border-[#7aa2f7]/50 bg-[#7aa2f7]/15 text-[#93c5fd]", title: "队内最高承伤：" + Math.round(p.damageTaken).toLocaleString() + "（占队内 " + pct + "%）", priority: 1600 });
    }
  }

  // 7. CC (控制)
  if (p.timeCcingOthers > 0) {
    if (p.timeCcingOthers === maxAll((x) => x.timeCcingOthers)) {
      pills.push({ key: "cc", label: "★ 控制", cls: "border border-[#c084fc]/50 bg-[#c084fc]/15 text-[#e9d5ff]", title: "全场最高控制时长：" + Math.round(p.timeCcingOthers) + " 秒", priority: 1720 });
    } else if (p.timeCcingOthers === maxTeam((x) => x.timeCcingOthers)) {
      pills.push({ key: "cc", label: "控制", cls: "border border-[#c084fc]/50 bg-[#c084fc]/15 text-[#e9d5ff]", title: "队内最高控制时长：" + Math.round(p.timeCcingOthers) + " 秒", priority: 1680 });
    }
  }

  // 8. Shield on teammates (护盾, SGP only)
  if (p.shieldedOnTeammates && p.shieldedOnTeammates > 0) {
    if (p.shieldedOnTeammates === maxAll((x) => x.shieldedOnTeammates ?? 0)) {
      pills.push({ key: "shield", label: "★ 护盾", cls: "border border-[#52e0a8]/50 bg-[#52e0a8]/14 text-[#52e0a8]", title: "全场最高队友护盾：" + Math.round(p.shieldedOnTeammates).toLocaleString(), priority: 1500 });
    } else if (p.shieldedOnTeammates === maxTeam((x) => x.shieldedOnTeammates ?? 0)) {
      pills.push({ key: "shield", label: "护盾", cls: "border border-[#52e0a8]/50 bg-[#52e0a8]/14 text-[#52e0a8]", title: "队内最高队友护盾：" + Math.round(p.shieldedOnTeammates).toLocaleString(), priority: 1450 });
    }
  }

  // 9. Turret damage (拆塔)
  if (p.damageToTurrets > 0) {
    const pct = ((p.damageToTurrets / teamTower) * 100).toFixed(1);
    if (p.damageToTurrets === maxAll((x) => x.damageToTurrets)) {
      pills.push({ key: "tower", label: "★ 拆塔", cls: "border border-[#d8b46a]/55 bg-[#d8b46a]/15 text-[#f0d9a0]", title: "全场最高推塔伤害：" + Math.round(p.damageToTurrets).toLocaleString() + "（占队内 " + pct + "%）", priority: 900 });
    } else if (p.damageToTurrets === maxTeam((x) => x.damageToTurrets)) {
      pills.push({ key: "tower", label: "拆塔", cls: "border border-[#d8b46a]/55 bg-[#d8b46a]/15 text-[#f0d9a0]", title: "队内最高推塔伤害：" + Math.round(p.damageToTurrets).toLocaleString() + "（占队内 " + pct + "%）", priority: 850 });
    }
  }

  // 10. Gold (经济)
  if (p.goldEarned > 0 && p.goldEarned === maxAll((x) => x.goldEarned)) {
    const pct = ((p.goldEarned / teamGold) * 100).toFixed(1);
    pills.push({ key: "gold", label: "★ 经济", cls: "border border-[#d8b46a]/55 bg-[#d8b46a]/15 text-[#f0d9a0]", title: "全场最高经济：" + Math.round(p.goldEarned).toLocaleString() + "（占队内 " + pct + "%）", priority: 700 });
  }

  // 11. SGP Challenges: 单杀 / 好勾 / 越塔 / 塔下反杀
  if ((p.soloKills ?? 0) >= 2) {
    pills.push({ key: "solo", label: fmtTimes("单杀", p.soloKills), cls: "border border-[#d9778a]/55 bg-[#d9778a]/15 text-[#fda4af]", title: "本局单杀次数：" + p.soloKills, priority: 1700 });
  }
  if ((p.knockEnemyIntoTeamAndKill ?? 0) >= 6) {
    pills.push({ key: "hook", label: fmtTimes("好勾", p.knockEnemyIntoTeamAndKill), cls: "border border-[#c084fc]/50 bg-[#c084fc]/15 text-[#e9d5ff]", title: "将敌人拉/推入己方阵型并击杀 " + p.knockEnemyIntoTeamAndKill + " 次", priority: 1690 });
  }
  const durMins = Math.max(1, m.gameDurationSec / 60);
  const isSr = isSrRankedQueue(m.queueId);
  if ((p.killsNearEnemyTurret ?? 0) >= durMins / (isSr ? 5 : 1.5)) {
    pills.push({ key: "dive", label: fmtTimes("越塔", p.killsNearEnemyTurret), cls: "border border-[#d9778a]/55 bg-[#d9778a]/15 text-[#fda4af]", title: "敌方防御塔附近击杀 " + p.killsNearEnemyTurret + " 次", priority: 1660 });
  }
  if ((p.killsUnderOwnTurret ?? 0) >= durMins / (isSr ? 6 : 1.5)) {
    pills.push({ key: "under", label: fmtTimes("塔下反杀", p.killsUnderOwnTurret), cls: "border border-[#52e0a8]/50 bg-[#52e0a8]/14 text-[#52e0a8]", title: "己方防御塔下反杀 " + p.killsUnderOwnTurret + " 次", priority: 1640 });
  }

  pills.sort((a, b) => b.priority - a.priority);
  return pills.slice(0, maxPills);
}
