<script setup lang="ts">
import { computed, onUnmounted, reactive, ref } from "vue";
import { useAppStore } from "@/stores/app";
import { LOL_HIGH_FREQ_KEYS, mapKeyboardCodeToToken } from "@/lib/hotkeyCodes";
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
  { key: "augments", label: "强化推荐", desc: "自动显示，独立于侧栏" },
  { key: "build", label: "实时出装", desc: "动态出装与联动目标" },
  { key: "death", label: "阵亡提示", desc: "复活倒计时，独立于侧栏" },
  { key: "players", label: "本局十人", desc: "十人速览（默认关闭）" },
];

const recordingTarget = ref<RecorderTarget | null>(null);
const recorderRevision = { side: 0, ocr: 0 };
type Hint = { text: string; tone: "ok" | "warn" | "error" | "muted" };
type RecordingResult = { combo: string; failedAt?: number };
const hints = reactive<Record<RecorderTarget, Hint | RecordingResult | null>>({ side: null, ocr: null });
const sideHint = computed(() => recorderHint("side"));
const ocrHint = computed(() => recorderHint("ocr"));
const checkingHealth = ref(false);

const hasElevationWarning = computed(
  () => Boolean(store.hotkeyStatus?.riotElevated && !store.hotkeyStatus?.selfElevated)
);
const hasWindowModeWarning = computed(
  () => Boolean(store.windowMode?.found && !store.windowMode.overlayCompatible)
);

function toggleRecorder(target: RecorderTarget) {
  recorderRevision[target]++;
  if (recordingTarget.value === target) {
    cancelRecorder(target);
    return;
  }
  recordingTarget.value = target;
  hints[target] = {
    text:
      target === "ocr"
        ? "请按下单键或 Ctrl/Alt/Shift 组合键（Esc 取消，Backspace 清除绑定）"
        : "请按下单键或 Ctrl/Alt/Shift 组合键（Esc 取消）",
    tone: "muted",
  };
}

function cancelRecorder(target: RecorderTarget) {
  if (recordingTarget.value === target) {
    recordingTarget.value = null;
    hints[target] = null;
  }
}

async function saveHotkey(target: RecorderTarget, combo: string) {
  recordingTarget.value = null;
  const revision = recorderRevision[target];
  const savedBefore = store.savedLayoutRevision;
  const hotkey = target === "side" ? "toggleSideHotkey" : "ocrHotkey";
  hints[target] = { text: "正在保存快捷键…", tone: "muted" };
  const ok = await store.saveLayout(
    { [hotkey]: combo },
    combo ? `已保存快捷键 ${combo}` : "已保存手动 OCR 热键设置"
  );
  if (revision !== recorderRevision[target]) return;
  hints[target] = ok ? { combo } : { combo, failedAt: savedBefore };
}

function onRecorderKeydown(target: RecorderTarget, e: KeyboardEvent) {
  if (recordingTarget.value !== target) return;
  if (e.altKey && !e.ctrlKey && !e.shiftKey && e.code === "F4") {
    cancelRecorder(target);
    return;
  }
  e.preventDefault();
  e.stopPropagation();

  const setHint = (text: string, tone: Hint["tone"]) => {
    hints[target] = { text, tone };
  };

  if (e.key === "Escape") {
    recordingTarget.value = null;
    setHint("已取消录制", "muted");
    return;
  }

  if (e.key === "Backspace" && target === "ocr") {
    return saveHotkey("ocr", "");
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

  return saveHotkey(target, combo);
}

// Every layout save carries the hotkeys. A later save can confirm a key that
// failed earlier, and the native registration may finish after either reply.
function recorderHint(target: RecorderTarget): Hint | null {
  const result = hints[target];
  if (!result || "text" in result) return result;
  if (result.failedAt != null && store.savedLayoutRevision <= result.failedAt) {
    return { text: result.combo ? `未能保存快捷键 ${result.combo}` : "未能解除快捷键", tone: "error" };
  }
  const { combo } = result;
  if ((target === "side" ? store.layout.toggleSideHotkey : store.layout.ocrHotkey) !== combo) return null;

  const st = store.hotkeyStatus;
  if (!store.inTauri) {
    return { text: "浏览器预览模式无法检测系统快捷键", tone: "muted" };
  }
  if (st?.pending) {
    return { text: "快捷键已保存，系统注册待确认", tone: "muted" };
  }
  if (!combo) {
    return !st || st.ocrCombo || st.ocrBound
      ? { text: "尚未确认解除绑定，请重新检测", tone: "warn" }
      : { text: "已解除绑定（默认仅自动检测，不占系统热键）", tone: "muted" };
  }
  if (!st || (target === "side" ? st.sideCombo : st.ocrCombo) !== combo) {
    return { text: `尚未确认 ${combo} 生效，请重新检测`, tone: "warn" };
  }
  const bound = target === "side" ? st.sideBound : st.ocrBound;
  const err = target === "side" ? st.sideError : st.ocrError;
  if (!bound) {
    return {
      text: err === 1409
        ? `${combo} 已被系统或其他软件占用（Error 1409），请换一个键或加 Alt/Ctrl`
        : `绑定未生效（Win32 Error ${err}），请更换按键`,
      tone: "error",
    };
  }

  if (LOL_HIGH_FREQ_KEYS.has(combo)) {
    return { text: `已绑定 ${combo}，但该键为英雄联盟高频键，建议改用 F 键或加 Alt/Ctrl`, tone: "warn" };
  }
  return { text: `${combo} 已绑定`, tone: "ok" };
}

async function runHealthCheck() {
  checkingHealth.value = true;
  try {
    await Promise.all([
      store.checkWindowMode(),
      store.refreshHotkeyStatus(),
      store.refreshOcrEngineStatus(true),
    ]);
  } catch (err) {
    console.error("[SettingsView] health check failed:", err);
  } finally {
    checkingHealth.value = false;
  }
}

async function toggleSurface(key: SurfaceKey) {
  const box = store.layout[key];
  await store.saveLayout({ [key]: { ...box, enabled: !box.enabled } });
}

async function toggleAutoDetect() {
  await store.saveLayout({ autoDetectAugments: !store.layout.autoDetectAugments });
}

async function setBuildDock(dock: "right" | "left") {
  if ((store.layout.buildDock ?? "right") === dock) return;
  await store.saveLayout(
    { buildDock: dock },
    dock === "left" ? "实时出装已切至左侧停靠" : "实时出装已切至右侧停靠"
  );
}

async function setDraftRatingSource(source: "highElo" | "hex101") {
  if ((store.layout.draftRatingSource ?? "highElo") === source) return;
  await store.saveLayout({ draftRatingSource: source });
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
  await store.saveLayout(
    { disabledTacticalRuleGroups: Array.from(current) },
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
  hints.side = null;
  hints.ocr = null;
  recorderRevision.side++;
  recorderRevision.ocr++;
  await store.resetLayout();
}

onUnmounted(() => {
  if (resetArmTimer) clearTimeout(resetArmTimer);
  if (opacityTimer !== null) {
    clearTimeout(opacityTimer);
    opacityTimer = null;
    void store.saveLayout();
  }
});
</script>

<template>
  <div class="mx-auto flex max-w-[1440px] flex-col gap-3 pb-2">
    <!-- Single-Line Health Status Strip (Expands to Warning Banner ONLY on Anomaly) -->
    <div class="gilded-frame chamfer-md">
      <div class="chamfer-md flex flex-wrap items-center justify-between gap-2 bg-[#13110f] px-3.5 py-2.5 text-[12px]">
        <div class="flex flex-wrap items-center gap-3.5">
          <span
            class="inline-flex items-center gap-1.5 whitespace-nowrap font-semibold"
            :class="
              !store.windowMode
                ? 'text-[#a99e8e]'
                : store.windowMode.overlayCompatible
                  ? 'text-[#52e0a8]'
                  : 'text-[#f0d9a0]'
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
            class="inline-flex items-center gap-1.5 whitespace-nowrap font-semibold"
            :class="
              !store.ocrEngineStatus
                ? 'text-[#a99e8e]'
                : store.ocrEngineStatus.paddleReady
                  ? 'text-[#52e0a8]'
                  : store.ocrEngineStatus?.downloading
                    ? 'text-[#f0d9a0]'
                    : 'text-[#fda4af]'
            "
            :title="store.ocrEngineStatus?.lastError ?? undefined"
          >
            <Sparkles class="h-3.5 w-3.5" />
            {{
              !store.ocrEngineStatus
                ? "PaddleOCR 状态检测中…"
                : store.ocrEngineStatus.paddleReady
                  ? `PaddleOCR ${
                      store.ocrEngineStatus.v5Ready && store.ocrEngineStatus.v4Ready
                        ? "v5+v4"
                        : store.ocrEngineStatus.v5Ready
                          ? "v5"
                          : "v4"
                    } 就绪${store.ocrEngineStatus.iconTemplatesCount ? ` · ${store.ocrEngineStatus.iconTemplatesCount} 图标双校验` : ""}`
                  : store.ocrEngineStatus?.downloading
                    ? "PaddleOCR 模型初始化中…"
                    : "PaddleOCR 未就绪（点右侧重新体检重试）"
            }}
          </span>

          <span class="inline-flex items-center gap-1 whitespace-nowrap text-[#a99e8e]">
            <ShieldCheck class="h-3.5 w-3.5 text-[#d8b46a]" />
            L0/L1 纯只读
          </span>
        </div>

        <button
          type="button"
          class="chamfer-sm inline-flex cursor-pointer items-center gap-1.5 whitespace-nowrap border border-[#9a7b42]/45 bg-[#191613] px-2.5 py-1 text-[12px] font-semibold text-[#f5efe6] transition-colors hover:border-[#d8b46a] hover:bg-[#241d13] hover:text-[#f0d9a0]"
          :disabled="checkingHealth"
          @click="runHealthCheck"
        >
          <RefreshCw class="h-3 w-3" :class="checkingHealth ? 'animate-spin' : ''" />
          重新体检
        </button>
      </div>
    </div>

    <!-- Conditional Warning Banner: PaddleOCR Init Error -->
    <div
      v-if="store.ocrEngineStatus && !store.ocrEngineStatus.paddleReady && !store.ocrEngineStatus.downloading && store.ocrEngineStatus.lastError"
      class="chamfer-sm flex items-start gap-2.5 border border-[#d9778a]/55 border-l-[3px] border-l-[#d9778a] bg-[#141111] px-3.5 py-2.5 text-[12px] text-[#fda4af]"
    >
      <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0 text-[#d9778a]" />
      <div class="min-w-0 flex-1">
        <div class="font-bold">PaddleOCR 引擎初始化失败</div>
        <div class="mt-0.5 break-words text-[12px] opacity-90">
          {{ store.ocrEngineStatus.lastError }}
        </div>
      </div>
    </div>

    <!-- Conditional Warning Banner: Elevated LoL / WeGame -->
    <div
      v-if="hasElevationWarning"
      class="chamfer-sm flex flex-wrap items-center justify-between gap-2 border border-[#d8b46a]/55 border-l-[3px] border-l-[#d8b46a] bg-[#241b0b] px-3.5 py-2.5 text-[12px] text-[#f0d9a0]"
    >
      <div class="min-w-0 flex-1">
        <div class="font-bold">检测到 WeGame / 英雄联盟以管理员权限运行</div>
        <div class="mt-0.5 text-[12px] text-[#f5efe6]/85">
          Windows UIPI 会拦截普通权限软件在游戏焦点下接收全局快捷键，建议以管理员身份重启 LeagueKit。
        </div>
      </div>
      <button
        type="button"
        class="chamfer-sm shrink-0 cursor-pointer whitespace-nowrap border border-[#d8b46a] bg-[#2a2112] px-3 py-1.5 text-[12px] font-bold text-[#f0d9a0] transition-colors hover:border-[#f0d9a0] hover:bg-[#241d13]"
        @click="store.relaunchAsAdmin"
      >
        管理员重启
      </button>
    </div>

    <!-- Conditional Warning Banner: Exclusive Fullscreen -->
    <div
      v-if="hasWindowModeWarning && store.windowMode"
      class="chamfer-sm flex items-start gap-2.5 border border-[#d8b46a]/50 border-l-[3px] border-l-[#d8b46a] bg-[#241b0b] px-3.5 py-2.5 text-[12px] text-[#f0d9a0]"
    >
      <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0 text-[#d8b46a]" />
      <div class="min-w-0">
        <div class="font-bold">{{ store.windowMode.modeLabel }}</div>
        <div class="mt-0.5 text-[#f5efe6]/85">{{ store.windowMode.advisory }}</div>
      </div>
    </div>

    <!-- Main 12-Column Two-Column Console Grid (Left 6: Hotkeys + Overlays | Right 6: KIWI Data + Built-in Rules) -->
    <div class="grid grid-cols-1 items-start gap-3.5 lg:grid-cols-12">
      <!-- Left 6 Columns: Card 1 (Hotkeys) + Card 2 (In-Game Overlays) -->
      <div class="flex flex-col gap-3.5 lg:col-span-6">
        <!-- Card 1: Hotkeys (Classic Recorder + 1B Collapsible OCR Fallback) -->
        <section class="gilded-frame chamfer-lg">
          <div class="chamfer-lg bg-[#13110f] p-4">
        <div class="mb-3 flex items-center justify-between gap-2">
          <div class="flex items-center gap-2 text-[14px]">
            <span class="diamond-rivet" />
            <Keyboard class="h-4 w-4 text-[#d8b46a]" />
            <span class="whitespace-nowrap font-bold tracking-wide text-[#f0d9a0]">快捷键</span>
          </div>
          <span class="text-[12px] text-[#a99e8e]">点击键位后按下新快捷键</span>
        </div>

        <!-- Primary Hotkey: Toggle Side Overlays -->
        <div class="chamfer-sm flex flex-wrap items-center justify-between gap-3 border border-[#9a7b42]/25 bg-[#191613] px-3.5 py-2.5">
          <div class="min-w-0 flex-1">
            <div class="text-[13px] font-semibold text-[#f5efe6]">选人提示与局内侧栏</div>
            <div class="mt-0.5 text-[12px] text-[#a99e8e]">
              控制选人、实时出装和本局十人，再按一次恢复。<br />
              <span
                class="num font-tech font-semibold"
                :class="
                  !store.hotkeyStatus || store.hotkeyStatus.pending
                    ? 'text-[#a99e8e]'
                    : store.hotkeyStatus.sideBound
                      ? 'text-[#52e0a8]'
                      : 'text-[#fda4af]'
                "
              >
                {{
                  store.hotkeyStatus?.pending
                    ? "注册待确认"
                    : !store.hotkeyStatus
                      ? store.layout.toggleSideHotkey || "未设置"
                      : store.hotkeyStatus.sideBound
                        ? `已生效 · ${store.hotkeyStatus.sideCombo}`
                        : store.hotkeyStatus.sideError ? `未生效（${store.hotkeyStatus.sideError}）` : "未设置"
                }}
              </span>
            </div>
            <div
              v-if="sideHint"
              class="mt-1 text-[12px]"
              :class="{
                'text-[#52e0a8]': sideHint.tone === 'ok',
                'text-[#f0d9a0]': sideHint.tone === 'warn',
                'text-[#fda4af]': sideHint.tone === 'error',
                'text-[#a99e8e]': sideHint.tone === 'muted',
              }"
            >
              {{ sideHint.text }}
            </div>
          </div>

          <button
            type="button"
            class="num font-tech chamfer-sm min-w-[148px] shrink-0 cursor-pointer whitespace-nowrap px-3 py-1.5 text-center text-[13px] font-bold tracking-wide transition-all outline-none focus-visible:border-[#f0d9a0] focus-visible:bg-[#241d13]"
            :class="
              recordingTarget === 'side'
                ? 'border-2 border-[#c084fc] bg-[#1e132b] text-[#e9d5ff]'
                : 'border border-[#d8b46a] bg-[#0b0a09] text-[#f0d9a0] hover:border-[#f0d9a0] hover:bg-[#191613]'
            "
            @click="toggleRecorder('side')"
            @keydown="onRecorderKeydown('side', $event)"
            @blur="cancelRecorder('side')"
          >
            {{
              recordingTarget === "side"
                ? "请按键 (Esc 取消)…"
                : store.layout.toggleSideHotkey || "未设置"
            }}
          </button>
        </div>

        <!-- 1B Advanced Collapsible Fallback: Optional Manual OCR Hotkey & Auto-Detect Toggle -->
        <details class="chamfer-sm group mt-2.5 border border-[#9a7b42]/25 bg-[#191613] px-3.5 py-2.5">
          <summary
            class="flex cursor-pointer list-none items-center justify-between gap-2 text-[12px] text-[#a99e8e] transition-colors hover:text-[#f5efe6]"
          >
            <span class="inline-flex items-center gap-1.5 font-semibold">
              <ChevronDown class="h-3.5 w-3.5 text-[#d8b46a] transition-transform group-open:rotate-180" />
              强化识别与手动快捷键
            </span>
            <span
              class="chamfer-sm whitespace-nowrap border px-2 py-0.5 text-[12px] font-semibold"
              :class="
                store.layout.autoDetectAugments
                  ? 'border-[#d8b46a]/50 bg-[#241d13] text-[#f0d9a0]'
                  : 'border-[#9a7b42]/30 bg-[#13110f] text-[#a99e8e]'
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

          <div class="mt-3 flex flex-col gap-2.5 border-t border-[#9a7b42]/20 pt-3">
            <div class="flex flex-wrap items-center justify-between gap-3">
              <div class="min-w-0 flex-1">
                <div class="text-[13px] font-semibold text-[#f5efe6]">手动识别强化</div>
                <div class="mt-0.5 text-[12px] text-[#a99e8e]">
                  默认不绑定、零热键占用；仅在存活延迟开卡或按 Esc 后想重唤时按需录制，按 Backspace 清除
                </div>
                <div
                  v-if="ocrHint"
                  class="mt-1 text-[12px]"
                  :class="{
                    'text-[#52e0a8]': ocrHint.tone === 'ok',
                    'text-[#f0d9a0]': ocrHint.tone === 'warn',
                    'text-[#fda4af]': ocrHint.tone === 'error',
                    'text-[#a99e8e]': ocrHint.tone === 'muted',
                  }"
                >
                  {{ ocrHint.text }}
                </div>
              </div>

              <button
                type="button"
                class="num font-tech chamfer-sm min-w-[148px] shrink-0 cursor-pointer whitespace-nowrap px-3 py-1.5 text-center text-[13px] font-bold tracking-wide transition-all outline-none focus-visible:border-[#f0d9a0] focus-visible:bg-[#241d13]"
                :class="
                  recordingTarget === 'ocr'
                    ? 'border-2 border-[#c084fc] bg-[#1e132b] text-[#e9d5ff]'
                    : store.layout.ocrHotkey
                      ? 'border border-[#d8b46a] bg-[#0b0a09] text-[#f0d9a0] hover:border-[#f0d9a0] hover:bg-[#191613]'
                      : 'border border-[#9a7b42]/45 bg-[#0b0a09] text-[#a99e8e] hover:border-[#d8b46a] hover:text-[#f0d9a0]'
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

            <div class="flex items-center justify-between gap-3 border-t border-[#9a7b42]/20 pt-2.5">
              <div>
                <div class="text-[13px] font-semibold text-[#f5efe6]">自动检测强化选项</div>
                <div class="mt-0.5 text-[12px] text-[#a99e8e]">
                  仅开局泉水与每次阵亡/复活 20s 窗口静默检测（无 4 轮上限），正常团战 0 截屏
                </div>
              </div>
              <button
                type="button"
                role="switch"
                aria-label="自动检测强化选项"
                :aria-checked="store.layout.autoDetectAugments"
                class="relative h-[20px] w-[38px] shrink-0 cursor-pointer border transition-colors"
                :class="
                  store.layout.autoDetectAugments
                    ? 'border-[#d8b46a] bg-[#241d13]'
                    : 'border-[#9a7b42]/35 bg-[#0b0a09]'
                "
                @click="toggleAutoDetect"
              >
                <span
                  class="absolute top-[3px] h-[12px] w-[12px] transition-all"
                  :class="
                    store.layout.autoDetectAugments
                      ? 'left-[21px] bg-[#f0d9a0]'
                      : 'left-[3px] bg-[#a99e8e]/70'
                  "
                />
              </button>
            </div>
          </div>
        </details>
      </div>
    </section>

        <!-- Card 2: In-Game Overlays (5 Toggles + Build Dock Side + Opacity + Preview) -->
        <section class="gilded-frame chamfer-lg">
          <div class="chamfer-lg bg-[#13110f] p-4">
        <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2 text-[14px]">
            <span class="diamond-rivet" />
            <Layers class="h-4 w-4 text-[#d8b46a]" />
            <span class="whitespace-nowrap font-bold tracking-wide text-[#f0d9a0]">游戏内浮层</span>
          </div>

          <div class="flex items-center gap-1.5">
            <button
              type="button"
              class="num font-tech chamfer-sm inline-flex cursor-pointer items-center gap-1.5 whitespace-nowrap border border-[#d8b46a]/65 bg-[#241d13] px-2.5 py-1 text-[12px] font-semibold text-[#f0d9a0] transition-colors hover:border-[#f0d9a0] hover:bg-[#2a2112]"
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
              class="chamfer-sm inline-flex cursor-pointer items-center gap-1 whitespace-nowrap border border-[#9a7b42]/35 bg-[#191613] px-2.5 py-1 text-[12px] font-semibold text-[#a99e8e] transition-colors hover:border-[#9a7b42]/65 hover:text-[#f5efe6]"
              @click="store.hideOverlaysNow"
            >
              <EyeOff class="h-3.5 w-3.5" />
              隐藏
            </button>
          </div>
        </div>

        <!-- 5 Surface Toggle Cards -->
        <div class="mb-2.5 grid grid-cols-1 gap-2 sm:grid-cols-2">
          <button
            v-for="s in surfaceMeta"
            :key="s.key"
            type="button"
            role="switch"
            :aria-checked="store.layout[s.key].enabled"
            :aria-label="`切换${s.label}浮层`"
            class="chamfer-sm flex cursor-pointer items-center justify-between gap-2 border px-3 py-2.5 text-left transition-colors"
            :class="
              store.layout[s.key].enabled
                ? 'border-[#d8b46a]/50 bg-[#241d13] hover:border-[#d8b46a]/80'
                : 'border-[#9a7b42]/20 bg-[#191613] opacity-75 hover:border-[#9a7b42]/45 hover:opacity-100'
            "
            @click="toggleSurface(s.key)"
          >
            <div class="min-w-0">
              <div class="whitespace-nowrap text-[13px] font-semibold text-[#f5efe6]">{{ s.label }}</div>
              <div class="mt-0.5 truncate text-[12px] text-[#a99e8e]">{{ s.desc }}</div>
            </div>
            <span
              class="relative h-[18px] w-[34px] shrink-0 border transition-colors"
              :class="
                store.layout[s.key].enabled
                  ? 'border-[#d8b46a] bg-[#241d13]'
                  : 'border-[#9a7b42]/35 bg-[#0b0a09]'
              "
            >
              <span
                class="absolute top-[3px] h-[10px] w-[10px] transition-all"
                :class="
                  store.layout[s.key].enabled
                    ? 'left-[19px] bg-[#f0d9a0]'
                    : 'left-[3px] bg-[#a99e8e]/70'
                "
              />
            </span>
          </button>
        </div>

        <!-- Build Overlay Dock Side -->
        <div class="chamfer-sm mb-2 flex flex-wrap items-center justify-between gap-2 border border-[#9a7b42]/25 bg-[#191613] px-3.5 py-2.5">
          <div>
            <div class="text-[13px] font-semibold text-[#f5efe6]">实时出装停靠边</div>
            <div class="mt-0.5 text-[12px] text-[#a99e8e]">
              默认停靠右侧避开小地图；左置小地图玩家可切到左侧（开启十人速览时自动镜像错开）
            </div>
          </div>
          <div class="mac-segmented chamfer-sm">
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
        <div class="chamfer-sm flex flex-wrap items-center justify-between gap-3 border border-[#9a7b42]/25 bg-[#191613] px-3.5 py-2.5">
          <div>
            <div class="text-[13px] font-semibold text-[#f5efe6]">全局浮层不透明度</div>
            <div class="mt-0.5 text-[12px] text-[#a99e8e]">同时调整所有浮窗</div>
          </div>
          <div class="flex items-center gap-3">
            <input
              v-model.number="store.layout.opacity"
              type="range"
              aria-label="全局浮层不透明度"
              min="0.55"
              max="0.98"
              step="0.01"
              class="mac-range w-[160px]"
              @input="onOpacityInput"
            />
            <b class="num font-tech w-10 whitespace-nowrap text-right text-[13px] font-bold text-[#f0d9a0]">
              {{ Math.round(store.layout.opacity * 100) }}%
            </b>
          </div>
        </div>
          </div>
        </section>
      </div>

      <!-- Right 6 Columns: Card 3 (KIWI Data Preferences & Always-Visible Built-in Tactical Rules Catalog) -->
      <section class="gilded-frame chamfer-lg flex flex-col lg:col-span-6">
        <div class="chamfer-lg flex flex-1 flex-col bg-[#13110f] p-4">
          <div class="mb-3 flex items-center justify-between gap-2">
            <div class="flex items-center gap-2 text-[14px]">
              <span class="diamond-rivet" />
              <span class="whitespace-nowrap font-bold tracking-wide text-[#f0d9a0]">海斗数据与联动规则</span>
            </div>
            <span class="whitespace-nowrap text-[12px] text-[#a99e8e]">内置引擎统一维护 · 随版本校验</span>
          </div>

          <!-- Draft Rating Source -->
          <div class="chamfer-sm mb-3 flex flex-wrap items-center justify-between gap-2 border border-[#9a7b42]/25 bg-[#191613] px-3.5 py-2.5">
            <div>
              <div class="text-[13px] font-semibold text-[#f5efe6]">海斗选人英雄评级口径</div>
              <div class="mt-0.5 text-[12px] text-[#a99e8e]">
                选人胜率与英雄排名使用以下数据源
              </div>
            </div>
            <div class="mac-segmented chamfer-sm">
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

          <details class="chamfer-sm group border border-[#9a7b42]/25 bg-[#191613] p-3.5">
            <summary class="flex cursor-pointer flex-wrap items-center justify-between gap-2 text-[13px] text-[#f5efe6]">
              <span class="inline-flex items-center gap-1.5 font-semibold">
                <Sparkles class="h-3.5 w-3.5 text-[#d8b46a]" />
                海斗出装联动规则 ▾
              </span>
              <span
                class="num font-tech chamfer-sm whitespace-nowrap border border-[#d8b46a]/45 bg-[#241d13] px-2 py-0.5 text-[12px] font-semibold text-[#f0d9a0]"
              >
                已启用 {{ enabledGroupCount }} / {{ store.tacticalRuleCatalog.length }} 组（共 {{ totalBuiltinRuleCount }} 条）
              </span>
            </summary>

            <!-- Category Filter Pills -->
            <div class="my-2 flex flex-wrap items-center gap-1.5">
              <button
                v-for="cat in ruleCategories"
                :key="cat"
                type="button"
                class="chamfer-sm cursor-pointer whitespace-nowrap border px-2 py-0.5 text-[12px] font-semibold transition-colors"
                :class="
                  activeCategory === cat
                    ? 'border-[#d8b46a] bg-[#241d13] text-[#f0d9a0]'
                    : 'border-[#9a7b42]/25 bg-[#13110f] text-[#a99e8e] hover:border-[#9a7b42]/55 hover:text-[#f5efe6]'
                "
                @click="activeCategory = cat"
              >
                {{ cat }}
              </button>
            </div>

            <!-- Search Box -->
            <div class="relative mb-2.5">
              <Search
                class="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-[#d8b46a]/80"
              />
              <input
                v-model="ruleSearch"
                type="text"
                placeholder="搜索强化、装备或门控（如：装甲冲击、界弓、沃格勒特、尤里卡）…"
                class="chamfer-sm w-full border border-[#9a7b42]/35 bg-[#0b0a09] py-1.5 pl-8 pr-3 text-[12px] text-[#f5efe6] placeholder-[#a99e8e] outline-none transition-colors focus:border-[#d8b46a]"
              />
            </div>

            <!-- Rule Group List -->
            <div class="flex max-h-[365px] flex-col gap-1.5 overflow-y-auto pr-0.5">
              <div
                v-for="rule in filteredRuleGroups"
                :key="rule.id"
                class="chamfer-sm flex items-start justify-between gap-3 border px-3 py-2 transition-colors"
                :class="
                  disabledRuleSet.has(rule.id)
                    ? 'border-[#9a7b42]/20 bg-[#0e0c0a]'
                    : 'border-[#9a7b42]/25 bg-[#13110f]'
                "
              >
                <div class="min-w-0 flex-1">
                  <div class="flex flex-wrap items-center gap-1.5 text-[13px] font-semibold">
                    <span
                      :class="
                        disabledRuleSet.has(rule.id)
                          ? 'line-through text-[#a99e8e]'
                          : 'text-[#f5efe6]'
                      "
                    >
                      {{ rule.title }}
                    </span>
                    <span
                      v-if="disabledRuleSet.has(rule.id)"
                      class="whitespace-nowrap border border-[#d9778a]/45 bg-[#141111] px-1.5 py-[1px] text-[12px] font-semibold text-[#fda4af]"
                    >
                      已屏蔽
                    </span>
                    <span
                      class="chamfer-sm whitespace-nowrap border border-[#d8b46a]/45 bg-[#241b0b] px-1.5 py-[1px] text-[12px] font-semibold text-[#f0d9a0]"
                    >
                      {{ rule.gateBadge }}
                    </span>
                    <span class="num font-tech whitespace-nowrap text-[12px] font-normal text-[#a99e8e]">
                      {{ rule.ruleCount }} 条
                    </span>
                  </div>
                  <div class="mt-0.5 text-[12px] leading-relaxed text-[#a99e8e]">
                    {{ rule.detail }}
                  </div>
                </div>

                <button
                  type="button"
                  role="switch"
                  :aria-checked="!disabledRuleSet.has(rule.id)"
                  :aria-label="`切换${rule.title}联动规则`"
                  class="relative mt-0.5 h-[18px] w-[34px] shrink-0 cursor-pointer border transition-colors"
                  :class="
                    !disabledRuleSet.has(rule.id)
                      ? 'border-[#d8b46a] bg-[#241d13]'
                      : 'border-[#9a7b42]/35 bg-[#0b0a09]'
                  "
                  @click="toggleRuleGroup(rule.id)"
                >
                  <span
                    class="absolute top-[3px] h-[10px] w-[10px] transition-all"
                    :class="
                      !disabledRuleSet.has(rule.id)
                        ? 'left-[19px] bg-[#f0d9a0]'
                        : 'left-[3px] bg-[#a99e8e]/70'
                    "
                  />
                </button>
              </div>

              <div
                v-if="filteredRuleGroups.length === 0"
                class="py-6 text-center text-[12px] text-[#a99e8e]"
              >
                未找到匹配的内置联动规则
              </div>
            </div>
          </details>
        </div>
      </section>
    </div>

    <!-- Footer: Anchor Status, Changelog & Safe Reset -->
    <div class="gilded-frame chamfer-sm">
      <div class="chamfer-sm flex flex-wrap items-center justify-between gap-2 bg-[#13110f] px-3.5 py-2.5 text-[12px] text-[#a99e8e]">
        <div class="flex flex-wrap items-center gap-x-2.5 gap-y-1">
          <span class="num font-tech whitespace-nowrap">
            {{ store.overlayState.gameWindowFound ? "游戏窗口已锚定" : "未检测到游戏窗" }}
            · 已显 {{ store.overlayState.visibleSurfaces.length }} 面
          </span>
        </div>

        <div class="flex items-center gap-2">
          <button
            type="button"
            class="num font-tech chamfer-sm inline-flex cursor-pointer items-center gap-1.5 whitespace-nowrap border border-[#9a7b42]/40 bg-[#191613] px-3 py-1.5 text-[12px] font-semibold text-[#f5efe6] transition-colors hover:border-[#d8b46a] hover:bg-[#241d13] hover:text-[#f0d9a0]"
            @click="store.openUpdateModal"
          >
            <ScrollText class="h-3.5 w-3.5 text-[#d8b46a]" />
            v{{ store.appVersion }} 更新日志
          </button>

          <button
            type="button"
            class="chamfer-sm inline-flex cursor-pointer items-center gap-1.5 whitespace-nowrap border px-3 py-1.5 text-[12px] font-semibold transition-colors"
            :class="
              confirmResetArmed
                ? 'border-[#d9778a] bg-[#d9778a]/20 text-[#fda4af] hover:bg-[#d9778a]/30'
                : 'border-[#9a7b42]/40 bg-[#191613] text-[#a99e8e] hover:border-[#9a7b42]/70 hover:text-[#f5efe6]'
            "
            @click="handleReset"
          >
            <RotateCcw class="h-3.5 w-3.5" />
            {{ confirmResetArmed ? "再次点击确认恢复默认" : "恢复默认" }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
