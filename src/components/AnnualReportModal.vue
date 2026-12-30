<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import {
  X,
  Download,
  EyeOff,
  Eye,
  RefreshCw,
  Sparkles,
  CheckCircle2,
  AlertCircle,
  Loader2,
  Square,
} from "lucide-vue-next";
import { safeInvoke, safeListen } from "@/lib/tauri";
import { scheduleLobbyExpiry } from "@/stores/matches";
import { cachedIconUrl } from "@/lib/iconCache";
import {
  exportAnnualReportSlices,
  type AnnualExportPreset,
} from "@/lib/annualReportExport";
import type {
  AnnualReportPayload,
  HaidouMmrEstimate,
  LobbyInvalidatedEvent,
  RanksReadyEvent,
  AnnualSyncProgressEvent,
} from "@/types/ipc";

const props = defineProps<{
  puuid: string;
  gameName: string;
  tagLine: string;
  year?: number;
}>();

const emit = defineEmits<{
  (e: "close"): void;
}>();

const targetYear = computed(() => props.year ?? new Date().getFullYear());

const loading = ref(false);
const networkSync = ref(false);
const cancelling = ref(false);
const errorMsg = ref<string | null>(null);
const report = ref<AnnualReportPayload | null>(null);
const privacyMode = ref(false);
const activeSection = ref("ar-p01");

const progress = ref<AnnualSyncProgressEvent>({
  puuid: props.puuid,
  year: targetYear.value,
  stage: "正在准备年度数据...",
  pagesFetched: 0,
  syncedNewOrUpgraded: 0,
  inYearCount: 0,
  earliestDate: null,
  pct: 5,
  done: false,
  notice: null,
});

const exporting = ref(false);
const exportProgressText = ref("");
const toast = ref<{ tone: "ok" | "err"; text: string } | null>(null);

const posterRef = ref<HTMLElement | null>(null);
const spiralCanvasRef = ref<HTMLCanvasElement | null>(null);
const scrollBodyRef = ref<HTMLElement | null>(null);

const subscriptions: Array<() => void> = [];
let lobbySeq = 0;
let lobbyPending = false;
let snapshotDirty = false;
let readingReport: AnnualReportPayload | null = null;

function onRanksReady(event: RanksReadyEvent) {
  if (event.shared) requestLobby();
}

function onLobbyInvalidated(players: LobbyInvalidatedEvent) {
  if (!players.includes(props.puuid)) return;
  // Even an unchanged count can hide roster or game corrections. Keep the
  // complete report together until a fresh local snapshot is ready.
  snapshotDirty = true;
  requestLobby();
}

// Collapse bursts into one read per report. A regenerated report can start
// immediately even if a read of the previous report has not returned.
function requestLobby() {
  lobbySeq++;
  lobbyPending = true;
  queueMicrotask(async () => {
    const current = report.value;
    if (isUnmounted || !lobbyPending || !current || loading.value || exporting.value
        || readingReport === current) return;
    readingReport = current;
    try {
      await updateLobby();
    } finally {
      if (readingReport === current) {
        readingReport = null;
        if (lobbyPending) requestLobby();
      }
    }
  });
}

async function updateLobby() {
  if (isUnmounted) return;
  if (exporting.value || loading.value) {
    lobbyPending = true;
    return;
  }
  const current = report.value;
  if (!current) return;
  lobbyPending = false;
  const seq = ++lobbySeq;
  const puuid = props.puuid;
  const year = targetYear.value;
  if (snapshotDirty) {
    const snapshot = await safeInvoke<AnnualReportPayload>("sync_and_build_annual_report", {
      puuid, year, gameName: props.gameName, tagLine: props.tagLine,
      cacheOnly: true, snapshotMeta: current.syncMeta,
    }).catch(() => null);
    if (isUnmounted || current !== report.value || seq !== lobbySeq || !snapshot
        || puuid !== props.puuid || year !== targetYear.value) return;
    if (exporting.value || loading.value) {
      lobbyPending = true;
      return;
    }
    snapshotDirty = false;
    report.value = snapshot;
    return;
  }
  const estimate = await safeInvoke<HaidouMmrEstimate>("read_annual_lobby", { puuid, year }).catch(() => null);
  if (isUnmounted || current !== report.value || seq !== lobbySeq || !estimate
      || puuid !== props.puuid || year !== targetYear.value) return;
  if (exporting.value || loading.value) {
    lobbyPending = true;
    return;
  }
  if (estimate.validKiwiGames !== current.mmr.validKiwiGames) {
    // A commit event can arrive after the rank event or be missed while the
    // window is starting up. Do not splice a different window into this report.
    snapshotDirty = true;
    requestLobby();
    return;
  }
  Object.assign(current.mmr, estimate);
}

watch([loading, exporting], () => {
  if (lobbyPending && !loading.value && !exporting.value) requestLobby();
});

watch(() => report.value?.mmr.oldestRankMs, (oldest, _, cleanup) => {
  if (oldest != null) cleanup(scheduleLobbyExpiry(oldest, requestLobby));
});

let toastTimer: ReturnType<typeof setTimeout> | null = null;
let scrollRafId: number | null = null;
let isUnmounted = false;
let generateSeq = 0;

function showToast(tone: "ok" | "err", text: string) {
  toast.value = { tone, text };
  if (toastTimer) clearTimeout(toastTimer);
  toastTimer = setTimeout(() => {
    toast.value = null;
  }, 5000);
}

const rulerTiers = ["黑铁", "黄铜", "白银", "黄金", "铂金", "翡翠", "钻石", "大师+"];

const chapters = computed(() => {
  const r = report.value;
  const all: { id: string; idx: string; label: string; badge?: string; visible: boolean }[] = [
    { id: "ar-p01", idx: "01", label: "封面总览", visible: true },
    { id: "ar-p02", idx: "02", label: "输赢执念与节奏", visible: true },
    { id: "ar-p03", idx: "03", label: "分段与月均状态", visible: true },
    { id: "ar-p04", idx: "04", label: "24h 作息与黑白屏", visible: true },
    { id: "ar-p05", idx: "05", label: "本命与胜率反差", badge: "独家", visible: !r || Boolean(r.champs.top) },
    { id: "ar-p06", idx: "06", label: "海克斯符文图鉴", visible: !r || Boolean(r.augments.favorite) },
    { id: "ar-p07", idx: "07", label: "打法画像与神装", visible: true },
    { id: "ar-p08", idx: "08", label: "海斗怪癖诊断书", badge: "独家", visible: !r || r.quirks.entries.length > 0 },
    { id: "ar-p09", idx: "09", label: "单局高光档案馆", visible: true },
    { id: "ar-p10", idx: "10", label: "名场面与操作极限", badge: "燃点", visible: true },
    { id: "ar-p11", idx: "11", label: "雪球星图与键盘", visible: true },
    { id: "ar-p12", idx: "12", label: "社交羁绊与克星", visible: true },
    { id: "ar-p13", idx: "13", label: "年度典藏名片", visible: true },
  ];
  return all.filter((c) => c.visible);
});

const displayTagLine = computed(() => {
  const tag = report.value?.tagLine || props.tagLine;
  if (!tag) return "";
  return privacyMode.value ? "#****" : `#${tag}`;
});

function maskPerson(name: string | undefined | null, fallbackAlias: string): string {
  if (!name) return fallbackAlias;
  return privacyMode.value ? fallbackAlias : name;
}

function imgSrc(url?: string | null): string {
  return cachedIconUrl(url);
}

function augRarityCls(level?: string): string {
  if (level === "kPrismatic") return "ar-aug-prismatic";
  if (level === "kGold") return "ar-aug-gold";
  return "ar-aug-silver";
}

function roleBarColor(role: string): string {
  if (role === "输出位") return "#d99b26";
  if (role === "刺客收割") return "#7c3aed";
  if (role === "软辅功能") return "#059669";
  if (role === "前排开团") return "#0284c7";
  if (role === "战士半肉") return "#b47b22";
  return "#64748b";
}

function spotlightTextCls(accent?: string): string {
  if (accent === "emerald") return "ar-emerald";
  if (accent === "sky") return "ar-sky";
  return "ar-gold";
}

function spotlightBarBg(accent?: string): string {
  if (accent === "emerald") return "linear-gradient(90deg, #059669, #34d399)";
  if (accent === "sky") return "linear-gradient(90deg, #0284c7, #38bdf8)";
  return "linear-gradient(90deg, #b47b22, #eab308)";
}

function spotlightPanelCls(mode?: string): string {
  if (mode === "hs") return "ar-panel-emerald";
  if (mode === "tank") return "ar-panel-sky";
  return "";
}

function roleWrCls(tagTone?: string | null): string {
  if (tagTone === "emerald" || tagTone === "gold") return "ar-emerald";
  if (tagTone === "rose") return "ar-rose";
  return "";
}

const roleTagMinGames = computed(() => ((report.value?.overview.games ?? 0) >= 25 ? 8 : 12));
const hasLowSampleRole = computed(() =>
  (report.value?.playstyle.roles ?? []).some((r) => r.games < roleTagMinGames.value)
);

function formatSecMinSec(sec: number): { mins: number; secs: string } {
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  return { mins: m, secs: String(s).padStart(2, "0") };
}

// --- P02 Monthly Stacked Bar Geometry ---
const monthlyBars = computed(() => {
  const list = report.value?.rhythm.monthly ?? [];
  const maxG = Math.max(1, ...list.map((m) => m.games));
  const peakM = list.reduce((best, cur) => (cur.games > best.games ? cur : best), {
    month: 0,
    games: 0,
  }).month;
  const colW = (366 - 8) / 12;
  const plotH = 120;
  const padT = 24;
  return list.map((m, idx) => {
    const cx = 4 + idx * colW + colW / 2;
    const x = cx - 9;
    const isPeak = m.games > 0 && m.month === peakM;
    const totH = m.games > 0 ? Math.max(8, (m.games / maxG) * plotH) : 14;
    const winH = m.games > 0 ? Math.max(4, (m.wins / m.games) * totH) : 0;
    return {
      ...m,
      cx,
      x,
      isPeak,
      totH,
      winH,
      yTop: padT + plotH - totH,
      yWin: padT + plotH - winH,
      wrRound: Math.round(m.winRate),
    };
  });
});

// --- P03 Monthly Form Trend (LeagueKit v3 Avg Score & WinRate) ---
const formTrend = computed(() => {
  const pts = (report.value?.rhythm.monthly ?? []).filter((m) => m.games > 0 && m.avgScore !== null);
  if (pts.length === 0) return { nodes: [], poly: "", area: "", baselineY: 94 };
  const scores = pts.map((p) => p.avgScore as number);
  const minS = Math.min(6.0, Math.min(...scores) - 0.35);
  const maxS = Math.max(8.2, Math.max(...scores) + 0.35);
  const lw = 356;
  const lpl = 22;
  const lpr = 22;
  const lpt = 22;
  const lpb = 24;
  const lh = 118;
  const spanY = Math.max(0.5, maxS - minS);
  const maxScoreVal = Math.max(...scores);

  const nodes = pts.map((p, idx) => {
    const x =
      pts.length === 1
        ? lw / 2
        : lpl + idx * ((lw - lpl - lpr) / (pts.length - 1));
    const sc = p.avgScore as number;
    const y = lpt + ((maxS - sc) / spanY) * (lh - lpt - lpb);
    return {
      month: p.month,
      score: sc,
      winRate: Math.round(p.winRate),
      games: p.games,
      x,
      y,
      isPeak: sc >= maxScoreVal - 0.001,
    };
  });

  const poly = nodes.map((n) => `${n.x.toFixed(1)},${n.y.toFixed(1)}`).join(" ");
  const baselineY = lh - lpb;
  const area =
    nodes.length >= 2
      ? `${nodes[0].x.toFixed(1)},${baselineY} ${poly} ${nodes[nodes.length - 1].x.toFixed(1)},${baselineY}`
      : "";
  return { nodes, poly, area, baselineY };
});

// --- P04 24h Biological Clock ---
const clockBars = computed(() => {
  const hArr = report.value?.schedule.hourly ?? new Array(24).fill(0);
  const maxH = Math.max(1, ...hArr);
  const peakH = report.value?.schedule.peakHour ?? 21;
  const cx = 140;
  const cy = 140;
  const rInner = 56;
  const maxLen = 62;

  return hArr.map((cnt, h) => {
    const ang = ((h * 15 - 90) * Math.PI) / 180;
    const blen = cnt === 0 ? 4 : Math.max(7, (cnt / maxH) * maxLen);
    let stroke = "rgba(24,24,27,0.14)";
    let sw = 2.5;
    if (h === peakH && cnt > 0) {
      stroke = "#A8741E";
      sw = 6.5;
    } else if (h < 5 && cnt > 0) {
      stroke = "#7C3AED";
      sw = 5.2;
    } else if (cnt > maxH * 0.5) {
      stroke = "#0284C7";
      sw = 5.5;
    } else if (cnt > 0) {
      stroke = "rgba(24,24,27,0.46)";
      sw = 4.2;
    }
    return {
      h,
      x1: cx + rInner * Math.cos(ang),
      y1: cy + rInner * Math.sin(ang),
      x2: cx + (rInner + blen) * Math.cos(ang),
      y2: cy + (rInner + blen) * Math.sin(ang),
      stroke,
      sw,
    };
  });
});

// --- P11 HiDPI Canvas Fermat Spiral (zero SVG DOM bloat for 2,000+ snowballs) ---
function drawSpiralCanvas() {
  const canvas = spiralCanvasRef.value;
  if (!canvas || !report.value) return;
  const rawCount = report.value.mechanics.snowballsHit;
  const size = 236;
  const dpr = Math.min(2, window.devicePixelRatio || 2);
  canvas.width = size * dpr;
  canvas.height = size * dpr;
  canvas.style.width = `${size}px`;
  canvas.style.height = `${size}px`;

  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, size, size);

  const cx = size / 2;
  const cy = size / 2;
  const maxR = 104;

  // Soft background aura
  const grad = ctx.createRadialGradient(cx, cy, 4, cx, cy, 114);
  grad.addColorStop(0, "rgba(2, 132, 199, 0.08)");
  grad.addColorStop(1, "rgba(2, 132, 199, 0)");
  ctx.fillStyle = grad;
  ctx.beginPath();
  ctx.arc(cx, cy, 114, 0, Math.PI * 2);
  ctx.fill();

  const dots = Math.min(1200, Math.max(0, rawCount));
  if (dots === 0) {
    ctx.fillStyle = "rgba(24, 24, 27, 0.36)";
    ctx.font = '12px "Segoe UI", "Microsoft YaHei UI", sans-serif';
    ctx.textAlign = "center";
    ctx.fillText("暂无带雪球扩展数据", cx, cy + 4);
    return;
  }

  const goldenAngle = (137.508 * Math.PI) / 180;
  for (let i = 0; i < dots; i++) {
    const r = maxR * Math.sqrt((i + 0.5) / dots);
    const theta = i * goldenAngle;
    const x = cx + r * Math.cos(theta);
    const y = cy + r * Math.sin(theta);
    const isLast = i === dots - 1;
    if (isLast) {
      ctx.fillStyle = "rgba(217, 45, 75, 0.24)";
      ctx.beginPath();
      ctx.arc(x, y, 7.5, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = "#D92D4B";
      ctx.beginPath();
      ctx.arc(x, y, 3.8, 0, Math.PI * 2);
      ctx.fill();
    } else {
      const ratio = i / dots;
      if (ratio > 0.84) {
        ctx.fillStyle = "rgba(2, 132, 199, 0.92)";
        ctx.beginPath();
        ctx.arc(x, y, 1.85, 0, Math.PI * 2);
      } else if (ratio > 0.45) {
        ctx.fillStyle = "rgba(51, 65, 85, 0.72)";
        ctx.beginPath();
        ctx.arc(x, y, 1.55, 0, Math.PI * 2);
      } else {
        ctx.fillStyle = "rgba(168, 116, 30, 0.66)";
        ctx.beginPath();
        ctx.arc(x, y, 1.35, 0, Math.PI * 2);
      }
      ctx.fill();
    }
  }
}

watch(
  [() => report.value, () => loading.value],
  async () => {
    if (loading.value || !report.value) return;
    await nextTick();
    drawSpiralCanvas();
  }
);

watch(
  [() => props.puuid, targetYear],
  ([next]) => {
    if (next) {
      lobbySeq++;
      lobbyPending = false;
      snapshotDirty = false;
      report.value = null;
      void runGenerate();
    }
  }
);

async function runGenerate(options: { forceDeepRescan?: boolean; cacheOnly?: boolean } = {}) {
  const seq = ++generateSeq;
  networkSync.value = !options.cacheOnly;
  loading.value = true;
  cancelling.value = false;
  errorMsg.value = null;
  progress.value = {
    puuid: props.puuid,
    year: targetYear.value,
    stage: options.cacheOnly ? "正在读取本地战绩..." : "正在连接 SGP 同步本年海斗战绩...",
    pagesFetched: 0,
    syncedNewOrUpgraded: 0,
    inYearCount: 0,
    earliestDate: null,
    pct: 6,
    done: false,
    notice: null,
  };
  try {
    const res = await safeInvoke<AnnualReportPayload>("sync_and_build_annual_report", {
      puuid: props.puuid,
      gameName: props.gameName,
      tagLine: props.tagLine,
      year: targetYear.value,
      forceDeepRescan: options.forceDeepRescan ?? false,
      cacheOnly: options.cacheOnly ?? false,
    });
    if (isUnmounted || seq !== generateSeq) return;
    if (!res) {
      errorMsg.value = "仅在 LeagueKit 桌面客户端中可用";
    } else {
      report.value = res;
    }
  } catch (err) {
    if (isUnmounted || seq !== generateSeq) return;
    errorMsg.value = err instanceof Error ? err.message : String(err);
  } finally {
    if (!isUnmounted && seq === generateSeq) {
      loading.value = false;
      networkSync.value = false;
      cancelling.value = false;
    }
  }
}

async function cancelSyncAndPreview() {
  if (cancelling.value || !networkSync.value) return;
  cancelling.value = true;
  await safeInvoke("cancel_annual_report_sync");
}

function jumpTo(id: string) {
  activeSection.value = id;
  const el = posterRef.value?.querySelector(`[data-ar-screen="${id}"]`);
  if (el) {
    el.scrollIntoView({ behavior: "smooth", block: "start" });
  }
}

function onScrollBody() {
  if (scrollRafId !== null) return;
  scrollRafId = requestAnimationFrame(() => {
    scrollRafId = null;
    if (isUnmounted || !scrollBodyRef.value || !posterRef.value) return;
    const containerTop = scrollBodyRef.value.getBoundingClientRect().top;
    const secs = posterRef.value.querySelectorAll<HTMLElement>("section[data-ar-screen]");
    for (const s of secs) {
      const r = s.getBoundingClientRect();
      if (r.top - containerTop <= 180 && r.bottom - containerTop > 120) {
        const id = s.getAttribute("data-ar-screen");
        if (id) activeSection.value = id;
        break;
      }
    }
  });
}

async function handleExport(preset: AnnualExportPreset) {
  if (!posterRef.value || !report.value || exporting.value) return;
  exporting.value = true;
  exportProgressText.value = "正在内联缓存图片...";
  try {
    const suffix =
      preset === "essence" ? "精华长图" : preset === "card" ? "年度名片" : "13屏完整典藏";
    // Preserve player's own gameName even in privacy mode (only #Tag and squad/stranger names are masked)
    const safePlayer = report.value.gameName || props.gameName || "Player";
    const filename = `LeagueKit_${report.value.year}_${safePlayer}_${suffix}.png`;
    const savedPath = await exportAnnualReportSlices(
      posterRef.value,
      preset,
      filename,
      (cur, tot) => {
        exportProgressText.value = `渲染第 ${cur}/${tot} 屏...`;
      }
    );
    showToast("ok", `已导出高清 PNG：${savedPath}`);
  } catch (err) {
    showToast("err", `导出失败：${err instanceof Error ? err.message : String(err)}`);
  } finally {
    exporting.value = false;
    exportProgressText.value = "";
  }
}

function onWindowKeydown(e: KeyboardEvent) {
  if (e.key === "Escape" && !exporting.value) {
    emit("close");
  }
}

async function subscribe<T>(event: string, handler: (payload: T) => void) {
  try {
    const stop = await safeListen(event, handler);
    if (isUnmounted) stop();
    else subscriptions.push(stop);
  } catch (error) {
    console.warn("[annual-report] event subscription failed", event, error);
  }
}

onMounted(async () => {
  window.addEventListener("keydown", onWindowKeydown);
  await Promise.all([
    subscribe<AnnualSyncProgressEvent>("annual-report:progress", (ev) => {
      if (ev.puuid === props.puuid && ev.year === targetYear.value) {
        progress.value = ev;
      }
    }),
    subscribe("matches:ranks-ready", onRanksReady),
    subscribe("matches:lobby-invalidated", onLobbyInvalidated),
  ]);
  if (!isUnmounted) void runGenerate();
});

onBeforeUnmount(() => {
  isUnmounted = true;
  for (const stop of subscriptions) stop();
  window.removeEventListener("keydown", onWindowKeydown);
  if (scrollRafId !== null) {
    cancelAnimationFrame(scrollRafId);
    scrollRafId = null;
  }
  if (networkSync.value) {
    void safeInvoke("cancel_annual_report_sync");
  }
  if (toastTimer) clearTimeout(toastTimer);
});
</script>

<template>
  <div
    class="fixed inset-x-0 bottom-0 top-[46px] z-50 flex flex-col bg-[#0d0e12]/95 text-white backdrop-blur-sm"
  >
    <!-- Report actions remain separate from the native window controls. -->
    <header
      data-window-drag="deep"
      class="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-white/[0.08] bg-[#141418] px-4 py-2.5"
    >
      <div class="flex items-center gap-2.5">
        <div
          class="grid h-7 w-7 place-items-center rounded-lg border border-[#f5c97a]/45 bg-[#f5c97a]/15 text-[11px] font-extrabold text-[#fcd34d]"
        >
          LK
        </div>
        <div>
          <div class="flex items-center gap-2 text-[13px] font-semibold text-white">
            <span>{{ targetYear }} 海斗年度报告</span>
            <span
              class="rounded-full border border-[#f5c97a]/35 bg-[#f5c97a]/12 px-2 py-0.5 text-[10.5px] font-medium text-[#fcd34d]"
            >
              羊皮鎏金典藏
            </span>
          </div>
          <div class="num text-[11px] text-white/45">
            {{ report?.gameName || gameName }} {{ displayTagLine }} ·
            <template v-if="report">
              {{ report.overview.games }} 场有效海斗（{{ report.overview.dateRange }}）<template
                v-if="!report.syncMeta.quotaUnlimited"
              >
                · 今日深度配额 {{ report.syncMeta.todayDeepSyncUsed }}/{{
                  report.syncMeta.dailyDeepSyncLimit
                }}
              </template>
            </template>
            <template v-else> {{ targetYear }}.01.01 – 12.31（上限 1,000 场） </template>
          </div>
        </div>
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <button
          v-if="report && !loading"
          :disabled="exporting"
          type="button"
          class="inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1.5 text-[11.5px] font-medium transition-colors"
          :class="
            privacyMode
              ? 'border-[#f5c97a]/45 bg-[#f5c97a]/15 text-[#fcd34d]'
              : 'border-white/10 bg-[#1b1b22] text-white/80 hover:bg-[#252530]'
          "
          title="隐藏 #Tag 与搭子/路人真实昵称，方便发帖分享"
          @click="privacyMode = !privacyMode"
        >
          <EyeOff v-if="privacyMode" class="h-3.5 w-3.5" />
          <Eye v-else class="h-3.5 w-3.5" />
          <span>{{ privacyMode ? "隐私已打码" : "隐私打码" }}</span>
        </button>

        <button
          v-if="!loading"
          :disabled="exporting"
          type="button"
          class="inline-flex items-center gap-1.5 rounded-md border border-white/10 bg-[#1b1b22] px-2.5 py-1.5 text-[11.5px] font-medium text-white/80 hover:bg-[#252530]"
          title="快速增量同步最新海斗对局"
          @click="runGenerate({ forceDeepRescan: false })"
        >
          <RefreshCw class="h-3.5 w-3.5" />
          <span>增量补新</span>
        </button>

        <template v-if="report && report.overview.games > 0 && !loading">
          <button
            type="button"
            :disabled="exporting"
            class="inline-flex items-center gap-1.5 rounded-md border border-[#f5c97a]/45 bg-[#f5c97a]/16 px-2.5 py-1.5 text-[11.5px] font-semibold text-[#fcd34d] hover:bg-[#f5c97a]/24 disabled:opacity-50"
            @click="handleExport('essence')"
          >
            <Loader2 v-if="exporting" class="h-3.5 w-3.5 animate-spin" />
            <Download v-else class="h-3.5 w-3.5" />
            <span>{{ exporting ? exportProgressText : "导出精华长图 (8屏)" }}</span>
          </button>

          <button
            type="button"
            :disabled="exporting"
            class="inline-flex items-center gap-1.5 rounded-md border border-white/10 bg-[#1b1b22] px-2.5 py-1.5 text-[11.5px] font-medium text-white/85 hover:bg-[#252530] disabled:opacity-50"
            @click="handleExport('full')"
          >
            <span>完整13屏</span>
          </button>

          <button
            type="button"
            :disabled="exporting"
            class="inline-flex items-center gap-1.5 rounded-md border border-white/10 bg-[#1b1b22] px-2.5 py-1.5 text-[11.5px] font-medium text-white/85 hover:bg-[#252530] disabled:opacity-50"
            @click="handleExport('card')"
          >
            <span>年度名片</span>
          </button>
        </template>

        <button
          type="button"
          :disabled="exporting"
          class="grid h-8 w-8 place-items-center rounded-md border border-white/10 bg-[#1b1b22] text-white/70 hover:bg-white/10 hover:text-white disabled:opacity-40"
          title="关闭年度报告"
          @click="emit('close')"
        >
          <X class="h-4 w-4" />
        </button>
      </div>
    </header>

    <!-- Notice / Toast Strip -->
    <div
      v-if="toast"
      class="flex shrink-0 items-center justify-center gap-2 border-b px-4 py-1.5 text-[12px]"
      :class="
        toast.tone === 'ok'
          ? 'border-[#34d399]/30 bg-[#34d399]/12 text-[#6ee7b7]'
          : 'border-[#f43f5e]/30 bg-[#f43f5e]/12 text-[#fda4af]'
      "
    >
      <CheckCircle2 v-if="toast.tone === 'ok'" class="h-3.5 w-3.5 shrink-0" />
      <AlertCircle v-else class="h-3.5 w-3.5 shrink-0" />
      <span class="truncate">{{ toast.text }}</span>
    </div>

    <div
      v-else-if="report?.syncMeta.notice && !loading"
      class="flex shrink-0 items-center justify-center gap-2 border-b border-[#f5c97a]/20 bg-[#f5c97a]/8 px-4 py-1.5 text-[11.5px] text-[#fde68a]"
    >
      <Sparkles class="h-3.5 w-3.5 shrink-0" />
      <span>{{ report.syncMeta.notice }}</span>
    </div>

    <!-- Main Body -->
    <div
      ref="scrollBodyRef"
      class="relative flex-1 overflow-y-auto px-4 py-6"
      @scroll.passive="onScrollBody"
    >
      <!-- Loading / On-Demand Sync Progress Panel -->
      <div
        v-if="loading"
        class="mx-auto mt-16 max-w-[440px] rounded-2xl border border-[#f5c97a]/30 bg-[#17171d] p-6 shadow-2xl"
      >
        <div class="flex items-center justify-between">
          <div class="flex items-center gap-2 text-[14px] font-bold text-white">
            <Loader2 class="h-4 w-4 animate-spin text-[#f5c97a]" />
            <span>正在生成 {{ targetYear }} 海斗年度报告</span>
          </div>
          <span
            class="num rounded-full border border-[#f5c97a]/35 bg-[#f5c97a]/12 px-2.5 py-0.5 text-[11px] font-bold text-[#fcd34d]"
          >
            {{ progress.pct }}%
          </span>
        </div>
        <p class="mt-2 text-[12px] leading-relaxed text-white/60">
          按需以 40 场/页温和拉取 {{ targetYear }}.01.01 – 12.31 海斗对局（上限 1,000
          场），自动回填丝血逃生、硬控存活、以少打多、暴击、雪球与按键等扩展字段。
        </p>
        <div class="mt-4 h-2 overflow-hidden rounded-full bg-white/[0.08]">
          <div
            class="h-full rounded-full bg-gradient-to-r from-[#38bdf8] to-[#f5c97a] transition-all duration-200"
            :style="{ width: Math.max(5, progress.pct) + '%' }"
          />
        </div>
        <div class="num mt-2 flex items-center justify-between text-[11px] text-white/50">
          <span class="truncate">{{ progress.stage }}</span>
          <span v-if="progress.earliestDate" class="shrink-0">最早至 {{ progress.earliestDate }}</span>
        </div>
        <div v-if="networkSync" class="mt-5 flex items-center justify-end gap-2">
          <button
            type="button"
            :disabled="cancelling"
            class="inline-flex items-center gap-1.5 rounded-lg border border-white/15 bg-white/[0.06] px-3 py-1.5 text-[12px] text-white/85 hover:bg-white/[0.12] disabled:opacity-50"
            @click="cancelSyncAndPreview"
          >
            <Square class="h-3 w-3" />
            <span>{{ cancelling ? "正在收尾..." : "停止并用已有数据先看" }}</span>
          </button>
        </div>
      </div>

      <!-- Error State -->
      <div
        v-else-if="errorMsg"
        class="mx-auto mt-16 max-w-[420px] rounded-xl border border-[#f43f5e]/35 bg-[#1b1519] p-5 text-center"
      >
        <div class="text-[14px] font-bold text-[#fda4af]">生成年度报告失败</div>
        <div class="mt-2 text-[12px] text-white/70">{{ errorMsg }}</div>
        <div class="mt-4 flex justify-center gap-2">
          <button
            type="button"
            class="rounded-lg border border-white/15 bg-white/10 px-3 py-1.5 text-[12px] text-white"
            @click="runGenerate({ cacheOnly: true })"
          >
            仅用本地缓存重试
          </button>
          <button
            type="button"
            class="rounded-lg border border-[#f5c97a]/40 bg-[#f5c97a]/15 px-3 py-1.5 text-[12px] text-[#fcd34d]"
            @click="runGenerate()"
          >
            重新同步
          </button>
        </div>
      </div>

      <!-- Empty State (0 games in year) -->
      <div
        v-else-if="report && report.overview.games === 0"
        class="mx-auto mt-16 max-w-[420px] rounded-2xl border border-white/10 bg-[#17171d] p-6 text-center"
      >
        <div class="text-[15px] font-bold text-white">暂无 {{ targetYear }} 年海克斯大乱斗记录</div>
        <p class="mt-2 text-[12px] text-white/55">
          未在本地或 SGP 找到该玩家 {{ targetYear }} 年的有效海斗对局（时长 ≥5 分钟）。
        </p>
        <button
          type="button"
          class="mt-4 rounded-lg border border-[#f5c97a]/40 bg-[#f5c97a]/15 px-4 py-1.5 text-[12px] font-semibold text-[#fcd34d]"
          @click="emit('close')"
        >
          返回战绩查询
        </button>
      </div>

      <!-- 13-Screen Editorial Report Stage -->
      <div
        v-else-if="report"
        class="mx-auto flex max-w-[920px] items-start justify-center gap-7 pb-12"
      >
        <!-- Left Sticky Chapter Rail -->
        <aside
          class="sticky top-2 hidden w-[216px] shrink-0 rounded-xl border border-white/[0.08] bg-[#141418] p-3 md:block"
        >
          <div
            class="mb-2 border-b border-white/[0.08] px-2 pb-2 text-[11px] font-semibold tracking-wider text-white/40"
          >
            13 屏章节导览
          </div>
          <button
            v-for="ch in chapters"
            :key="ch.id"
            type="button"
            class="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-[12px] transition-colors"
            :class="
              activeSection === ch.id
                ? 'bg-[#f5c97a]/14 font-semibold text-[#fcd34d]'
                : 'text-white/65 hover:bg-white/[0.05] hover:text-white'
            "
            @click="jumpTo(ch.id)"
          >
            <span class="num w-4 text-[10px] text-white/35">{{ ch.idx }}</span>
            <span class="truncate">{{ ch.label }}</span>
            <span
              v-if="ch.badge"
              class="ml-auto rounded px-1.5 py-0.5 text-[9.5px]"
              :class="
                ch.badge === '燃点'
                  ? 'bg-[#f43f5e]/20 text-[#fda4af]'
                  : 'bg-[#f5c97a]/15 text-[#fcd34d]'
              "
            >
              {{ ch.badge }}
            </span>
          </button>
        </aside>

        <!-- 430px Poster Column (Parchment & Hextech Gold) -->
        <main
          ref="posterRef"
          class="lk-annual-poster shrink-0 overflow-hidden rounded-[18px] border border-white/12 shadow-[0_28px_80px_rgba(0,0,0,0.55)]"
        >
          <!-- ==================== P01 COVER ==================== -->
          <section class="ar-screen ar-screen-gold" data-ar-screen="ar-p01">
            <div class="ar-meta">
              <span class="ar-brand-tag">LEAGUEKIT</span>
              <span class="ar-num">{{ report.year }} 海斗年度典藏 · 01 / 13</span>
            </div>

            <div v-if="report.coverChamp?.splashUrl" class="ar-splash">
              <img
                :src="imgSrc(report.coverChamp.splashUrl)"
                :data-orig-url="report.coverChamp.splashUrl"
                :alt="report.coverChamp.name"
              />
              <div class="ar-splash-veil" />
              <div class="ar-splash-line" />
            </div>

            <div class="ar-kicker">{{ report.year }}.01.01 – 12.31 · KIWI EDITION</div>
            <h1
              class="ar-serif"
              style="font-size: 36px; font-weight: 800; line-height: 1.12; margin: 0"
            >
              {{ report.gameName || "召唤师" }}
            </h1>
            <div style="font-size: 12.5px; color: var(--ar-text-2); margin-top: 6px">
              <span v-if="displayTagLine" class="ar-num">{{ displayTagLine }} · </span>
              统计区间内共战 <strong class="ar-gold ar-num">{{ report.overview.games }}</strong> 场海克斯大乱斗 ·
              累计 <strong class="ar-num">{{ report.overview.totalHours }}</strong> 小时
            </div>

            <div
              v-if="report.overview.lowSample"
              style="
                margin-top: 10px;
                padding: 7px 10px;
                border-radius: 8px;
                background: rgba(184, 134, 42, 0.1);
                border: 1px dashed rgba(184, 134, 42, 0.35);
                font-size: 11px;
                color: var(--ar-gold);
              "
            >
              ※ 当前年度有效海斗样本较少（{{ report.overview.games }} 场），部分高阶统计已自动精简呈现。
            </div>

            <div class="ar-kpi-3">
              <div class="ar-kpi-box">
                <div class="ar-kpi-lbl">海斗环境分 · 非官方</div>
                <div class="ar-kpi-val ar-gold ar-num">
                  {{ report.mmr.estimatedScore !== null ? report.mmr.estimatedScore.toLocaleString() : "—" }}
                </div>
              </div>
              <div class="ar-kpi-box">
                <div class="ar-kpi-lbl">年度胜率</div>
                <div class="ar-kpi-val ar-num">
                  {{ report.overview.winRate }}<span class="ar-kpi-unit">%</span>
                </div>
              </div>
              <div class="ar-kpi-box">
                <div class="ar-kpi-lbl">{{ report.overview.penta > 0 ? "五杀时刻" : "最长连胜" }}</div>
                <div class="ar-kpi-val ar-num">
                  {{ report.overview.penta > 0 ? report.overview.penta : report.overview.maxWinStreak
                  }}<span class="ar-kpi-unit">{{ report.overview.penta > 0 ? "次" : "连胜" }}</span>
                </div>
              </div>
            </div>

            <div class="ar-footer">
              <span><strong>LeagueKit</strong> · {{ report.gameName }}</span>
              <span class="ar-num">{{ report.overview.dateRange }}</span>
            </div>
          </section>

          <!-- ==================== P02 RHYTHM ==================== -->
          <section class="ar-screen" data-ar-screen="ar-p02">
            <div class="ar-meta">
              <span class="ar-brand-tag">RHYTHM</span>
              <span class="ar-num">02 / 13</span>
            </div>
            <div class="ar-kicker">最后一把定律</div>
            <h2 class="ar-h2">
              嘴上说着最后一把<br />其实 <span class="ar-gold ar-num">{{ report.rhythm.endOnWinPct }}%</span> 赢了才停
            </h2>
            <p class="ar-lead">
              全年 <span class="ar-num">{{ report.rhythm.sessionCount }}</span> 次上线开黑里，有
              <strong class="ar-gold ar-num">{{ report.rhythm.stubbornWinSessions }} 次</strong>在连输两把以上后咬牙续战，直到赢下一局才肯下线。
            </p>

            <div class="ar-panel">
              <div style="display: flex; justify-content: space-between; align-items: center; margin-bottom: 8px">
                <span style="font-size: 11px; color: var(--ar-text-2); font-weight: 600">{{ report.year }} 月度出勤与胜率</span>
                <span style="font-size: 10px; color: var(--ar-text-3); display: flex; gap: 10px">
                  <span><i style="display: inline-block; width: 7px; height: 7px; border-radius: 2px; background: #0284c7; margin-right: 3px" />胜</span>
                  <span><i style="display: inline-block; width: 7px; height: 7px; border-radius: 2px; background: rgba(24, 24, 27, 0.14); margin-right: 3px" />负</span>
                  <span><i style="display: inline-block; width: 7px; height: 7px; border-radius: 2px; background: #d99b26; margin-right: 3px" />峰值月</span>
                </span>
              </div>
              <svg viewBox="0 0 366 178" style="width: 100%; display: block; overflow: visible">
                <defs>
                  <linearGradient id="arGoldBar" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="0%" stop-color="#EAB308" />
                    <stop offset="100%" stop-color="#B47B22" />
                  </linearGradient>
                  <linearGradient id="arBlueBar" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="0%" stop-color="#38BDF8" />
                    <stop offset="100%" stop-color="#0284C7" />
                  </linearGradient>
                </defs>
                <line x1="4" y1="144" x2="362" y2="144" stroke="rgba(24,24,27,0.12)" stroke-width="1" />
                <g v-for="b in monthlyBars" :key="b.month">
                  <template v-if="b.games === 0">
                    <rect
                      :x="b.x"
                      y="130"
                      width="18"
                      height="14"
                      rx="3"
                      fill="rgba(24,24,27,0.03)"
                      stroke="rgba(24,24,27,0.15)"
                      stroke-dasharray="2 2"
                    />
                    <text :x="b.cx" y="161" text-anchor="middle" fill="#78716C" font-size="9.5">{{ b.month }}月</text>
                    <text :x="b.cx" y="174" text-anchor="middle" fill="rgba(24,24,27,0.2)" font-size="8.5">—</text>
                  </template>
                  <template v-else>
                    <rect
                      :x="b.x"
                      :y="b.yTop"
                      width="18"
                      :height="b.totH"
                      rx="3.5"
                      :fill="b.isPeak ? 'rgba(184,134,42,0.25)' : 'rgba(24,24,27,0.12)'"
                    />
                    <rect
                      :x="b.x"
                      :y="b.yWin"
                      width="18"
                      :height="b.winH"
                      rx="3.5"
                      :fill="b.isPeak ? 'url(#arGoldBar)' : 'url(#arBlueBar)'"
                    />
                    <text
                      :x="b.cx"
                      :y="b.yTop - 6"
                      text-anchor="middle"
                      :fill="b.isPeak ? '#A8741E' : '#18181B'"
                      :font-size="b.isPeak ? 11 : 9.5"
                      :font-weight="b.isPeak ? 700 : 600"
                    >
                      {{ b.games }}
                    </text>
                    <text
                      :x="b.cx"
                      y="161"
                      text-anchor="middle"
                      :fill="b.isPeak ? '#A8741E' : '#52525B'"
                      font-size="9.5"
                      :font-weight="b.isPeak ? 700 : 400"
                    >
                      {{ b.month }}月
                    </text>
                    <text
                      :x="b.cx"
                      y="174"
                      text-anchor="middle"
                      :fill="b.isPeak ? '#A8741E' : '#78716C'"
                      font-size="8.5"
                    >
                      {{ b.wrRound }}%
                    </text>
                  </template>
                </g>
              </svg>
            </div>

            <div
              class="ar-panel ar-panel-gold"
              style="display: flex; justify-content: space-between; align-items: center"
            >
              <div>
                <div style="font-size: 10.5px; color: var(--ar-text-3)">年度打得最猛的一天</div>
                <div class="ar-serif" style="font-size: 21px; font-weight: 800; margin-top: 2px">
                  {{ report.rhythm.busiestDay }}
                </div>
              </div>
              <div style="text-align: right">
                <div class="ar-num ar-gold" style="font-size: 22px; font-weight: 800">
                  {{ report.rhythm.busiestGames }} <span style="font-size: 12px; font-weight: 500">场</span>
                </div>
                <div class="ar-num" style="font-size: 11px; color: var(--ar-text-2)">
                  连续激战 {{ report.rhythm.busiestHours }} 小时
                </div>
              </div>
            </div>
            <div class="ar-footer">
              <span><strong>LeagueKit</strong> · {{ report.gameName }}</span>
              <span>OBSESSION</span>
            </div>
          </section>

          <!-- ==================== P03 MMR & MONTHLY FORM (OBSIDIAN FOIL INSERT) ==================== -->
          <section class="ar-screen ar-screen-obsidian" data-ar-screen="ar-p03">
            <div class="ar-meta">
              <span class="ar-brand-tag">LOBBY &amp; FORM · 黑曜鎏金插页</span>
              <span class="ar-num">03 / 13</span>
            </div>
            <div class="ar-kicker">对手段位与月度状态</div>
            <h2 class="ar-h2">
              <template v-if="report.mmr.estimatedScore !== null">
                对手约为<span class="ar-gold">{{ report.mmr.tierLabel }}</span>
              </template>
              <template v-else>
                对手段位样本不足
              </template>
            </h2>
            <p class="ar-lead">
              {{ report.year }} 年最近 {{ report.mmr.validKiwiGames }} 场有效海斗中，覆盖
              <strong class="ar-gold ar-num">{{ report.mmr.coveredGames }} 场</strong>，
              {{ report.mmr.rankedAnchors }}/{{ report.mmr.totalOpponents }} 名不同对手有可用段位。
              <template v-if="report.mmr.available">
                中间 50% 的分值为 {{ report.mmr.lowerQuartile }}–{{ report.mmr.upperQuartile }}。
              </template>
              <template v-else>{{ report.mmr.reason }}。</template>
              段位采自最近 7 天，含现季单双排 {{ report.mmr.soloAnchors }} 人、灵活排位 {{ report.mmr.flexAnchors }} 人和往季 {{ report.mmr.prevSeasonAnchors }} 人。
            </p>

            <div v-if="report.mmr.tierStepIndex !== null" class="ar-ruler">
              <div class="ar-ruler-ticks">
                <div
                  v-for="(_, idx) in rulerTiers"
                  :key="idx"
                  class="ar-tick"
                  :class="{
                    passed: idx < report.mmr.tierStepIndex,
                    current: idx === report.mmr.tierStepIndex,
                  }"
                />
              </div>
              <div class="ar-ruler-labels">
                <span
                  v-for="(lbl, idx) in rulerTiers"
                  :key="lbl"
                  :class="{ 'ar-gold': idx === report.mmr.tierStepIndex }"
                  :style="idx === report.mmr.tierStepIndex ? 'font-weight: 700' : ''"
                >
                  {{ lbl }}
                </span>
              </div>
            </div>

            <div style="display: flex; align-items: baseline; justify-content: space-between; margin: 6px 0 4px">
              <div class="ar-num" style="font-size: 46px; font-weight: 800; color: #fff; line-height: 1">
                {{ report.mmr.estimatedScore !== null ? report.mmr.estimatedScore.toLocaleString() : (report.overview.avgScore ?? "—") }}
              </div>
              <div style="text-align: right">
                <div style="font-size: 11px; color: rgba(255, 255, 255, 0.48)">
                  {{ report.mmr.estimatedScore !== null ? "海斗环境分 · 非官方" : "年度场均 v3 评分" }}
                </div>
                <div style="font-size: 13.5px; font-weight: 700; color: #f5c97a">
                  {{ report.mmr.tierLabel ?? "样本不足" }} · 均分 {{ report.overview.avgScore ?? "—" }}
                </div>
              </div>
            </div>

            <div v-if="formTrend.nodes.length > 0" class="ar-panel" style="margin-top: 16px">
              <div style="display: flex; justify-content: space-between; margin-bottom: 6px">
                <span style="font-size: 11px; color: rgba(255, 255, 255, 0.72); font-weight: 600">
                  {{ report.year }} 月度竞技状态走势（LeagueKit v3 均分）
                </span>
                <span v-if="report.mmr.bestFormMonth" class="ar-num" style="font-size: 10px; color: #f5c97a">
                  巅峰 {{ report.mmr.bestFormMonth }}月 · {{ report.mmr.bestFormScore }}
                </span>
              </div>
              <svg viewBox="0 0 356 118" style="width: 100%; display: block">
                <defs>
                  <linearGradient id="arFormArea" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="0%" stop-color="#F5C97A" stop-opacity="0.28" />
                    <stop offset="100%" stop-color="#F5C97A" stop-opacity="0" />
                  </linearGradient>
                </defs>
                <line x1="22" :y1="formTrend.baselineY" x2="334" :y2="formTrend.baselineY" stroke="rgba(255,255,255,0.10)" />
                <polygon v-if="formTrend.area" :points="formTrend.area" fill="url(#arFormArea)" />
                <polyline
                  v-if="formTrend.nodes.length >= 2"
                  :points="formTrend.poly"
                  fill="none"
                  stroke="#F5C97A"
                  stroke-width="2"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
                <g v-for="n in formTrend.nodes" :key="n.month">
                  <circle :cx="n.x" :cy="n.y" :r="n.isPeak ? 8 : 6" :fill="n.isPeak ? '#F5C97A' : '#38BDF8'" opacity="0.18" />
                  <circle
                    :cx="n.x"
                    :cy="n.y"
                    :r="n.isPeak ? 4.2 : 3.2"
                    :fill="n.isPeak ? '#F5C97A' : '#38BDF8'"
                    stroke="#101013"
                    stroke-width="1.5"
                  />
                  <text
                    :x="n.x"
                    :y="n.y < 36 ? n.y + 16 : n.y - 11"
                    text-anchor="middle"
                    :fill="n.isPeak ? '#F5C97A' : '#7DD3FC'"
                    font-size="10"
                    font-weight="700"
                  >
                    {{ n.score.toFixed(2) }}
                  </text>
                  <text :x="n.x" y="112" text-anchor="middle" fill="rgba(255,255,255,0.48)" font-size="9.5">
                    {{ n.month }}月
                  </text>
                </g>
              </svg>
            </div>
            <div class="ar-footer">
              <span><strong>LeagueKit</strong> · 100% 本地 v3 评分引擎</span>
              <span>FORM &amp; LOBBY</span>
            </div>
          </section>

          <!-- ==================== P04 24H CLOCK & DEAD TIME ==================== -->
          <section class="ar-screen ar-screen-purple" data-ar-screen="ar-p04">
            <div class="ar-meta">
              <span class="ar-brand-tag">BIOLOGICAL CLOCK</span>
              <span class="ar-num">04 / 13</span>
            </div>
            <div class="ar-kicker">出没时间图谱</div>
            <h2 class="ar-h2">
              你最常在 <span class="ar-gold ar-num">{{ report.schedule.peakHour }}</span> 点开局
            </h2>
            <p class="ar-lead">
              零点到清晨五点的深夜档，依然打了
              <strong class="ar-purple ar-num">{{ report.schedule.lateNightGames }}</strong> 场——嚎哭深渊不眠夜。
            </p>

            <div style="margin: 14px 0 6px">
              <svg viewBox="0 0 280 280" style="width: 244px; height: 244px; display: block; margin: 0 auto">
                <circle cx="140" cy="140" r="51" fill="rgba(255,255,255,0.68)" stroke="rgba(24,24,27,0.12)" stroke-dasharray="2 4" />
                <circle cx="140" cy="140" r="122" fill="none" stroke="rgba(24,24,27,0.06)" />
                <line
                  v-for="cb in clockBars"
                  :key="cb.h"
                  :x1="cb.x1"
                  :y1="cb.y1"
                  :x2="cb.x2"
                  :y2="cb.y2"
                  :stroke="cb.stroke"
                  :stroke-width="cb.sw"
                  stroke-linecap="round"
                />
                <text x="140" y="98" text-anchor="middle" fill="#78716C" font-size="9">00</text>
                <text x="182" y="143" text-anchor="middle" fill="#78716C" font-size="9">06</text>
                <text x="140" y="188" text-anchor="middle" fill="#78716C" font-size="9">12</text>
                <text x="98" y="143" text-anchor="middle" fill="#78716C" font-size="9">18</text>
                <text x="140" y="149" text-anchor="middle" fill="#A8741E" font-size="40" font-weight="800">
                  {{ String(report.schedule.peakHour).padStart(2, "0") }}
                </text>
                <text x="140" y="167" text-anchor="middle" fill="#52525B" font-size="10.5">
                  点 · {{ report.schedule.peakHourGames }} 场
                </text>
              </svg>
            </div>

            <div class="ar-list">
              <div class="ar-list-row">
                <span class="ar-list-k">手感最顺的一天</span>
                <span class="ar-list-v ar-num">
                  {{ report.schedule.bestWeekday }} · <span class="ar-emerald">{{ report.schedule.bestWeekdayWr }}%</span>
                </span>
              </div>
              <div v-if="report.schedule.latestWin" class="ar-list-row">
                <span class="ar-list-k">熬得最晚的一场胜局</span>
                <span class="ar-list-v ar-num">
                  凌晨 {{ report.schedule.latestWin.timeStr }} · {{ report.schedule.latestWin.champName }}
                  {{ report.schedule.latestWin.kda }}
                </span>
              </div>
              <div class="ar-list-row">
                <span class="ar-list-k">在泉水看黑白屏</span>
                <span class="ar-list-v ar-num">
                  <span class="ar-rose">{{ report.schedule.deadHours }} 小时</span>
                  <span class="ar-list-sub">够看 {{ report.schedule.deadMovies }} 部电影</span>
                </span>
              </div>
            </div>
            <div class="ar-footer">
              <span><strong>LeagueKit</strong> · {{ report.gameName }}</span>
              <span>SCHEDULE</span>
            </div>
          </section>

          <!-- ==================== P05 MAIN CHAMP + WINRATE CONTRAST (+ AVG SCORE) ==================== -->
          <section v-if="report.champs.top" class="ar-screen ar-screen-gold" data-ar-screen="ar-p05">
            <div class="ar-meta">
              <span class="ar-brand-tag">SIGNATURE · 独家反差</span>
              <span class="ar-num">05 / 13</span>
            </div>

            <div v-if="report.champs.top.champ.splashUrl" class="ar-splash compact">
              <img
                :src="imgSrc(report.champs.top.champ.splashUrl)"
                :data-orig-url="report.champs.top.champ.splashUrl"
                :alt="report.champs.top.champ.name"
              />
              <div class="ar-splash-veil" />
              <div class="ar-splash-line" />
            </div>

            <div class="ar-kicker">{{ report.champs.headlineKicker }}</div>
            <h2 class="ar-h2">
              头号本命 · <span class="ar-gold">{{ report.champs.top.champ.name }}</span>
            </h2>
            <p class="ar-lead">
              最强一局 <strong class="ar-num" style="color: var(--ar-text)">{{ report.champs.top.bestKda }}</strong>
              <span v-if="report.champs.top.bestDate">（{{ report.champs.top.bestDate }}）</span>
              <template v-if="report.champs.top.bestScore">
                ，单局评分 <strong class="ar-gold ar-num">{{ report.champs.top.bestScore }}</strong>
              </template>
              。
            </p>

            <div v-if="report.champs.top.topAugments.length > 0" class="ar-mini-aug-grid">
              <div
                v-for="a in report.champs.top.topAugments"
                :key="a.id"
                class="ar-mini-aug"
                :class="augRarityCls(a.level)"
              >
                <img :src="imgSrc(a.iconUrl)" :data-orig-url="a.iconUrl" :alt="a.name" />
                <div style="min-width: 0">
                  <div class="ar-mini-aug-nm">{{ a.name }}</div>
                  <div class="ar-mini-aug-cnt ar-num">{{ a.games }} 次</div>
                </div>
              </div>
            </div>

            <div class="ar-contrast-grid" :style="report.champs.carry ? '' : 'grid-template-columns:1fr'">
              <div class="ar-contrast-card fav">
                <div class="ar-gold" style="font-size: 10px; font-weight: 700">
                  {{ report.champs.sameAsCarry ? "♥ 双向奔赴 · 最爱且最强" : "♥ 心头好 · 出场最多" }}
                </div>
                <div class="ar-c-head">
                  <img
                    :src="imgSrc(report.champs.top.champ.iconUrl)"
                    :data-orig-url="report.champs.top.champ.iconUrl"
                    :alt="report.champs.top.champ.name"
                  />
                  <div>
                    <div style="font-size: 14px; font-weight: 700">{{ report.champs.top.champ.name }}</div>
                    <div class="ar-muted ar-num" style="font-size: 10.5px">出场 {{ report.champs.top.games }} 场</div>
                  </div>
                </div>
                <div class="ar-gold ar-num" style="font-size: 26px; font-weight: 800; line-height: 1.05">
                  {{ report.champs.top.winRate }}%
                </div>
                <div class="ar-c-metrics">
                  <div>
                    <div style="font-size: 9.5px; color: var(--ar-text-3)">场均 KDA</div>
                    <div class="ar-num" style="font-size: 13px; font-weight: 800">{{ report.champs.top.avgKda }}</div>
                  </div>
                  <div>
                    <div style="font-size: 9.5px; color: var(--ar-text-3)">场均评分</div>
                    <div class="ar-gold ar-num" style="font-size: 13px; font-weight: 800">
                      {{ report.champs.top.avgScore ?? "—" }}
                    </div>
                  </div>
                </div>
              </div>

              <div v-if="report.champs.carry" class="ar-contrast-card carry">
                <div class="ar-emerald" style="font-size: 10px; font-weight: 700">★ 隐藏大腿 · 上分密码</div>
                <div class="ar-c-head">
                  <img
                    :src="imgSrc(report.champs.carry.champ.iconUrl)"
                    :data-orig-url="report.champs.carry.champ.iconUrl"
                    :alt="report.champs.carry.champ.name"
                  />
                  <div>
                    <div style="font-size: 14px; font-weight: 700">{{ report.champs.carry.champ.name }}</div>
                    <div class="ar-muted ar-num" style="font-size: 10.5px">出场 {{ report.champs.carry.games }} 场</div>
                  </div>
                </div>
                <div class="ar-emerald ar-num" style="font-size: 26px; font-weight: 800; line-height: 1.05">
                  {{ report.champs.carry.winRate }}%
                </div>
                <div class="ar-c-metrics">
                  <div>
                    <div style="font-size: 9.5px; color: var(--ar-text-3)">场均 KDA</div>
                    <div class="ar-num" style="font-size: 13px; font-weight: 800">{{ report.champs.carry.avgKda }}</div>
                  </div>
                  <div>
                    <div style="font-size: 9.5px; color: var(--ar-text-3)">场均评分</div>
                    <div class="ar-emerald ar-num" style="font-size: 13px; font-weight: 800">
                      {{ report.champs.carry.avgScore ?? "—" }}
                    </div>
                  </div>
                </div>
              </div>
            </div>

            <div v-if="report.champs.trap" class="ar-trap-banner">
              <img
                :src="imgSrc(report.champs.trap.champ.iconUrl)"
                :data-orig-url="report.champs.trap.champ.iconUrl"
                :alt="report.champs.trap.champ.name"
              />
              <div style="flex: 1">
                <div class="ar-rose ar-num" style="font-size: 11px; font-weight: 700">
                  年度执念陷阱 · {{ report.champs.trap.champ.name }}（{{ report.champs.trap.games }} 场
                  {{ report.champs.trap.winRate }}% · 均分 {{ report.champs.trap.avgScore ?? "—" }}）
                </div>
                <div style="font-size: 11px; color: var(--ar-text-2); margin-top: 1px">
                  胜率偏低仍不改热爱，下次随到建议深呼吸三秒再锁。
                </div>
              </div>
            </div>

            <div class="ar-footer">
              <span><strong>LeagueKit</strong> · 收缩胜率 + 均分口径（≥{{ report.champs.minSampleThreshold }} 场）</span>
              <span>CHAMPION</span>
            </div>
          </section>

          <!-- ==================== P06 AUGMENTS ==================== -->
          <section v-if="report.augments.favorite" class="ar-screen" data-ar-screen="ar-p06">
            <div class="ar-meta">
              <span class="ar-brand-tag">HEXTECH AUGMENTS</span>
              <span class="ar-num">06 / 13</span>
            </div>
            <div class="ar-kicker">强化偏爱图鉴</div>
            <h2 class="ar-h2">
              看到「<span class="ar-gold">{{ report.augments.favorite.name }}</span>」<br />你就走不动道
            </h2>

            <div class="ar-aug-hero">
              <img
                :src="imgSrc(report.augments.favorite.iconUrl)"
                :data-orig-url="report.augments.favorite.iconUrl"
                :alt="report.augments.favorite.name"
              />
            </div>

            <div style="display: flex; justify-content: center; gap: 42px; text-align: center">
              <div>
                <div class="ar-kpi-lbl">全年选用</div>
                <div class="ar-num" style="font-size: 26px; font-weight: 800">
                  {{ report.augments.favorite.games }}<span class="ar-kpi-unit">次</span>
                </div>
              </div>
              <div>
                <div class="ar-kpi-lbl">拿下胜率</div>
                <div class="ar-num ar-gold" style="font-size: 26px; font-weight: 800">
                  {{ report.augments.favorite.winRate }}<span class="ar-kpi-unit">%</span>
                </div>
              </div>
            </div>

            <div class="ar-tier-bar">
              <div style="background: #9333ea" :style="{ width: report.augments.prismaticPct + '%' }" />
              <div style="background: #d99b26" :style="{ width: report.augments.goldPct + '%' }" />
              <div style="background: #94a3b8" :style="{ width: report.augments.silverPct + '%' }" />
            </div>
            <div class="ar-num" style="display: flex; justify-content: space-between; font-size: 10.5px; color: var(--ar-text-2)">
              <span><span class="ar-purple">●</span> 棱彩 {{ report.augments.prismaticPct }}%</span>
              <span><span class="ar-gold">●</span> 黄金 {{ report.augments.goldPct }}%</span>
              <span><span style="color: #64748b">●</span> 白银 {{ report.augments.silverPct }}%</span>
            </div>

            <div v-if="report.augments.best.length > 0" class="ar-aug-cols">
              <div>
                <div class="ar-emerald" style="font-size: 11px; font-weight: 700; margin-bottom: 8px">拿到基本就稳</div>
                <div v-for="a in report.augments.best" :key="'b-' + a.id" class="ar-aug-row">
                  <div class="ar-aug-ico" :class="augRarityCls(a.level)">
                    <img :src="imgSrc(a.iconUrl)" :data-orig-url="a.iconUrl" :alt="a.name" />
                  </div>
                  <div>
                    <div style="font-size: 11.5px; font-weight: 600">{{ a.name }}</div>
                    <div class="ar-num ar-muted" style="font-size: 10.5px">
                      <span class="ar-emerald">{{ Math.round(a.winRate) }}%</span> · {{ a.games }} 次
                    </div>
                  </div>
                </div>
              </div>
              <div>
                <div class="ar-rose" style="font-size: 11px; font-weight: 700; margin-bottom: 8px">拿到经常不好赢</div>
                <div v-for="a in report.augments.worst" :key="'w-' + a.id" class="ar-aug-row">
                  <div class="ar-aug-ico" :class="augRarityCls(a.level)">
                    <img :src="imgSrc(a.iconUrl)" :data-orig-url="a.iconUrl" :alt="a.name" />
                  </div>
                  <div>
                    <div style="font-size: 11.5px; font-weight: 600">{{ a.name }}</div>
                    <div class="ar-num ar-muted" style="font-size: 10.5px">
                      <span class="ar-rose">{{ Math.round(a.winRate) }}%</span> · {{ a.games }} 次
                    </div>
                  </div>
                </div>
              </div>
            </div>
            <div class="ar-footer">
              <span><strong>LeagueKit</strong> · 101 符文库（≥{{ report.augments.minSampleThreshold }} 次）</span>
              <span>AUGMENTS</span>
            </div>
          </section>

          <!-- ==================== P07 PLAYSTYLE & ITEMS ==================== -->
          <section class="ar-screen ar-screen-sky" data-ar-screen="ar-p07">
            <div class="ar-meta">
              <span class="ar-brand-tag">PLAYSTYLE</span>
              <span class="ar-num">07 / 13</span>
            </div>
            <div class="ar-kicker">你的海斗人格</div>
            <h2 class="ar-h2" style="font-size: 30px">{{ report.playstyle.personaTitle }}</h2>
            <p class="ar-lead">{{ report.playstyle.personaSubtitle }}</p>

            <div class="ar-panel" :class="spotlightPanelCls(report.playstyle.spotlight.mode)">
              <div
                style="
                  font-size: 11.5px;
                  color: var(--ar-text-2);
                  margin-bottom: 10px;
                  display: flex;
                  align-items: center;
                  justify-content: space-between;
                  gap: 6px;
                "
              >
                <span>
                  <template
                    v-if="
                      report.playstyle.spotlight.mode === 'hs' &&
                      report.playstyle.spotlight.sampleGames > 0 &&
                      report.playstyle.spotlight.sampleGames < report.overview.games
                    "
                  >
                    有奶盾记录的 {{ report.playstyle.spotlight.sampleGames }} 场里
                  </template>
                  <template v-else>{{ report.overview.games }} 场里</template>
                  <strong class="ar-num" style="color: var(--ar-text)">{{ report.playstyle.spotlight.games }}</strong>
                  场{{ report.playstyle.spotlight.titleSuffix }}
                </span>
                <span
                  v-if="report.playstyle.spotlight.compareBadge"
                  class="ar-role-pill"
                  :class="report.playstyle.spotlight.accent"
                  style="margin-left: 0"
                >
                  {{ report.playstyle.spotlight.compareBadge }}
                </span>
              </div>
              <div style="display: flex; justify-content: space-between; font-size: 11.5px; margin-bottom: 4px">
                <span class="ar-muted">{{ report.playstyle.spotlight.metricLabel }}</span>
                <strong class="ar-num" :class="spotlightTextCls(report.playstyle.spotlight.accent)">
                  <template v-if="report.playstyle.spotlight.games > 0">
                    {{ report.playstyle.spotlight.winRate }}%<template
                      v-if="Math.round((report.playstyle.spotlight.winRate - report.overview.winRate) * 10) >= 10"
                    >
                      (+{{ (report.playstyle.spotlight.winRate - report.overview.winRate).toFixed(1) }}%)
                    </template>
                  </template>
                  <template v-else>暂无单局登顶</template>
                </strong>
              </div>
              <div style="height: 6px; background: var(--ar-hairline); border-radius: 99px; overflow: hidden; margin-bottom: 10px">
                <div
                  style="height: 100%"
                  :style="{
                    background: spotlightBarBg(report.playstyle.spotlight.accent),
                    width:
                      (report.playstyle.spotlight.games > 0
                        ? Math.min(100, report.playstyle.spotlight.winRate)
                        : 0) + '%',
                  }"
                />
              </div>
              <div style="display: flex; justify-content: space-between; font-size: 11.5px; margin-bottom: 4px">
                <span class="ar-muted">年度平均胜率</span>
                <strong class="ar-num">{{ report.overview.winRate }}%</strong>
              </div>
              <div style="height: 6px; background: var(--ar-hairline); border-radius: 99px; overflow: hidden">
                <div
                  style="height: 100%; background: var(--ar-text-3); opacity: 0.55"
                  :style="{ width: Math.min(100, report.overview.winRate) + '%' }"
                />
              </div>
            </div>

            <div v-if="report.playstyle.roles && report.playstyle.roles.length > 0" class="ar-panel">
              <div
                style="
                  display: flex;
                  justify-content: space-between;
                  font-size: 11px;
                  color: var(--ar-text-3);
                  margin-bottom: 4px;
                "
              >
                <span>定位真实战绩（v3 引擎同源）</span>
                <span>胜率 · 均分</span>
              </div>
              <div v-for="r in report.playstyle.roles" :key="r.role" class="ar-role-row">
                <div class="ar-role-top">
                  <span>
                    <strong style="color: var(--ar-text)">{{ r.role }}</strong>
                    <span class="ar-muted ar-num"> {{ r.games }}场 · {{ r.sharePct }}%</span>
                    <span v-if="r.tag" class="ar-role-pill" :class="r.tagTone || 'gold'">{{ r.tag }}</span>
                  </span>
                  <span class="ar-num" style="white-space: nowrap">
                    <strong :class="roleWrCls(r.tagTone)">{{ r.winRate }}%</strong>
                    <span class="ar-muted"> · </span>
                    <strong class="ar-gold">{{ r.avgScore.toFixed(2) }}</strong>
                  </span>
                </div>
                <div class="ar-role-track">
                  <div
                    class="ar-role-fill"
                    :style="{ width: Math.max(2, Math.min(100, r.sharePct)) + '%', background: roleBarColor(r.role) }"
                  />
                </div>
                <div class="ar-role-sub">
                  <span class="ar-num" style="flex-shrink: 0">{{ r.primaryMetricText }}</span>
                  <span
                    style="min-width: 0; text-align: right; white-space: nowrap; overflow: hidden; text-overflow: ellipsis"
                  >
                    {{ r.topChamps.join(" / ") }}
                  </span>
                </div>
              </div>
              <div v-if="hasLowSampleRole" class="ar-role-footnote">
                注：不足 {{ roleTagMinGames }} 场的定位仅计入全量分布，不参与胜率标签评定。
              </div>
            </div>
            <div v-else class="ar-panel">
              <div style="font-size: 11px; color: var(--ar-text-3); margin-bottom: 6px">和同场玩家相比（零轴为同场均值）</div>
              <div
                v-for="row in [
                  { lbl: '输出', pct: report.playstyle.relDmgPct },
                  { lbl: '承伤', pct: report.playstyle.relTankPct },
                  { lbl: '阵亡', pct: report.playstyle.relDeathPct },
                ]"
                :key="row.lbl"
                class="ar-dev-row"
              >
                <div style="font-size: 11.5px; color: var(--ar-text-2)">{{ row.lbl }}</div>
                <div class="ar-dev-track">
                  <div class="ar-dev-axis" />
                  <div
                    :class="row.pct >= 0 ? 'ar-dev-pos' : 'ar-dev-neg'"
                    :style="{ width: Math.min(46, Math.abs(row.pct) * 2.1) + '%' }"
                  />
                </div>
                <div
                  class="ar-num"
                  style="text-align: right; font-size: 11.5px; font-weight: 700"
                  :class="row.pct >= 0 ? 'ar-emerald' : 'ar-sky'"
                >
                  {{ row.pct >= 0 ? "+" + row.pct : row.pct }}%
                </div>
              </div>
            </div>

            <div v-if="report.playstyle.topItems.length > 0" style="margin-top: 16px">
              <div style="font-size: 11px; color: var(--ar-text-3)">年度最常出的神装</div>
              <div class="ar-items-row">
                <div v-for="it in report.playstyle.topItems" :key="it.id" class="ar-item-chip" :title="it.name">
                  <img :src="imgSrc(it.iconUrl)" :data-orig-url="it.iconUrl" :alt="it.name" />
                  <div class="ar-num" style="font-size: 11.5px; font-weight: 700">{{ it.winRate }}%</div>
                  <div class="ar-num ar-muted" style="font-size: 9.5px">{{ it.games }}场</div>
                </div>
              </div>
            </div>
            <div class="ar-footer">
              <span><strong>LeagueKit</strong> · {{ report.gameName }}</span>
              <span>PLAYSTYLE</span>
            </div>
          </section>

          <!-- ==================== P08 QUIRK DOSSIER (OBSIDIAN CONTRAST ARCHIVE) ==================== -->
          <section v-if="report.quirks.entries.length > 0" class="ar-screen ar-screen-dossier" data-ar-screen="ar-p08">
            <div class="ar-meta" style="margin-bottom: 14px">
              <span class="ar-brand-tag">QUIRK DOSSIER · 独家诊断</span>
              <span class="ar-num">08 / 13</span>
            </div>
            <div class="ar-dossier-card">
              <div class="ar-dossier-stamp">{{ report.quirks.stamp }}</div>
              <div style="font-size: 10px; letter-spacing: 0.12em; color: rgba(255, 255, 255, 0.44); font-weight: 700; margin-bottom: 4px">
                LEAGUEKIT · {{ report.year }} 海斗怪癖诊断书
              </div>
              <div class="ar-serif" style="font-size: 23px; font-weight: 800; line-height: 1.25; white-space: pre-line">
                {{ report.quirks.headline }}
              </div>
              <div style="font-size: 11.5px; color: rgba(255, 255, 255, 0.58); margin-top: 4px">
                基于本机全量对局的 10 秒战后复盘引擎自动汇总
              </div>

              <div v-for="(entry, idx) in report.quirks.entries" :key="idx" class="ar-rx-item">
                <div style="display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-bottom: 4px">
                  <span class="ar-rx-badge" :class="entry.tone">{{ entry.badge }}</span>
                  <span class="ar-num" style="font-size: 12.5px; font-weight: 800; color: #fff">{{ entry.statText }}</span>
                </div>
                <div style="font-size: 12px; color: rgba(255, 255, 255, 0.72); line-height: 1.55">{{ entry.copy }}</div>
              </div>

              <div
                style="
                  margin-top: 16px;
                  padding-top: 10px;
                  border-top: 1px solid rgba(255, 255, 255, 0.12);
                  display: flex;
                  justify-content: space-between;
                  font-size: 10px;
                  color: rgba(255, 255, 255, 0.42);
                "
              >
                <span>诊断引擎：LeagueKit analytics.rs</span>
                <span class="ar-num">样本：{{ report.overview.games }} 场海斗</span>
              </div>
            </div>
          </section>

          <!-- ==================== P09 SINGLE MATCH HALL OF FAME ==================== -->
          <section class="ar-screen ar-screen-gold" data-ar-screen="ar-p09">
            <div class="ar-meta">
              <span class="ar-brand-tag">HALL OF FAME</span>
              <span class="ar-num">09 / 13</span>
            </div>

            <div v-if="report.highlights.bestGame?.champ.splashUrl" class="ar-splash compact">
              <img
                :src="imgSrc(report.highlights.bestGame.champ.splashUrl)"
                :data-orig-url="report.highlights.bestGame.champ.splashUrl"
                :alt="report.highlights.bestGame.champ.name"
              />
              <div class="ar-splash-veil" />
              <div class="ar-splash-line" />
            </div>

            <div class="ar-kicker">{{ report.year }} 年度封神一战</div>
            <template v-if="report.highlights.bestGame">
              <div class="ar-num" style="font-size: 42px; font-weight: 800; line-height: 1.05; letter-spacing: -0.02em">
                {{ report.highlights.bestGame.kda }}
              </div>
              <div style="display: flex; justify-content: space-between; align-items: center; margin-top: 8px; font-size: 12px">
                <span class="ar-muted">
                  最高分一局 · <strong style="color: var(--ar-text)">{{ report.highlights.bestGame.champ.name }}</strong> ·
                  {{ report.highlights.bestGame.date }}
                </span>
                <span class="ar-gold ar-num" style="font-weight: 700">
                  {{ report.highlights.bestGame.win ? "获胜" : "惜败" }} · 评分 {{ report.highlights.bestGame.score }}
                </span>
              </div>
            </template>

            <div class="ar-list" style="margin-top: 18px">
              <div v-if="report.highlights.maxKills" class="ar-list-row">
                <span class="ar-list-k">
                  单局最多击杀
                  <span class="ar-list-sub">{{ report.highlights.maxKills.champName }} · {{ report.highlights.maxKills.date }}</span>
                </span>
                <span class="ar-list-v ar-gold ar-num">{{ report.highlights.maxKills.displayValue }}</span>
              </div>
              <div v-if="report.highlights.maxDmg" class="ar-list-row">
                <span class="ar-list-k">
                  单局最高伤害
                  <span class="ar-list-sub">{{ report.highlights.maxDmg.champName }} · {{ report.highlights.maxDmg.date }}</span>
                </span>
                <span class="ar-list-v ar-num">{{ report.highlights.maxDmg.displayValue }}</span>
              </div>
              <div v-if="report.highlights.maxTank" class="ar-list-row">
                <span class="ar-list-k">
                  单局最高承伤
                  <span class="ar-list-sub">{{ report.highlights.maxTank.champName }} · {{ report.highlights.maxTank.date }}</span>
                </span>
                <span class="ar-list-v ar-num">{{ report.highlights.maxTank.displayValue }}</span>
              </div>
              <div v-if="report.highlights.maxAssists" class="ar-list-row">
                <span class="ar-list-k">
                  单局最多助攻
                  <span class="ar-list-sub">{{ report.highlights.maxAssists.champName }} · {{ report.highlights.maxAssists.date }}</span>
                </span>
                <span class="ar-list-v ar-num">{{ report.highlights.maxAssists.displayValue }}</span>
              </div>
              <div v-if="report.highlights.maxAllyHs" class="ar-list-row">
                <span class="ar-list-k">
                  单局最高奶盾
                  <span class="ar-list-sub">{{ report.highlights.maxAllyHs.champName }} · {{ report.highlights.maxAllyHs.date }}</span>
                </span>
                <span class="ar-list-v ar-emerald ar-num">{{ report.highlights.maxAllyHs.displayValue }}</span>
              </div>
              <div v-if="report.highlights.maxTurret" class="ar-list-row">
                <span class="ar-list-k">
                  单局拆塔狂魔
                  <span class="ar-list-sub">{{ report.highlights.maxTurret.champName }} · {{ report.highlights.maxTurret.date }}</span>
                </span>
                <span class="ar-list-v ar-num">{{ report.highlights.maxTurret.displayValue }}</span>
              </div>
            </div>
            <div class="ar-footer">
              <span><strong>LeagueKit</strong> · 单局高光档案馆</span>
              <span>HIGHLIGHTS</span>
            </div>
          </section>

          <!-- ==================== P10 CLUTCH MOMENTS & LIMITS ==================== -->
          <section class="ar-screen ar-screen-clutch" data-ar-screen="ar-p10">
            <div class="ar-meta">
              <span class="ar-brand-tag">CLUTCH &amp; LIMITS</span>
              <span class="ar-num">10 / 13</span>
            </div>
            <div class="ar-kicker">名场面与操作极限</div>
            <h2 class="ar-h2">
              这一年，你留下的<br /><span class="ar-gold">名场面</span>与<span class="ar-rose">极限时刻</span>
            </h2>
            <p class="ar-lead">
              基于 SGP 扩展遥测统计（已覆盖 <strong class="ar-num">{{ report.clutch.upgradedGames }}</strong> /
              {{ report.clutch.totalGames }} 场）。
            </p>

            <div class="ar-limit-duo">
              <div class="ar-limit-hero">
                <div class="ar-gold" style="font-size: 10px; font-weight: 700">✦ 年度核爆一击</div>
                <div class="ar-num" style="font-size: 27px; font-weight: 800; line-height: 1.1; margin: 7px 0 4px">
                  {{ report.clutch.maxCrit ? Math.round(report.clutch.maxCrit.value).toLocaleString() : "—"
                  }}<span v-if="report.clutch.maxCrit" class="ar-gold" style="font-size: 11px; margin-left: 3px">暴击</span>
                </div>
                <div style="font-size: 10.5px; color: var(--ar-text-2)">
                  <template v-if="report.clutch.maxCrit">
                    {{ report.clutch.maxCrit.champName }} · {{ report.clutch.maxCrit.date }}
                  </template>
                  <template v-else>待扩展对局同步</template>
                </div>
              </div>

              <div class="ar-limit-hero immortal">
                <div class="ar-emerald" style="font-size: 10px; font-weight: 700">✦ 最长不死金身</div>
                <div class="ar-num" style="font-size: 27px; font-weight: 800; line-height: 1.1; margin: 7px 0 4px">
                  <template v-if="report.clutch.longestLifeSec > 0">
                    {{ formatSecMinSec(report.clutch.longestLifeSec).mins }}<span class="ar-emerald" style="font-size: 13px">分</span
                    >{{ formatSecMinSec(report.clutch.longestLifeSec).secs }}<span class="ar-emerald" style="font-size: 13px">秒</span>
                  </template>
                  <template v-else>—</template>
                </div>
                <div style="font-size: 10.5px; color: var(--ar-text-2)">
                  <template v-if="report.clutch.longestLifeChamp">
                    {{ report.clutch.longestLifeChamp }} · {{ report.clutch.longestLifeDate }}
                  </template>
                  <template v-else>单次最长不死存活</template>
                </div>
              </div>
            </div>

            <div class="ar-clutch-grid">
              <div class="ar-clutch-card c-rose">
                <div>
                  <div style="font-size: 12.5px; font-weight: 700">「丝血没死」</div>
                  <div class="ar-muted" style="font-size: 10.5px">个位数血量死里逃生</div>
                </div>
                <div class="ar-rose ar-num" style="margin-top: 10px; font-size: 26px; font-weight: 800; line-height: 1">
                  {{ report.clutch.survivedSingleDigitHp }} <span style="font-size: 12px; color: var(--ar-text-2)">次</span>
                </div>
                <div class="ar-muted" style="margin-top: 6px; padding-top: 6px; border-top: 1px solid var(--ar-hairline); font-size: 10px">
                  血皮奇迹 · 死神擦肩
                </div>
              </div>

              <div class="ar-clutch-card c-purple">
                <div>
                  <div style="font-size: 12.5px; font-weight: 700">「控不死的硬骨头」</div>
                  <div class="ar-muted" style="font-size: 10.5px">团战吃满 3 硬控仍存活</div>
                </div>
                <div class="ar-purple ar-num" style="margin-top: 10px; font-size: 26px; font-weight: 800; line-height: 1">
                  {{ report.clutch.survivedThreeImmobilizes }} <span style="font-size: 12px; color: var(--ar-text-2)">次</span>
                </div>
                <div class="ar-muted ar-num" style="margin-top: 6px; padding-top: 6px; border-top: 1px solid var(--ar-hairline); font-size: 10px">
                  单局最高 {{ report.clutch.maxThreeImmobilizesInGame }} 次
                </div>
              </div>

              <div class="ar-clutch-card c-sky">
                <div>
                  <div style="font-size: 12.5px; font-weight: 700">「问对面会不会」</div>
                  <div class="ar-muted" style="font-size: 10.5px">以少打多极限反杀</div>
                </div>
                <div class="ar-sky ar-num" style="margin-top: 10px; font-size: 26px; font-weight: 800; line-height: 1">
                  {{ report.clutch.outnumberedKills }} <span style="font-size: 12px; color: var(--ar-text-2)">次</span>
                </div>
                <div class="ar-muted ar-num" style="margin-top: 6px; padding-top: 6px; border-top: 1px solid var(--ar-hairline); font-size: 10px">
                  单局最高 {{ report.clutch.maxOutnumberedInGame }} 次
                </div>
              </div>

              <div class="ar-clutch-card c-gold">
                <div>
                  <div style="font-size: 12.5px; font-weight: 700">「赌上职业生涯的闪现」</div>
                  <div class="ar-muted" style="font-size: 10.5px">闪现进场斩获多杀</div>
                </div>
                <div class="ar-gold ar-num" style="margin-top: 10px; font-size: 26px; font-weight: 800; line-height: 1">
                  {{ report.clutch.multikillsAfterFlash }} <span style="font-size: 12px; color: var(--ar-text-2)">次</span>
                </div>
                <div class="ar-muted" style="margin-top: 6px; padding-top: 6px; border-top: 1px solid var(--ar-hairline); font-size: 10px">
                  激进开团 · 破局名场面
                </div>
              </div>
            </div>

            <div class="ar-footer">
              <span><strong>LeagueKit</strong> · SGP Challenges 实测口径</span>
              <span>CLUTCH</span>
            </div>
          </section>

          <!-- ==================== P11 SNOWBALL SPIRAL & KEYCAP WEAR ==================== -->
          <section class="ar-screen ar-screen-sky" data-ar-screen="ar-p11">
            <div class="ar-meta">
              <span class="ar-brand-tag">MECHANICS &amp; KEYCAPS</span>
              <span class="ar-num">11 / 13</span>
            </div>
            <div class="ar-kicker">雪球星图与键盘磨损</div>
            <div>
              <div style="font-size: 11px; color: var(--ar-text-3)">今年你一共砸中</div>
              <div class="ar-num" style="font-size: 40px; font-weight: 800; line-height: 1.08">
                {{ report.mechanics.snowballsHit.toLocaleString() }}
                <span class="ar-sky" style="font-size: 13px; font-weight: 600">
                  发雪球 · 场均 {{ report.mechanics.avgSnowballsPerGame }} 发
                </span>
              </div>
              <div v-if="report.mechanics.snowballsHit > 1200" style="font-size: 10px; color: var(--ar-text-3); margin-top: 2px">
                ※ 星图展示 1,200 颗代表星点，完整命中总数以顶部数字为准
              </div>
            </div>

            <div style="margin: 12px 0 6px">
              <canvas ref="spiralCanvasRef" style="display: block; margin: 0 auto" />
            </div>

            <div class="ar-kpi-3" style="margin-top: 8px">
              <div class="ar-kpi-box">
                <div class="ar-kpi-lbl">走位躲技能</div>
                <div class="ar-kpi-val ar-sky ar-num" style="font-size: 18px">
                  {{ report.mechanics.skillshotsDodged.toLocaleString() }}
                </div>
              </div>
              <div class="ar-kpi-box">
                <div class="ar-kpi-lbl">零阵亡团灭</div>
                <div class="ar-kpi-val ar-gold ar-num" style="font-size: 18px">
                  {{ report.mechanics.flawlessAces }}<span class="ar-kpi-unit">次</span>
                </div>
              </div>
              <div class="ar-kpi-box">
                <div class="ar-kpi-lbl">累计控敌</div>
                <div class="ar-kpi-val ar-num" style="font-size: 18px">
                  {{ report.mechanics.totalCcMin }}<span class="ar-kpi-unit">分</span>
                </div>
              </div>
            </div>

            <div class="ar-panel" style="margin-top: 12px">
              <div style="display: flex; justify-content: space-between; align-items: center">
                <span style="font-size: 11px; color: var(--ar-text-2); font-weight: 600">年度键盘磨损统计</span>
                <span class="ar-num ar-gold" style="font-size: 10.5px; font-weight: 600">
                  {{ report.mechanics.flashKey }} 键党 · {{ report.mechanics.flashKeyGames }} 场闪现放 {{ report.mechanics.flashKey }}
                </span>
              </div>
              <div class="ar-keycap-grid">
                <div class="ar-keycap">
                  <div class="ar-gold" style="font-size: 13px; font-weight: 800">Q</div>
                  <div class="ar-num" style="font-size: 10.5px; color: var(--ar-text-2); margin-top: 2px">
                    {{ report.mechanics.qCasts.toLocaleString() }}
                  </div>
                </div>
                <div class="ar-keycap">
                  <div class="ar-gold" style="font-size: 13px; font-weight: 800">W</div>
                  <div class="ar-num" style="font-size: 10.5px; color: var(--ar-text-2); margin-top: 2px">
                    {{ report.mechanics.wCasts.toLocaleString() }}
                  </div>
                </div>
                <div class="ar-keycap">
                  <div class="ar-gold" style="font-size: 13px; font-weight: 800">E</div>
                  <div class="ar-num" style="font-size: 10.5px; color: var(--ar-text-2); margin-top: 2px">
                    {{ report.mechanics.eCasts.toLocaleString() }}
                  </div>
                </div>
                <div class="ar-keycap">
                  <div class="ar-gold" style="font-size: 13px; font-weight: 800">R</div>
                  <div class="ar-num" style="font-size: 10.5px; color: var(--ar-text-2); margin-top: 2px">
                    {{ report.mechanics.rCasts.toLocaleString() }}
                  </div>
                </div>
              </div>
            </div>
            <div class="ar-footer">
              <span><strong>LeagueKit</strong> · 单杀 {{ report.mechanics.soloKills }} · 四杀 {{ report.overview.quadra }}</span>
              <span>MECHANICS</span>
            </div>
          </section>

          <!-- ==================== P12 SOCIAL BONDS ==================== -->
          <section class="ar-screen" data-ar-screen="ar-p12">
            <div class="ar-meta">
              <span class="ar-brand-tag">SQUAD BONDS</span>
              <span class="ar-num">12 / 13</span>
            </div>
            <div class="ar-kicker">开黑羁绊与宿敌</div>
            <h2 class="ar-h2">
              <template v-if="report.social.duo1">
                陪你打得最多的是<br /><span class="ar-gold">{{ maskPerson(report.social.duo1.name, "头号车队搭子") }}</span>
              </template>
              <template v-else> 孤狼行者 · 独闯嚎哭深渊 </template>
            </h2>

            <div v-if="report.social.duo1?.favChamp?.splashUrl" class="ar-splash compact" style="margin-top: 12px">
              <img
                :src="imgSrc(report.social.duo1.favChamp.splashUrl)"
                :data-orig-url="report.social.duo1.favChamp.splashUrl"
                :alt="report.social.duo1.favChamp.name"
              />
              <div class="ar-splash-veil" />
              <div class="ar-splash-line" />
            </div>

            <div v-if="report.social.duo1" class="ar-kpi-3" style="margin-top: 10px">
              <div class="ar-kpi-box">
                <div class="ar-kpi-lbl">一起并肩</div>
                <div class="ar-kpi-val ar-num">
                  {{ report.social.duo1.games }}<span class="ar-kpi-unit">场</span>
                </div>
              </div>
              <div class="ar-kpi-box">
                <div class="ar-kpi-lbl">合体胜率</div>
                <div class="ar-kpi-val ar-gold ar-num">
                  {{ report.social.duo1.winRate }}<span class="ar-kpi-unit">%</span>
                </div>
              </div>
              <div class="ar-kpi-box">
                <div class="ar-kpi-lbl">整体组队占比</div>
                <div class="ar-kpi-val ar-sky ar-num">
                  {{ report.social.partyPct }}<span class="ar-kpi-unit">%</span>
                </div>
              </div>
            </div>

            <div class="ar-list">
              <div v-if="report.social.duo2" class="ar-list-row">
                <span class="ar-list-k">
                  二号搭子
                  <strong style="color: var(--ar-text); margin-left: 6px">{{
                    maskPerson(report.social.duo2.name, "二号车队搭子")
                  }}</strong>
                </span>
                <span class="ar-list-v ar-num" style="font-size: 13px">
                  {{ report.social.duo2.games }} 场 · {{ report.social.duo2.winRate }}%
                </span>
              </div>
              <div v-if="report.social.luckyStranger" class="ar-list-row">
                <span class="ar-list-k">
                  最旺你的路人
                  <strong style="color: var(--ar-text); margin-left: 6px">{{
                    maskPerson(report.social.luckyStranger.name, "福星路人甲")
                  }}</strong>
                </span>
                <span class="ar-list-v ar-emerald ar-num" style="font-size: 13px">
                  同队 {{ report.social.luckyStranger.games }} 场 · {{ Math.round(report.social.luckyStranger.winRate) }}% 胜
                </span>
              </div>
              <div v-if="report.social.nemesis" class="ar-list-row">
                <span class="ar-list-k">
                  老冤家
                  <strong style="color: var(--ar-text); margin-left: 6px">{{
                    maskPerson(report.social.nemesis.name, "宿命老冤家")
                  }}</strong>
                </span>
                <span class="ar-list-v ar-rose ar-num" style="font-size: 13px">
                  对面 {{ report.social.nemesis.games }} 场 · 胜 {{ Math.round(report.social.nemesis.winRate) }}%
                </span>
              </div>
            </div>

            <div v-if="report.social.fearedChamps.length > 0" style="margin-top: 16px">
              <div style="font-size: 11px; color: var(--ar-text-3)">最怕在对面看到</div>
              <div class="ar-feared-grid">
                <div v-for="fc in report.social.fearedChamps" :key="fc.champ.id" class="ar-feared-chip">
                  <img :src="imgSrc(fc.champ.iconUrl)" :data-orig-url="fc.champ.iconUrl" :alt="fc.champ.name" />
                  <div style="font-size: 11.5px; font-weight: 600">{{ fc.champ.name }}</div>
                  <div class="ar-rose ar-num" style="font-size: 11px; font-weight: 700; margin-top: 2px">
                    {{ fc.winRate }}% <span class="ar-muted">({{ fc.games }}场)</span>
                  </div>
                </div>
              </div>
            </div>
            <div class="ar-footer">
              <span><strong>LeagueKit</strong> · {{ report.gameName }}</span>
              <span>BONDS</span>
            </div>
          </section>

          <!-- ==================== P13 COLLECTIBLE NAMEPLATE (FULL-BLEED CINEMA POSTER) ==================== -->
          <section class="ar-screen ar-screen-nameplate" data-ar-screen="ar-p13">
            <div v-if="report.champs.top?.champ.splashUrl" class="ar-np-hero">
              <div class="ar-np-topmeta">
                <span class="ar-np-brand">LEAGUEKIT · {{ report.year }}</span>
                <span>本命 · {{ report.champs.top.champ.name }}</span>
              </div>
              <img
                :src="imgSrc(report.champs.top.champ.splashUrl)"
                :data-orig-url="report.champs.top.champ.splashUrl"
                :alt="report.champs.top.champ.name"
              />
              <div class="ar-np-hero-veil" />
            </div>
            <div v-else class="ar-np-hero-empty">
              <span class="ar-np-brand">LEAGUEKIT · {{ report.year }}</span>
              <span>KIWI ARCHIVE</span>
            </div>

            <div class="ar-np-body" :class="{ 'no-hero': !report.champs.top?.champ.splashUrl }">
              <div class="ar-serif ar-np-name" :class="{ compact: report.gameName.length > 10 }">
                {{ report.gameName || "召唤师" }}
              </div>
              <div class="ar-np-sub">
                <span class="ar-np-persona">{{ report.playstyle.personaTitle }}</span>
                <span>·</span>
                <span>{{ report.mmr.tierLabel ?? "段位样本不足" }}</span>
                <template v-if="displayTagLine">
                  <span>·</span>
                  <span class="ar-num">{{ displayTagLine }}</span>
                </template>
              </div>

              <div class="ar-np-grid">
                <div>
                  <div class="ar-np-k">年度场次</div>
                  <div class="ar-np-v ar-num">{{ report.overview.games }}</div>
                </div>
                <div>
                  <div class="ar-np-k">年度胜率</div>
                  <div class="ar-np-v ar-num">{{ report.overview.winRate }}%</div>
                </div>
                <div>
                  <div class="ar-np-k">{{ report.mmr.estimatedScore !== null ? "海斗环境分 · 非官方" : "年度均分" }}</div>
                  <div class="ar-np-v gold ar-num">
                    {{ report.mmr.estimatedScore !== null ? report.mmr.estimatedScore.toLocaleString() : (report.overview.avgScore ?? "—") }}
                  </div>
                </div>
                <div>
                  <div class="ar-np-k">场均 KDA</div>
                  <div class="ar-np-v ar-num">{{ report.overview.kda }}</div>
                </div>
                <div>
                  <div class="ar-np-k">{{ report.overview.penta > 0 ? "五杀次数" : "场均参团率" }}</div>
                  <div class="ar-np-v ar-num">
                    {{
                      report.overview.penta > 0
                        ? report.overview.penta
                        : report.overview.avgKp !== null && report.overview.avgKp !== undefined
                          ? report.overview.avgKp + "%"
                          : "—"
                    }}
                  </div>
                </div>
                <div>
                  <div class="ar-np-k">最长连胜</div>
                  <div class="ar-np-v emerald ar-num">{{ report.overview.maxWinStreak }}</div>
                </div>
              </div>

              <div
                v-if="report.champs.carry || report.champs.top || report.augments.favorite"
                class="ar-np-strip"
                :class="{ single: !(report.champs.carry || report.champs.top) || !report.augments.favorite }"
              >
                <div v-if="report.champs.carry" class="ar-np-strip-item">
                  <div class="ar-np-av">
                    <img
                      class="face"
                      :src="imgSrc(report.champs.carry.champ.iconUrl)"
                      :data-orig-url="report.champs.carry.champ.iconUrl"
                      :alt="report.champs.carry.champ.name"
                    />
                  </div>
                  <div class="ar-np-strip-meta">
                    <div class="ar-np-strip-k">隐藏大腿</div>
                    <div class="ar-np-strip-v ar-num">
                      {{ report.champs.carry.champ.name }} ·
                      <span style="color: #34d399">{{ report.champs.carry.winRate }}%</span>
                    </div>
                  </div>
                </div>
                <div v-else-if="report.champs.top" class="ar-np-strip-item">
                  <div class="ar-np-av">
                    <img
                      class="face"
                      :src="imgSrc(report.champs.top.champ.iconUrl)"
                      :data-orig-url="report.champs.top.champ.iconUrl"
                      :alt="report.champs.top.champ.name"
                    />
                  </div>
                  <div class="ar-np-strip-meta">
                    <div class="ar-np-strip-k">{{ report.champs.sameAsCarry ? "王牌本命" : "头号本命" }}</div>
                    <div class="ar-np-strip-v ar-num">
                      {{ report.champs.top.champ.name }} · {{ report.champs.top.games }} 场
                    </div>
                  </div>
                </div>

                <div v-if="report.augments.favorite" class="ar-np-strip-item">
                  <div class="ar-np-av">
                    <img
                      class="aug"
                      :src="imgSrc(report.augments.favorite.iconUrl)"
                      :data-orig-url="report.augments.favorite.iconUrl"
                      :alt="report.augments.favorite.name"
                    />
                  </div>
                  <div class="ar-np-strip-meta">
                    <div class="ar-np-strip-k">挚爱海克斯</div>
                    <div class="ar-np-strip-v">{{ report.augments.favorite.name }}</div>
                  </div>
                </div>
              </div>

              <div class="ar-np-foot">
                <span>LEAGUEKIT DESKTOP</span>
                <span class="ar-num">KIWI {{ report.year }}.01–12</span>
              </div>
            </div>
          </section>
        </main>
      </div>
    </div>
  </div>
</template>
