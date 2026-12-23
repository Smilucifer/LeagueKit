<script setup lang="ts">
import { computed, onUnmounted, ref } from "vue";
import { useAppStore } from "@/stores/app";
import {
  Keyboard,
  Eye,
  EyeOff,
  RotateCcw,
  RefreshCw,
  CheckCircle2,
  AlertTriangle,
  Search,
  ChevronDown,
  ShieldCheck,
  Sparkles,
  Layers,
  ScrollText,
} from "lucide-vue-next";

type SurfaceKey = "draft" | "augments" | "build" | "death" | "players";
type RecorderTarget = "side" | "ocr";

const store = useAppStore();

const surfaceMeta: {
  key: SurfaceKey;
  label: string;
  desc: string;
}[] = [
  { key: "draft", label: "选人辅助", desc: "大厅我方与备战席胜率" },
  { key: "augments", label: "强化三选一", desc: "紧贴原生三卡正上方" },
  { key: "build", label: "实时流派", desc: "动态出装与联动目标" },
  { key: "death", label: "阵亡提示", desc: "顶栏复活与买装差额" },
  { key: "players", label: "本局十人", desc: "十人速览（默认关闭）" },
];

const LOL_HIGH_FREQ_KEYS = new Set([
  "Q",
  "W",
  "E",
  "R",
  "D",
  "F",
  "B",
  "P",
  "Tab",
  "1",
  "2",
  "3",
  "4",
]);

const recordingTarget = ref<RecorderTarget | null>(null);
const sideHint = ref<{ text: string; tone: "ok" | "warn" | "error" | "muted" } | null>(null);
const ocrHint = ref<{ text: string; tone: "ok" | "warn" | "error" | "muted" } | null>(null);
const checkingHealth = ref(false);

const hasElevationWarning = computed(
  () => Boolean(store.hotkeyStatus?.riotElevated && !store.hotkeyStatus?.selfElevated)
);
const hasWindowModeWarning = computed(
  () => Boolean(store.windowMode?.found && !store.windowMode.overlayCompatible)
);

function mapKeyboardCodeToToken(code: string): string | null {
  if (/^F([1-9]|1[0-2])$/.test(code)) return code;
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^Numpad[0-9]$/.test(code)) return code;
  switch (code) {
    case "Backquote":
      return "`";
    case "Minus":
      return "-";
    case "Equal":
      return "=";
    case "BracketLeft":
      return "[";
    case "BracketRight":
      return "]";
    case "Backslash":
      return "\\";
    case "Semicolon":
      return ";";
    case "Quote":
      return "'";
    case "Comma":
      return ",";
    case "Period":
      return ".";
    case "Slash":
      return "/";
    case "Space":
      return "Space";
    case "Tab":
      return "Tab";
    case "Insert":
      return "Insert";
    case "Delete":
      return "Delete";
    case "Home":
      return "Home";
    case "End":
      return "End";
    case "PageUp":
      return "PageUp";
    case "PageDown":
      return "PageDown";
    case "ArrowUp":
      return "Up";
    case "ArrowDown":
      return "Down";
    case "ArrowLeft":
      return "Left";
    case "ArrowRight":
      return "Right";
    case "NumpadAdd":
    case "NumpadSubtract":
    case "NumpadMultiply":
    case "NumpadDivide":
    case "NumpadDecimal":
      return code;
    default:
      return null;
  }
}

function toggleRecorder(target: RecorderTarget) {
  if (recordingTarget.value === target) {
    recordingTarget.value = null;
    return;
  }
  recordingTarget.value = target;
  const hint = {
    text:
      target === "ocr"
        ? "请按下单键或 Ctrl/Alt/Shift 组合键（Esc 取消，Backspace 清除绑定）"
        : "请按下单键或 Ctrl/Alt/Shift 组合键（Esc 取消）",
    tone: "muted" as const,
  };
  if (target === "side") sideHint.value = hint;
  else ocrHint.value = hint;
}

function cancelRecorder(target: RecorderTarget) {
  if (recordingTarget.value === target) {
    recordingTarget.value = null;
  }
}

async function onRecorderKeydown(target: RecorderTarget, e: KeyboardEvent) {
  if (recordingTarget.value !== target) return;
  e.preventDefault();
  e.stopPropagation();

  const setHint = (text: string, tone: "ok" | "warn" | "error" | "muted") => {
    if (target === "side") sideHint.value = { text, tone };
    else ocrHint.value = { text, tone };
  };

  if (e.key === "Escape") {
    recordingTarget.value = null;
    setHint("已取消录制", "muted");
    return;
  }

  if (e.key === "Backspace" && target === "ocr") {
    recordingTarget.value = null;
    store.layout.ocrHotkey = "";
    const ok = await store.saveLayout(undefined, "已解除手动 OCR 热键（零热键占用）");
    if (ok) {
      setHint("已解除绑定（默认仅自动检测，不占系统热键）", "muted");
    }
    return;
  }

  if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) {
    return;
  }

  const keyToken = mapKeyboardCodeToToken(e.code);
  if (!keyToken) {
    setHint("暂不支持该按键，请换用 F 键、字母/数字、符号或小键盘", "warn");
    return;
  }

  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  const combo = [...mods, keyToken].join("+");

  // Prevent colliding with the other slot
  const otherCombo =
    target === "side" ? store.layout.ocrHotkey.trim() : store.layout.toggleSideHotkey.trim();
  if (otherCombo && otherCombo.toLowerCase() === combo.toLowerCase()) {
    recordingTarget.value = null;
    setHint(`与另一快捷键 ${otherCombo} 冲突，请换一个按键`, "error");
    return;
  }

  recordingTarget.value = null;
  if (target === "side") {
    store.layout.toggleSideHotkey = combo;
  } else {
    store.layout.ocrHotkey = combo;
  }

  const ok = await store.saveLayout(undefined, `已绑定 ${combo}`);
  if (!ok) return;

  const st = store.inTauri ? await store.refreshHotkeyStatus() : null;
  if (st) {
    const bound = target === "side" ? st.sideBound : st.ocrBound;
    const err = target === "side" ? st.sideError : st.ocrError;
    if (!bound) {
      setHint(
        err === 1409
          ? `${combo} 已被系统或其他软件占用（Error 1409），请换一个键或加 Alt/Ctrl`
          : `绑定未生效（Win32 Error ${err}），请更换按键`,
        "error"
      );
      return;
    }
  }

  if (mods.length === 0 && LOL_HIGH_FREQ_KEYS.has(keyToken)) {
    setHint(`已绑定 ${combo}，但该键为英雄联盟高频键，建议改用 F 键或加 Alt/Ctrl`, "warn");
  } else {
    setHint(`Win32 冲突检测通过：${combo}`, "ok");
  }
}

async function runHealthCheck() {
  checkingHealth.value = true;
  try {
    await Promise.all([
      store.checkWindowMode(),
      store.refreshHotkeyStatus(),
      store.refreshOcrEngineStatus(),
    ]);
  } finally {
    checkingHealth.value = false;
  }
}

async function toggleSurface(key: SurfaceKey) {
  store.layout[key].enabled = !store.layout[key].enabled;
  await store.saveLayout();
}

async function toggleAutoDetect() {
  store.layout.autoDetectAugments = !store.layout.autoDetectAugments;
  await store.saveLayout();
}

async function setBuildDock(dock: "right" | "left") {
  if ((store.layout.buildDock ?? "right") === dock) return;
  store.layout.buildDock = dock;
  await store.saveLayout(
    undefined,
    dock === "left" ? "实时流派已切至左侧停靠" : "实时流派已切至右侧停靠"
  );
}

async function setDraftRatingSource(source: "highElo" | "hex101") {
  if ((store.layout.draftRatingSource ?? "highElo") === source) return;
  store.layout.draftRatingSource = source;
  await store.saveLayout();
}

let opacityTimer: ReturnType<typeof setTimeout> | null = null;
function onOpacityInput() {
  if (opacityTimer) clearTimeout(opacityTimer);
  opacityTimer = setTimeout(() => {
    opacityTimer = null;
    void store.saveLayout();
  }, 180);
}

// Built-in Tactical Build Rules Catalog (Morph A: read-only catalog + per-group mute toggle)
const ruleSearch = ref("");
const activeCategory = ref("全部");

const ruleCategories = computed(() => {
  const cats = new Set<string>(["全部"]);
  for (const r of store.tacticalRuleCatalog) {
    cats.add(r.category);
  }
  return Array.from(cats);
});

const disabledRuleSet = computed(
  () => new Set(store.layout.disabledTacticalRuleGroups ?? [])
);

const filteredRuleGroups = computed(() => {
  const q = ruleSearch.value.trim().toLowerCase();
  return store.tacticalRuleCatalog.filter((r) => {
    if (activeCategory.value !== "全部" && r.category !== activeCategory.value) return false;
    if (!q) return true;
    return (
      r.title.toLowerCase().includes(q) ||
      r.detail.toLowerCase().includes(q) ||
      r.category.toLowerCase().includes(q) ||
      r.gateBadge.toLowerCase().includes(q)
    );
  });
});

const enabledGroupCount = computed(
  () => store.tacticalRuleCatalog.filter((r) => !disabledRuleSet.value.has(r.id)).length
);

const totalBuiltinRuleCount = computed(() =>
  store.tacticalRuleCatalog.reduce((acc, r) => acc + r.ruleCount, 0)
);

async function toggleRuleGroup(groupId: string) {
  const current = new Set(store.layout.disabledTacticalRuleGroups ?? []);
  const willEnable = current.has(groupId);
  if (willEnable) {
    current.delete(groupId);
  } else {
    current.add(groupId);
  }
  store.layout.disabledTacticalRuleGroups = Array.from(current);
  await store.saveLayout(
    undefined,
    willEnable ? "已启用该组海斗联动规则" : "已屏蔽该组海斗联动规则"
  );
}

const confirmResetArmed = ref(false);
let resetArmTimer: ReturnType<typeof setTimeout> | null = null;

async function handleReset() {
  if (!confirmResetArmed.value) {
    confirmResetArmed.value = true;
    if (resetArmTimer) clearTimeout(resetArmTimer);
    resetArmTimer = setTimeout(() => {
      confirmResetArmed.value = false;
      resetArmTimer = null;
    }, 3500);
    return;
  }
  confirmResetArmed.value = false;
  if (resetArmTimer) {
    clearTimeout(resetArmTimer);
    resetArmTimer = null;
  }
  sideHint.value = null;
  ocrHint.value = null;
  await store.resetLayout();
}

onUnmounted(() => {
  if (resetArmTimer) clearTimeout(resetArmTimer);
  if (opacityTimer) clearTimeout(opacityTimer);
});
</script>

<template>
  <div class="mx-auto flex max-w-[820px] flex-col gap-3.5 pb-6">
    <!-- Top Compact Header + Live Save Toast -->
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div>
        <div class="flex items-center gap-2">
          <h2 class="text-[15px] font-semibold text-white">覆盖层与设置</h2>
          <span
            class="rounded-full border border-[#5eead4]/30 bg-[#5eead4]/10 px-2 py-0.5 text-[11px] font-medium text-[#5eead4]"
          >
            自动适配 16:9 / 21:9
          </span>
        </div>
        <p class="mt-0.5 text-[12px] text-[#8d98ab]">
          改动即时生效并同步到全部悬浮窗 · 锚定大厅与游戏客户端窗口自动对齐
        </p>
      </div>

      <div class="flex items-center gap-2 text-[12px]">
        <span
          v-if="store.saveNotice"
          class="rounded-md border px-2.5 py-1 font-medium"
          :class="
            store.saveNoticeKind === 'error'
              ? 'border-[#fb7185]/45 bg-[#f43f5e]/15 text-[#fda4af]'
              : 'border-[#5eead4]/35 bg-[#5eead4]/12 text-[#5eead4]'
          "
        >
          {{ store.saveNotice }}
        </span>
      </div>
    </div>

    <!-- Single-Line Health Status Strip (Expands to Warning Banner ONLY on Anomaly) -->
    <div
      class="mac-well flex flex-wrap items-center justify-between gap-2 px-3.5 py-2.5 text-[12px]"
    >
      <div class="flex flex-wrap items-center gap-3.5">
        <span
          class="inline-flex items-center gap-1.5 font-medium"
          :class="
            !store.windowMode
              ? 'text-[#9aa5b8]'
              : store.windowMode.overlayCompatible
                ? 'text-[#6ee7b7]'
                : 'text-[#fde68a]'
          "
        >
          <CheckCircle2
            v-if="!store.windowMode || store.windowMode.overlayCompatible"
            class="h-3.5 w-3.5"
          />
          <AlertTriangle v-else class="h-3.5 w-3.5" />
          {{
            store.windowMode
              ? store.windowMode.overlayCompatible
                ? `${store.windowMode.modeLabel}`
                : `${store.windowMode.modeLabel}（需切无边框）`
              : "窗口模式待检测"
          }}
        </span>

        <span
          class="inline-flex items-center gap-1.5 font-medium"
          :class="
            store.ocrEngineStatus?.paddleReady
              ? 'text-[#6ee7b7]'
              : store.ocrEngineStatus?.downloading
                ? 'text-[#fde68a]'
                : 'text-[#93c5fd]'
          "
        >
          <Sparkles class="h-3.5 w-3.5" />
          {{
            store.ocrEngineStatus?.paddleReady
              ? `PaddleOCR 就绪${store.ocrEngineStatus.iconTemplatesCount ? ` · ${store.ocrEngineStatus.iconTemplatesCount} 图标双校验` : ""}`
              : store.ocrEngineStatus?.downloading
                ? "WinRT 备选（PaddleOCR 模型后台下载中）"
                : "WinRT 本地 OCR 就绪"
          }}
        </span>

        <span class="inline-flex items-center gap-1 text-[#9aa5b8]">
          <ShieldCheck class="h-3.5 w-3.5 text-[#5eead4]" />
          L0/L1 纯只读
        </span>
      </div>

      <button
        type="button"
        class="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-white/[0.08] bg-white/[0.05] px-2.5 py-1 text-[11.5px] font-medium text-[#c7d0de] transition-colors hover:bg-white/[0.1] hover:text-white"
        :disabled="checkingHealth"
        @click="runHealthCheck"
      >
        <RefreshCw class="h-3 w-3" :class="checkingHealth ? 'animate-spin' : ''" />
        重新体检
      </button>
    </div>

    <!-- Conditional Warning Banner: Elevated LoL / WeGame -->
    <div
      v-if="hasElevationWarning"
      class="flex flex-wrap items-center justify-between gap-2 rounded-[10px] border border-[#f5c97a]/55 bg-[#f5c97a]/12 px-3.5 py-2.5 text-[12px] text-[#fde68a]"
    >
      <div class="min-w-0 flex-1">
        <div class="font-semibold">检测到 WeGame / 英雄联盟以管理员权限运行</div>
        <div class="mt-0.5 text-[11.5px] opacity-90">
          Windows UIPI 会拦截普通权限软件在游戏焦点下接收全局快捷键，建议以管理员身份重启 LeagueKit。
        </div>
      </div>
      <button
        type="button"
        class="shrink-0 cursor-pointer rounded-lg border border-[#f5c97a]/70 bg-[#f5c97a]/22 px-3 py-1.5 text-[12px] font-bold text-[#fde68a] hover:bg-[#f5c97a]/32"
        @click="store.relaunchAsAdmin"
      >
        管理员重启
      </button>
    </div>

    <!-- Conditional Warning Banner: Exclusive Fullscreen -->
    <div
      v-if="hasWindowModeWarning && store.windowMode"
      class="flex items-start gap-2.5 rounded-[10px] border border-[#ffd60a]/40 bg-[#ffd60a]/10 px-3.5 py-2.5 text-[12px] text-[#ffe57f]"
    >
      <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0 text-[#ffd60a]" />
      <div class="min-w-0">
        <div class="font-semibold">{{ store.windowMode.modeLabel }}</div>
        <div class="mt-0.5 opacity-90">{{ store.windowMode.advisory }}</div>
      </div>
    </div>

    <!-- Card 1: Hotkeys (Classic Recorder + 1B Collapsible OCR Fallback) -->
    <section class="mac-card p-4">
      <div class="mb-3 flex items-center justify-between">
        <div class="flex items-center gap-2 text-[14px] font-semibold text-white">
          <Keyboard class="h-4 w-4 text-[#38bdf8]" />
          <span>快捷键</span>
        </div>
        <span class="text-[11.5px] text-[#8d98ab]">点击键帽直接按下录制单键或组合键</span>
      </div>

      <!-- Primary Hotkey: Toggle Side Overlays -->
      <div class="mac-well flex flex-wrap items-center justify-between gap-3 px-3.5 py-2.5">
        <div class="min-w-0 flex-1">
          <div class="text-[13px] font-medium text-white">局内侧栏显隐（实时流派 / 本局十人）</div>
          <div class="mt-0.5 text-[12px] text-[#8d98ab]">
            状态：
            <span
              :class="
                !store.hotkeyStatus
                  ? 'text-[#9aa5b8]'
                  : store.hotkeyStatus.sideBound
                    ? 'text-[#6ee7b7]'
                    : 'text-[#fb7185]'
              "
            >
              {{
                !store.hotkeyStatus
                  ? store.layout.toggleSideHotkey || "F6"
                  : store.hotkeyStatus.sideBound
                    ? `已生效 · ${store.hotkeyStatus.sideCombo}`
                    : `未生效 (Error ${store.hotkeyStatus.sideError})`
              }}
            </span>
          </div>
          <div
            v-if="sideHint"
            class="mt-1 text-[11.5px]"
            :class="{
              'text-[#6ee7b7]': sideHint.tone === 'ok',
              'text-[#fde68a]': sideHint.tone === 'warn',
              'text-[#fda4af]': sideHint.tone === 'error',
              'text-[#8d98ab]': sideHint.tone === 'muted',
            }"
          >
            {{ sideHint.text }}
          </div>
        </div>

        <button
          type="button"
          class="num min-w-[148px] shrink-0 cursor-pointer rounded-lg border px-3 py-1.5 text-center font-mono text-[12.5px] font-semibold transition-all outline-none"
          :class="
            recordingTarget === 'side'
              ? 'border-[#f5c97a] bg-[#f5c97a]/15 text-[#fde68a] ring-2 ring-[#f5c97a]/25'
              : 'border-[#38bdf8]/40 bg-[#0f141d] text-[#e2e8f0] hover:border-[#38bdf8]/70 hover:text-white'
          "
          @click="toggleRecorder('side')"
          @keydown="onRecorderKeydown('side', $event)"
          @blur="cancelRecorder('side')"
        >
          {{
            recordingTarget === "side"
              ? "请按键 (Esc 取消)…"
              : store.layout.toggleSideHotkey || "F6"
          }}
        </button>
      </div>

      <!-- 1B Advanced Collapsible Fallback: Optional Manual OCR Hotkey & Auto-Detect Toggle -->
      <details class="mac-well group mt-2.5 px-3.5 py-2.5">
        <summary
          class="flex cursor-pointer list-none items-center justify-between text-[12px] text-[#9aa5b8] hover:text-white"
        >
          <span class="inline-flex items-center gap-1.5 font-medium">
            <ChevronDown class="h-3.5 w-3.5 transition-transform group-open:rotate-180" />
            高级选项 · 强化三选一手动兜底（默认不绑定）
          </span>
          <span
            class="rounded-full border px-2 py-0.5 text-[11px]"
            :class="
              store.layout.autoDetectAugments
                ? 'border-[#5eead4]/30 bg-[#5eead4]/10 text-[#5eead4]'
                : 'border-white/10 bg-white/[0.04] text-[#8d98ab]'
            "
          >
            {{
              store.layout.ocrHotkey
                ? `兜底键 ${store.layout.ocrHotkey}`
                : store.layout.autoDetectAugments
                  ? "全自动检测"
                  : "已关闭自动检测"
            }}
          </span>
        </summary>

        <div class="mt-3 flex flex-col gap-2.5 border-t border-white/[0.06] pt-3">
          <div class="flex flex-wrap items-center justify-between gap-3">
            <div class="min-w-0 flex-1">
              <div class="text-[12.5px] font-medium text-white">手动重扫强化三选一（可选兜底）</div>
              <div class="mt-0.5 text-[11.5px] text-[#8d98ab]">
                默认不绑定、零热键占用；仅在存活延迟开卡或按 Esc 后想重唤时按需录制，按 Backspace 清除
              </div>
              <div
                v-if="ocrHint"
                class="mt-1 text-[11.5px]"
                :class="{
                  'text-[#6ee7b7]': ocrHint.tone === 'ok',
                  'text-[#fde68a]': ocrHint.tone === 'warn',
                  'text-[#fda4af]': ocrHint.tone === 'error',
                  'text-[#8d98ab]': ocrHint.tone === 'muted',
                }"
              >
                {{ ocrHint.text }}
              </div>
            </div>

            <button
              type="button"
              class="num min-w-[148px] shrink-0 cursor-pointer rounded-lg border px-3 py-1.5 text-center font-mono text-[12px] font-semibold transition-all outline-none"
              :class="
                recordingTarget === 'ocr'
                  ? 'border-[#f5c97a] bg-[#f5c97a]/15 text-[#fde68a] ring-2 ring-[#f5c97a]/25'
                  : store.layout.ocrHotkey
                    ? 'border-[#38bdf8]/40 bg-[#0f141d] text-[#e2e8f0] hover:border-[#38bdf8]/70'
                    : 'border-white/12 bg-[#101218] text-[#7c879b] hover:border-white/25 hover:text-[#cbd5e1]'
              "
              @click="toggleRecorder('ocr')"
              @keydown="onRecorderKeydown('ocr', $event)"
              @blur="cancelRecorder('ocr')"
            >
              {{
                recordingTarget === "ocr"
                  ? "请按键 (Esc 取消)…"
                  : store.layout.ocrHotkey || "未绑定（点击录制）"
              }}
            </button>
          </div>

          <div
            class="flex items-center justify-between gap-3 border-t border-white/[0.05] pt-2.5"
          >
            <div>
              <div class="text-[12.5px] font-medium text-white">自动检测强化三选一弹窗</div>
              <div class="mt-0.5 text-[11.5px] text-[#8d98ab]">
                仅开局泉水与每次阵亡/复活 20s 窗口静默检测（无 4 轮上限），正常团战 0 截屏
              </div>
            </div>
            <button
              type="button"
              role="switch"
              :aria-checked="store.layout.autoDetectAugments"
              class="relative h-[20px] w-[36px] shrink-0 cursor-pointer rounded-full transition-colors"
              :class="store.layout.autoDetectAugments ? 'bg-[#5eead4]/35' : 'bg-white/14'"
              @click="toggleAutoDetect"
            >
              <span
                class="absolute top-[2px] h-[16px] w-[16px] rounded-full transition-all"
                :class="
                  store.layout.autoDetectAugments
                    ? 'left-[18px] bg-[#5eead4]'
                    : 'left-[2px] bg-[#cbd5e1]'
                "
              />
            </button>
          </div>
        </div>
      </details>
    </section>

    <!-- Card 2: In-Game Overlays (5 Toggles + Build Dock Side + Opacity + Preview) -->
    <section class="mac-card p-4">
      <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2 text-[14px] font-semibold text-white">
          <Layers class="h-4 w-4 text-[#5eead4]" />
          <span>游戏内浮层</span>
        </div>

        <div class="flex items-center gap-1.5">
          <button
            type="button"
            class="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-[#38bdf8]/35 bg-[#38bdf8]/14 px-2.5 py-1 text-[12px] font-medium text-[#7dd3fc] transition-colors hover:bg-[#38bdf8]/22"
            @click="store.triggerOverlayPreview(8)"
          >
            <Eye class="h-3.5 w-3.5" />
            {{
              store.overlayState.previewActive
                ? `预览中 (${store.overlayState.previewRemainingSec}s)`
                : "桌面预览 8 秒"
            }}
          </button>
          <button
            type="button"
            class="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-white/[0.08] bg-white/[0.05] px-2.5 py-1 text-[12px] font-medium text-[#c7d0de] transition-colors hover:bg-white/[0.1] hover:text-white"
            @click="store.hideOverlaysNow"
          >
            <EyeOff class="h-3.5 w-3.5" />
            隐藏
          </button>
        </div>
      </div>

      <!-- 5 Surface Toggle Cards -->
      <div class="mb-2.5 grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-3">
        <button
          v-for="s in surfaceMeta"
          :key="s.key"
          type="button"
          class="mac-well flex cursor-pointer items-center justify-between gap-2 px-3 py-2.5 text-left transition-colors"
          :class="
            store.layout[s.key].enabled
              ? 'border-[#5eead4]/30 hover:border-[#5eead4]/50'
              : 'opacity-75 hover:opacity-100'
          "
          @click="toggleSurface(s.key)"
        >
          <div class="min-w-0">
            <div class="text-[12.5px] font-medium text-white">{{ s.label }}</div>
            <div class="mt-0.5 truncate text-[11px] text-[#8d98ab]">{{ s.desc }}</div>
          </div>
          <span
            class="relative h-[18px] w-[32px] shrink-0 rounded-full transition-colors"
            :class="store.layout[s.key].enabled ? 'bg-[#5eead4]/35' : 'bg-white/14'"
          >
            <span
              class="absolute top-[2px] h-[14px] w-[14px] rounded-full transition-all"
              :class="
                store.layout[s.key].enabled
                  ? 'left-[16px] bg-[#5eead4]'
                  : 'left-[2px] bg-[#cbd5e1]'
              "
            />
          </span>
        </button>
      </div>

      <!-- Build Overlay Dock Side -->
      <div class="mac-well mb-2 flex flex-wrap items-center justify-between gap-2 px-3.5 py-2.5">
        <div>
          <div class="text-[13px] font-medium text-white">实时流派停靠边</div>
          <div class="mt-0.5 text-[11.5px] text-[#8d98ab]">
            默认停靠右侧避开小地图；左置小地图玩家可切到左侧（开启十人速览时自动镜像错开）
          </div>
        </div>
        <div class="mac-segmented">
          <button
            type="button"
            class="mac-seg-btn"
            :class="{ active: (store.layout.buildDock ?? 'right') !== 'left' }"
            @click="setBuildDock('right')"
          >
            右侧（默认）
          </button>
          <button
            type="button"
            class="mac-seg-btn"
            :class="{ active: store.layout.buildDock === 'left' }"
            @click="setBuildDock('left')"
          >
            左侧
          </button>
        </div>
      </div>

      <!-- Global Overlay Opacity -->
      <div class="mac-well flex flex-wrap items-center justify-between gap-3 px-3.5 py-2.5">
        <div>
          <div class="text-[13px] font-medium text-white">全局浮层不透明度</div>
          <div class="mt-0.5 text-[11.5px] text-[#8d98ab]">同步控制全部 5 面覆盖层清晰度</div>
        </div>
        <div class="flex items-center gap-2.5">
          <input
            v-model.number="store.layout.opacity"
            type="range"
            min="0.55"
            max="0.98"
            step="0.01"
            class="mac-range w-[160px]"
            @input="onOpacityInput"
          />
          <b class="num w-9 text-right text-[12.5px] text-white">
            {{ Math.round(store.layout.opacity * 100) }}%
          </b>
        </div>
      </div>
    </section>

    <!-- Card 3: KIWI Data Preferences & Unified Built-in Tactical Rules Catalog (Morph A) -->
    <section class="mac-card p-4">
      <div class="mb-3 flex items-center justify-between">
        <div class="text-[14px] font-semibold text-white">海斗数据与联动规则</div>
        <span class="text-[11.5px] text-[#8d98ab]">内置引擎统一维护 · 随版本校验</span>
      </div>

      <!-- Draft Rating Source -->
      <div class="mac-well mb-2.5 flex flex-wrap items-center justify-between gap-2 px-3.5 py-2.5">
        <div>
          <div class="text-[13px] font-medium text-white">海斗选人英雄评级口径</div>
          <div class="mt-0.5 text-[11.5px] text-[#8d98ab]">
            默认全球高分胜率（与局内高分出装/加点同源）；也可切回国服 101 全分段
          </div>
        </div>
        <div class="mac-segmented">
          <button
            type="button"
            class="mac-seg-btn"
            :class="{ active: (store.layout.draftRatingSource ?? 'highElo') === 'highElo' }"
            @click="setDraftRatingSource('highElo')"
          >
            全球高分胜率
          </button>
          <button
            type="button"
            class="mac-seg-btn"
            :class="{ active: store.layout.draftRatingSource === 'hex101' }"
            @click="setDraftRatingSource('hex101')"
          >
            国服 101 全分段
          </button>
        </div>
      </div>

      <!-- Collapsible Built-in Tactical Rules Catalog -->
      <details class="mac-well group px-3.5 py-2.5">
        <summary
          class="flex cursor-pointer list-none items-center justify-between text-[12.5px] text-[#cbd5e1] hover:text-white"
        >
          <span class="inline-flex items-center gap-1.5 font-medium">
            <ChevronDown class="h-3.5 w-3.5 transition-transform group-open:rotate-180" />
            内置海斗特殊出装联动图鉴（可单项屏蔽）
          </span>
          <span
            class="num rounded-full border border-[#5eead4]/30 bg-[#5eead4]/10 px-2 py-0.5 text-[11px] font-medium text-[#5eead4]"
          >
            已启用 {{ enabledGroupCount }} / {{ store.tacticalRuleCatalog.length }} 组（共 {{ totalBuiltinRuleCount }} 条）
          </span>
        </summary>

        <div class="mt-3 border-t border-white/[0.06] pt-3">
          <!-- Category Filter Pills -->
          <div class="mb-2 flex flex-wrap items-center gap-1.5">
            <button
              v-for="cat in ruleCategories"
              :key="cat"
              type="button"
              class="cursor-pointer rounded-md border px-2 py-0.5 text-[11px] font-medium transition-colors"
              :class="
                activeCategory === cat
                  ? 'border-[#38bdf8]/45 bg-[#38bdf8]/16 text-[#7dd3fc]'
                  : 'border-white/[0.08] bg-white/[0.03] text-[#9aa5b8] hover:text-white'
              "
              @click="activeCategory = cat"
            >
              {{ cat }}
            </button>
          </div>

          <!-- Search Box -->
          <div class="relative mb-2.5">
            <Search
              class="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-[#7c879b]"
            />
            <input
              v-model="ruleSearch"
              type="text"
              placeholder="搜索强化、装备或门控（如：装甲冲击、界弓、沃格勒特、尤里卡）…"
              class="w-full rounded-lg border border-white/10 bg-[#0d1118] py-1.5 pl-8 pr-3 text-[12px] text-white placeholder-[#6f7a8e] outline-none focus:border-[#5eead4]/60"
            />
          </div>

          <!-- Rule Group List -->
          <div class="flex max-h-[260px] flex-col gap-1.5 overflow-y-auto pr-0.5">
            <div
              v-for="rule in filteredRuleGroups"
              :key="rule.id"
              class="flex items-start justify-between gap-3 rounded-lg border border-white/[0.06] bg-[#181920] px-3 py-2 transition-opacity"
              :class="disabledRuleSet.has(rule.id) ? 'opacity-45' : ''"
            >
              <div class="min-w-0 flex-1">
                <div class="flex flex-wrap items-center gap-1.5 text-[12.5px] font-medium text-white">
                  <span>{{ rule.title }}</span>
                  <span
                    class="rounded-full border border-[#f5c97a]/35 bg-[#f5c97a]/10 px-1.5 py-[1px] text-[10.5px] font-normal text-[#fde68a]"
                  >
                    {{ rule.gateBadge }}
                  </span>
                  <span class="num text-[10.5px] font-normal text-[#7c879b]">
                    {{ rule.ruleCount }} 条
                  </span>
                </div>
                <div class="mt-0.5 text-[11.5px] leading-relaxed text-[#8d98ab]">
                  {{ rule.detail }}
                </div>
              </div>

              <button
                type="button"
                role="switch"
                :aria-checked="!disabledRuleSet.has(rule.id)"
                class="relative mt-0.5 h-[18px] w-[32px] shrink-0 cursor-pointer rounded-full transition-colors"
                :class="!disabledRuleSet.has(rule.id) ? 'bg-[#5eead4]/35' : 'bg-white/14'"
                @click="toggleRuleGroup(rule.id)"
              >
                <span
                  class="absolute top-[2px] h-[14px] w-[14px] rounded-full transition-all"
                  :class="
                    !disabledRuleSet.has(rule.id)
                      ? 'left-[16px] bg-[#5eead4]'
                      : 'left-[2px] bg-[#cbd5e1]'
                  "
                />
              </button>
            </div>

            <div
              v-if="filteredRuleGroups.length === 0"
              class="py-4 text-center text-[12px] text-[#7c879b]"
            >
              未找到匹配的内置联动规则
            </div>
          </div>
        </div>
      </details>
    </section>

    <!-- Footer: Anchor Status, Changelog & Safe Reset -->
    <div class="flex flex-wrap items-center justify-between gap-2 px-1 text-[12px] text-[#7c879b]">
      <span class="num">
        {{ store.overlayState.gameWindowFound ? "游戏窗口已锚定" : "未检测到游戏窗" }}
        · 已显 {{ store.overlayState.visibleSurfaces.length }} 面
      </span>

      <div class="flex items-center gap-2">
        <button
          type="button"
          class="num inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-white/[0.08] bg-white/[0.05] px-3 py-1.5 text-[12px] font-medium text-[#c7d0de] transition-colors hover:bg-white/[0.1] hover:text-white"
          @click="store.openUpdateModal"
        >
          <ScrollText class="h-3.5 w-3.5 text-[#5eead4]" />
          v{{ store.appVersion }} 更新日志
        </button>

        <button
          type="button"
          class="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border px-3 py-1.5 text-[12px] font-medium transition-colors"
          :class="
            confirmResetArmed
              ? 'border-[#fb7185]/60 bg-[#f43f5e]/18 text-[#fda4af] hover:bg-[#f43f5e]/28'
              : 'border-white/[0.08] bg-white/[0.05] text-[#c7d0de] hover:bg-white/[0.1] hover:text-white'
          "
          @click="handleReset"
        >
          <RotateCcw class="h-3.5 w-3.5" />
          {{ confirmResetArmed ? "再次点击确认恢复默认" : "恢复默认" }}
        </button>
      </div>
    </div>
  </div>
</template>
