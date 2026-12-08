<script setup lang="ts">
import { computed, onUnmounted, ref } from "vue";
import { useAppStore } from "@/stores/app";
import {
  Keyboard,
  MonitorCheck,
  Eye,
  EyeOff,
  Save,
  RotateCcw,
  RefreshCw,
  CheckCircle2,
  AlertTriangle,
  AlignHorizontalJustifyCenter,
  Plus,
  Trash2,
  Download,
} from "lucide-vue-next";

type SurfaceKey = "augments" | "death" | "build" | "players" | "draft";

const store = useAppStore();
const ocrHotkeyOptions = ["F8", "Alt+`", "F7"];
const sideHotkeyOptions = ["F6", "F9", "Alt+S"];

const surfaceToggles: {
  key: SurfaceKey;
  label: string;
  shortHint: string;
  accent: string;
}[] = [
  { key: "augments", label: "强化三选一", shortHint: "对局内紧贴原生三选一卡片上方", accent: "border-[#f5c97a]/85 bg-[#f5c97a]/16" },
  { key: "death", label: "阵亡提示", shortHint: "对局内顶栏复活倒计时与买装差额", accent: "border-[#ff6961]/75 bg-[#ff453a]/16" },
  { key: "build", label: "实时流派", shortHint: "对局内右侧紧凑出装与加点参考", accent: "border-[#38bdf8]/75 bg-[#38bdf8]/14" },
  { key: "players", label: "本局十人", shortHint: "对局内十人速览（默认关闭，仅保留右侧流派，可按需开启）", accent: "border-[#5eead4]/75 bg-[#5eead4]/14" },
  { key: "draft", label: "选人覆盖层", shortHint: "选人阶段（海斗/大乱斗与峡谷排位自动分流）", accent: "border-[#c084fc]/75 bg-[#a855f7]/16" },
];

const selectedSurface = ref<SurfaceKey>("augments");

const activeBox = computed(() => store.layout[selectedSurface.value]);
const activeSurfaceMeta = computed(
  () => surfaceToggles.find((s) => s.key === selectedSurface.value) ?? surfaceToggles[0]
);

const hasUnsavedChanges = computed(() => JSON.stringify(store.layout) !== store.savedLayoutJson);

function centerActiveHorizontally() {
  const box = store.layout[selectedSurface.value];
  box.x = Number(Math.max(0, (1 - box.w) / 2).toFixed(3));
}

function clampBox(key: SurfaceKey) {
  const box = store.layout[key];
  if (box.x + box.w > 1) {
    box.x = Number(Math.max(0, 1 - box.w).toFixed(3));
  }
  if (box.y + box.h > 1) {
    box.y = Number(Math.max(0, 1 - box.h).toFixed(3));
  }
}

function clampActivePosition() {
  clampBox(selectedSurface.value);
}

async function handleSave() {
  for (const s of surfaceToggles) {
    clampBox(s.key);
  }
  await store.saveLayout();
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
  await store.resetLayout();
}

onUnmounted(() => {
  if (resetArmTimer) clearTimeout(resetArmTimer);
  // Revert unsaved draft edits if user leaves Settings without clicking Save
  if (hasUnsavedChanges.value) {
    store.revertUnsavedLayout();
  }
});

function pctLabel(v: number): string {
  return Math.round(v * 100) + "%";
}

const newRuleTitle = ref("");
const newRuleKeywords = ref("");
const newRuleItems = ref("");
const newRuleAdvice = ref("");
const newRulePriority = ref(false);
const ruleFormError = ref<string | null>(null);

const canAddRule = computed(
  () =>
    newRuleTitle.value.trim().length > 0 &&
    newRuleKeywords.value.trim().length > 0 &&
    newRuleAdvice.value.trim().length > 0
);

function addSpecialBuildRule() {
  ruleFormError.value = null;
  const title = newRuleTitle.value.trim();
  const kws = Array.from(
    new Set(
      newRuleKeywords.value
        .split(/[,，、\s]+/)
        .map((s) => s.trim())
        .filter(Boolean)
    )
  );
  const advice = newRuleAdvice.value.trim();
  if (!title || kws.length === 0 || !advice) {
    ruleFormError.value = "请填写规则标题、强化关键词与出装提示文案";
    return;
  }
  const rawTokens = newRuleItems.value
    .split(/[,，、\s]+/)
    .map((s) => s.trim())
    .filter(Boolean);
  const invalidToken = rawTokens.find((t) => !/^\d+$/.test(t));
  if (invalidToken) {
    ruleFormError.value = `装备 ID 格式无效：“${invalidToken}”（仅支持数字，如 3084）`;
    return;
  }
  const itemIds = Array.from(
    new Set(rawTokens.map((t) => Number.parseInt(t, 10)).filter((n) => n > 0))
  );
  store.layout.specialBuildRules.push({
    id: `custom_${Date.now()}`,
    enabled: true,
    title,
    augmentKeywords: kws,
    tooltipAllKeywords: [],
    recommendedItemIds: itemIds,
    advice,
    priorityBeforeCore: newRulePriority.value,
  });
  newRuleTitle.value = "";
  newRuleKeywords.value = "";
  newRuleItems.value = "";
  newRuleAdvice.value = "";
  newRulePriority.value = false;
}

function removeSpecialBuildRule(idx: number) {
  store.layout.specialBuildRules.splice(idx, 1);
}
</script>

<template>
  <div class="mx-auto grid max-w-[1280px] grid-cols-[1fr_1.2fr] gap-5">
    <!-- Left Column: Hotkeys + WindowMode + L2 Policy -->
    <div class="flex flex-col gap-4">
      <!-- Global Hotkeys & Win32 Conflict Audit -->
      <section class="mac-card p-4">
        <div class="mb-3 flex items-center justify-between">
          <div class="flex items-center gap-2 text-[14px] font-semibold text-white">
            <Keyboard class="h-4 w-4 text-[#38bdf8]" />
            <span>全局快捷键与冲突检测</span>
          </div>
          <button
            type="button"
            class="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-white/[0.08] bg-white/[0.05] px-2.5 py-1 text-[12px] font-medium text-[#c7d0de] transition-colors hover:bg-white/[0.1] hover:text-white"
            :disabled="store.hotkeysLoading"
            @click="store.probeHotkeys"
          >
            <RefreshCw class="h-3.5 w-3.5" :class="store.hotkeysLoading ? 'animate-spin' : ''" />
            重新检测
          </button>
        </div>

        <div
          v-if="store.hotkeyStatus?.riotElevated && !store.hotkeyStatus?.selfElevated"
          class="mb-3 flex flex-wrap items-center justify-between gap-2 rounded-[10px] border border-[#f5c97a]/55 bg-[#f5c97a]/12 px-3 py-2 text-[12px] text-[#fde68a]"
        >
          <div class="min-w-0 flex-1">
            <div class="font-semibold">检测到 WeGame / 英雄联盟以管理员权限运行</div>
            <div class="mt-0.5 text-[11.5px] opacity-90">
              Windows UIPI 会拦截普通权限软件在游戏焦点下接收 F6/F8 热键，请以管理员身份重启 LeagueKit。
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

        <div class="mac-well mb-2.5 flex flex-wrap items-center justify-between gap-2 px-3 py-2.5">
          <div>
            <div class="text-[13px] font-medium text-white">海斗强化三选一 OCR 热键</div>
            <div class="mt-0.5 text-[12px] text-[#8d98ab]">
              状态：
              <span
                :class="
                  store.hotkeyStatus
                    ? store.hotkeyStatus.ocrBound
                      ? 'text-[#6ee7b7]'
                      : 'text-[#fb7185]'
                    : 'text-[#8d98ab]'
                "
              >
                {{
                  store.hotkeyStatus
                    ? store.hotkeyStatus.ocrBound
                      ? "已绑定 " + store.hotkeyStatus.ocrCombo
                      : "绑定失败 (" + store.hotkeyStatus.ocrError + ")"
                    : "待检测"
                }}
              </span>
              · 选完强化 OCR 自动消失（刷新自动重扫）
            </div>
            <div v-if="store.ocrEngineStatus" class="mt-1 text-[11.5px] text-[#8d98ab]">
              识别引擎：
              <span
                :class="
                  store.ocrEngineStatus.paddleReady
                    ? 'font-medium text-[#6ee7b7]'
                    : store.ocrEngineStatus.downloading
                      ? 'text-[#fde68a]'
                      : 'text-[#93c5fd]'
                "
              >
                {{
                  store.ocrEngineStatus.paddleReady
                    ? "PaddleOCR ONNX（高精度本地模型）"
                    : store.ocrEngineStatus.downloading
                      ? "WinRT 备选（PaddleOCR 模型后台下载中…）"
                      : "WinRT 备选引擎"
                }}
              </span>
              <span v-if="store.ocrEngineStatus.iconTemplatesCount > 0" class="text-[#8d98ab]">
                · {{ store.ocrEngineStatus.iconTemplatesCount }} 官方图标双通道校验
              </span>
            </div>
          </div>
          <div class="mac-segmented">
            <button
              v-for="key in ocrHotkeyOptions"
              :key="key"
              type="button"
              class="mac-seg-btn num"
              :class="{ active: store.layout.ocrHotkey === key }"
              @click="store.layout.ocrHotkey = key"
            >
              {{ key }}
            </button>
          </div>
        </div>

        <div class="mac-well mb-3 flex flex-wrap items-center justify-between gap-2 px-3 py-2.5">
          <div>
            <div class="text-[13px] font-medium text-white">海斗自动检测强化三选一弹窗（免按 {{ store.layout.ocrHotkey }}）</div>
            <div class="mt-0.5 text-[12px] text-[#8d98ab]">
              仅在开局泉水与每次阵亡/复活窗口静默巡检（无 4 轮上限，覆盖 21 级 / KDA 集卡），正常团战 0 截屏；选完自动消失
            </div>
          </div>
          <label class="inline-flex cursor-pointer items-center gap-2 text-[12px] font-medium text-white">
            <input
              v-model="store.layout.autoDetectAugments"
              type="checkbox"
              class="h-4 w-4 cursor-pointer accent-[#5eead4]"
            />
            <span>{{ store.layout.autoDetectAugments ? "已开启" : "仅手动热键" }}</span>
          </label>
        </div>

        <div class="mac-well mb-3 flex flex-wrap items-center justify-between gap-2 px-3 py-2.5">
          <div>
            <div class="text-[13px] font-medium text-white">局内侧栏（十人 / 流派）显隐热键</div>
            <div class="mt-0.5 text-[12px] text-[#8d98ab]">
              状态：
              <span
                :class="
                  store.hotkeyStatus
                    ? store.hotkeyStatus.sideBound
                      ? 'text-[#6ee7b7]'
                      : 'text-[#fb7185]'
                    : 'text-[#8d98ab]'
                "
              >
                {{
                  store.hotkeyStatus
                    ? store.hotkeyStatus.sideBound
                      ? "已绑定 " + store.hotkeyStatus.sideCombo
                      : "绑定失败 (" + store.hotkeyStatus.sideError + ")"
                    : "待检测"
                }}
              </span>
            </div>
          </div>
          <div class="mac-segmented">
            <button
              v-for="key in sideHotkeyOptions"
              :key="key"
              type="button"
              class="mac-seg-btn num"
              :class="{ active: store.layout.toggleSideHotkey === key }"
              @click="store.layout.toggleSideHotkey = key"
            >
              {{ key }}
            </button>
          </div>
        </div>

        <div v-if="store.hotkeys.length > 0" class="grid grid-cols-2 gap-1.5">
          <div
            v-for="item in store.hotkeys"
            :key="item.id"
            class="flex items-center justify-between gap-2 rounded-[9px] border px-2.5 py-1.5 text-[12px]"
            :class="
              item.ownedBySelf
                ? 'border-[#38bdf8]/35 bg-[#38bdf8]/10 text-[#93c5fd]'
                : item.free
                  ? 'border-[#30d158]/25 bg-[#30d158]/8 text-[#7be098]'
                  : 'border-[#ff453a]/35 bg-[#ff453a]/10 text-[#ff8a80]'
            "
          >
            <div class="min-w-0">
              <div class="num font-semibold text-white">{{ item.keyCombo }}</div>
              <div class="truncate text-[12px] opacity-80">
                {{ item.recommendedRole ?? item.label }}
              </div>
            </div>
            <span class="shrink-0 text-[12px] font-medium">
              {{ item.ownedBySelf ? "已绑定" : item.free ? "空闲" : "被占用" }}
            </span>
          </div>
        </div>
        <div v-else class="text-[12px] text-[#7c879b]">
          浏览器预览模式无 Win32 RegisterHotKey 权限，桌面端启动自动执行冲突探测。
        </div>
      </section>

      <!-- Game Window Mode Read-Only Check -->
      <section class="mac-card p-4">
        <div class="mb-3 flex items-center justify-between">
          <div class="flex items-center gap-2 text-[14px] font-semibold text-white">
            <MonitorCheck class="h-4 w-4 text-[#5eead4]" />
            <span>英雄联盟窗口模式体检</span>
          </div>
          <button
            type="button"
            class="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-white/[0.08] bg-white/[0.05] px-2.5 py-1 text-[12px] font-medium text-[#c7d0de] transition-colors hover:bg-white/[0.1] hover:text-white"
            @click="store.checkWindowMode"
          >
            <RefreshCw class="h-3.5 w-3.5" />
            重新检测
          </button>
        </div>

        <div
          v-if="store.windowMode"
          class="flex items-start gap-2.5 rounded-[10px] border p-3 text-[12.5px]"
          :class="
            store.windowMode.overlayCompatible
              ? 'border-[#30d158]/30 bg-[#30d158]/8 text-[#a6f0bc]'
              : 'border-[#ffd60a]/35 bg-[#ffd60a]/10 text-[#ffe57f]'
          "
        >
          <CheckCircle2 v-if="store.windowMode.overlayCompatible" class="mt-0.5 h-4 w-4 shrink-0 text-[#30d158]" />
          <AlertTriangle v-else class="mt-0.5 h-4 w-4 shrink-0 text-[#ffd60a]" />
          <div class="min-w-0">
            <div class="font-semibold">{{ store.windowMode.modeLabel }}</div>
            <div class="mt-0.5 text-[12px] opacity-90">{{ store.windowMode.advisory }}</div>
            <div v-if="store.windowMode.configPath" class="mt-1 truncate text-[12px] opacity-70">
              {{ store.windowMode.configPath }}
            </div>
          </div>
        </div>
        <div v-else class="text-[12px] text-[#7c879b]">仅桌面端可执行本地 game.cfg 只读检测。</div>
      </section>

      <!-- App Version & Built-in One-Click Silent Updater -->
      <section class="mac-card p-4">
        <div class="mb-3 flex items-center justify-between">
          <div class="flex items-center gap-2 text-[14px] font-semibold text-white">
            <Download class="h-4 w-4 text-[#38bdf8]" />
            <span>应用版本与在线更新</span>
          </div>
          <button
            type="button"
            class="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-white/[0.08] bg-white/[0.05] px-2.5 py-1 text-[12px] font-medium text-[#c7d0de] transition-colors hover:bg-white/[0.1] hover:text-white disabled:opacity-50"
            :disabled="store.updateChecking || store.updateInstalling"
            @click="store.checkForUpdates(false)"
          >
            <RefreshCw class="h-3.5 w-3.5" :class="store.updateChecking ? 'animate-spin' : ''" />
            {{ store.updateChecking ? "检查中…" : "检查更新" }}
          </button>
        </div>

        <div class="mac-well px-3 py-2.5 text-[12.5px]">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div>
              <div class="font-medium text-white">
                当前版本
                <span class="num ml-1 rounded bg-white/[0.08] px-1.5 py-0.5 text-[11.5px] text-[#7dd3fc]">
                  v{{ store.updateInfo?.currentVersion ?? store.appVersion }}
                </span>
                <span
                  v-if="store.updateInfo?.updateAvailable"
                  class="num ml-1.5 rounded border border-[#38bdf8]/40 bg-[#38bdf8]/15 px-1.5 py-0.5 text-[11.5px] font-semibold text-[#7dd3fc]"
                >
                  → v{{ store.updateInfo.latestVersion }}
                </span>
              </div>
              <div class="mt-1 text-[11.5px] text-[#8d98ab]">
                支持 GitHub 直连与国内加速镜像自动回退，强制 SHA-256 校验后静默覆盖并重启；战绩库、OCR 模型与布局配置全部保留。
              </div>
            </div>
          </div>

          <div
            v-if="store.updateInfo?.updateAvailable"
            class="mt-3 rounded-[10px] border border-[#38bdf8]/35 bg-[#38bdf8]/8 p-3"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="text-[12.5px] font-semibold text-[#e0f2fe]">
                {{ store.updateInfo.releaseName || `LeagueKit v${store.updateInfo.latestVersion}` }}
                <span
                  v-if="store.updateInfo.setupSizeBytes > 0"
                  class="num ml-1.5 text-[11.5px] font-normal text-[#93c5fd]"
                >
                  ({{ (store.updateInfo.setupSizeBytes / 1048576).toFixed(1) }} MiB)
                </span>
              </div>
              <button
                type="button"
                class="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-[#38bdf8]/60 bg-[#38bdf8]/25 px-3 py-1.5 text-[12px] font-semibold text-white transition-colors hover:bg-[#38bdf8]/35 disabled:cursor-not-allowed disabled:opacity-50"
                :disabled="store.updateInstalling || !store.updateInfo.expectedSha256"
                @click="store.installUpdate"
              >
                <Download class="h-3.5 w-3.5" />
                {{ store.updateInstalling ? "正在更新…" : "立即更新并重启" }}
              </button>
            </div>

            <div
              v-if="store.updateInfo.releaseNotes"
              class="mt-2 max-h-28 overflow-y-auto whitespace-pre-wrap rounded-md bg-black/25 px-2.5 py-2 text-[11.5px] leading-relaxed text-[#cbd5e1]"
            >
              {{ store.updateInfo.releaseNotes }}
            </div>

            <div
              v-if="!store.updateInfo.expectedSha256"
              class="mt-2 text-[11.5px] text-[#fde68a]"
            >
              {{ store.updateInfo.error || "该版本缺少 SHA256SUMS.txt 校验文件，无法自动安装，请前往 GitHub Release 手动下载。" }}
            </div>

            <div v-if="store.updateProgress" class="mt-2.5">
              <div class="flex items-center justify-between text-[11.5px] text-[#bae6fd]">
                <span>{{ store.updateProgress.message }}</span>
                <span v-if="store.updateProgress.stage === 'downloading'" class="num font-semibold">
                  {{ store.updateProgress.percent }}%
                </span>
              </div>
              <div class="mt-1 h-1.5 w-full overflow-hidden rounded-full bg-white/10">
                <div
                  class="h-full rounded-full transition-all duration-200"
                  :class="store.updateProgress.stage === 'error' ? 'bg-[#fb7185]' : 'bg-[#38bdf8]'"
                  :style="{
                    width:
                      store.updateProgress.stage === 'verifying' || store.updateProgress.stage === 'installing'
                        ? '100%'
                        : `${store.updateProgress.percent}%`,
                  }"
                />
              </div>
            </div>
          </div>

          <div
            v-else-if="store.updateInfo && !store.updateInfo.error"
            class="mt-2 flex items-center gap-1.5 text-[12px] text-[#6ee7b7]"
          >
            <CheckCircle2 class="h-3.5 w-3.5 shrink-0" />
            <span>当前已是最新版本（v{{ store.updateInfo.currentVersion }}）</span>
          </div>

          <div
            v-else-if="store.updateInfo?.error"
            class="mt-2 flex items-center gap-1.5 text-[12px] text-[#fde68a]"
          >
            <AlertTriangle class="h-3.5 w-3.5 shrink-0" />
            <span>{{ store.updateInfo.error }}</span>
          </div>
        </div>
      </section>

      <!-- Special Augment Build-Flow Rules (e.g. Armor Crash -> Chain Vests, On-Hit Magic -> Terminus) -->
      <section class="mac-card p-4">
        <div class="mb-2.5 flex items-center justify-between">
          <div>
            <h3 class="text-[13.5px] font-semibold text-white">海斗特殊出装流程规则</h3>
            <p class="mt-0.5 text-[12px] text-[#8d98ab]">
              识别或抓到对应强化后，在三选一与右侧流派浮窗置顶提示特殊出装（修改后点右侧保存生效）
            </p>
          </div>
          <span class="num rounded-full border border-[#f5c97a]/35 bg-[#f5c97a]/10 px-2 py-0.5 text-[12px] font-medium text-[#fcd34d]">
            {{ store.layout.specialBuildRules.length }} 条
          </span>
        </div>

        <div class="flex flex-col gap-2">
          <div
            v-for="(rule, idx) in store.layout.specialBuildRules"
            :key="rule.id"
            class="mac-well flex items-start justify-between gap-2 px-3 py-2 text-[12px]"
          >
            <div class="min-w-0 flex-1">
              <div class="flex flex-wrap items-center gap-1.5">
                <input
                  v-model="rule.enabled"
                  type="checkbox"
                  class="h-3.5 w-3.5 cursor-pointer accent-[#5eead4]"
                />
                <span class="font-semibold text-white">{{ rule.title }}</span>
                <span
                  v-if="rule.priorityBeforeCore"
                  class="rounded bg-[#f5c97a]/18 px-1.5 py-0.5 text-[11px] font-medium text-[#fcd34d]"
                >
                  优先核心装
                </span>
              </div>
              <div class="mt-1 text-[#cbd5e1]">{{ rule.advice }}</div>
              <div class="mt-0.5 text-[11px] text-[#7c879b]">
                触发词：{{
                  rule.augmentKeywords.length
                    ? rule.augmentKeywords.join(" / ")
                    : rule.tooltipAllKeywords.length
                      ? `词条含：${rule.tooltipAllKeywords.join(" + ")}`
                      : "按词条语义"
                }}
                <span v-if="rule.augmentKeywords.length && rule.tooltipAllKeywords.length">
                  · 语义：{{ rule.tooltipAllKeywords.join(" + ") }}
                </span>
                <span v-if="rule.recommendedItemIds.length">
                  · 装备 ID：{{ rule.recommendedItemIds.join(", ") }}
                </span>
              </div>
            </div>
            <button
              v-if="rule.id.startsWith('custom_')"
              type="button"
              title="删除自定义规则"
              class="shrink-0 cursor-pointer rounded p-1 text-[#8d98ab] hover:bg-white/10 hover:text-[#fb7185]"
              @click="removeSpecialBuildRule(idx)"
            >
              <Trash2 class="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        <!-- Add Custom Special Build Rule -->
        <div class="mac-well mt-2.5 flex flex-col gap-1.5 p-2.5 text-[12px]">
          <div class="font-medium text-[#cbd5e1]">新增自定义特殊出装规则</div>
          <div class="grid grid-cols-2 gap-1.5">
            <input
              v-model="newRuleTitle"
              type="text"
              placeholder="规则标题（如：钢化你心→先叠心之钢）"
              class="rounded-md border border-white/12 bg-[#0d121a] px-2 py-1 text-[12px] text-white outline-none focus:border-[#5eead4]"
            />
            <input
              v-model="newRuleKeywords"
              type="text"
              placeholder="强化关键词（逗号分隔，如：钢化你心）"
              class="rounded-md border border-white/12 bg-[#0d121a] px-2 py-1 text-[12px] text-white outline-none focus:border-[#5eead4]"
            />
          </div>
          <div class="grid grid-cols-[1.4fr_0.6fr] gap-1.5">
            <input
              v-model="newRuleAdvice"
              type="text"
              placeholder="出装提示文案（如：优先直奔心之钢叠层）"
              class="rounded-md border border-white/12 bg-[#0d121a] px-2 py-1 text-[12px] text-white outline-none focus:border-[#5eead4]"
            />
            <input
              v-model="newRuleItems"
              type="text"
              placeholder="装备ID（可选, 如 3084）"
              class="rounded-md border border-white/12 bg-[#0d121a] px-2 py-1 text-[12px] text-white outline-none focus:border-[#5eead4]"
            />
          </div>
          <div v-if="ruleFormError" class="text-[11px] font-medium text-[#fda4af]">
            {{ ruleFormError }}
          </div>
          <div class="flex items-center justify-between pt-0.5">
            <label class="inline-flex cursor-pointer items-center gap-1.5 text-[#9aa5b8]">
              <input v-model="newRulePriority" type="checkbox" class="h-3.5 w-3.5 accent-[#f5c97a]" />
              <span>优先于核心装（阵亡买装条优先提示）</span>
            </label>
            <button
              type="button"
              :disabled="!canAddRule"
              class="inline-flex cursor-pointer items-center gap-1 rounded-md border border-[#5eead4]/40 bg-[#5eead4]/14 px-2.5 py-1 text-[12px] font-medium text-[#5eead4] hover:bg-[#5eead4]/24 disabled:cursor-not-allowed disabled:opacity-45"
              @click="addSpecialBuildRule"
            >
              <Plus class="h-3.5 w-3.5" />
              添加规则
            </button>
          </div>
        </div>
      </section>

      <!-- L2 Automation Policy Notice -->
      <section class="mac-card p-4">
        <div class="flex items-center justify-between">
          <span class="text-[13px] font-semibold text-[#f5c97a]">L2 · 对局自动化（默认全部关闭）</span>
          <span class="rounded-full border border-[#f5c97a]/30 bg-[#f5c97a]/10 px-2 py-0.5 text-[12px] font-medium text-[#f5c97a]">
            纯只读模式
          </span>
        </div>
        <p class="mt-1.5 text-[12px] leading-relaxed text-[#9aa5b8]">
          当前运行在 <b class="font-medium text-[#5eead4]">L0 + L1 纯只读观测模式</b>，绝不向 LCU
          发送自动接受、自动选禁人或自动发消息请求。
        </p>
      </section>
    </div>

    <!-- Right Column: Full 5-Surface 16:9 Overlay Layout Editor -->
    <section class="mac-card flex flex-col p-4">
      <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div>
          <h3 class="text-[14px] font-semibold text-white">五面覆盖层位置编辑器（16:9 居中安全盒）</h3>
          <p class="mt-0.5 text-[12px] text-[#8d98ab]">
            点击任意浮层标签或示意框即可切换调节目标；全部采用归一化坐标适配任意分辨率
          </p>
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
                ? "预览中 (" + store.overlayState.previewRemainingSec + "s)"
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

      <!-- Active Surface Selector Bar (All 5 Surfaces Editable!) -->
      <div class="mb-2.5 flex flex-wrap items-center gap-1.5">
        <button
          v-for="s in surfaceToggles"
          :key="s.key"
          type="button"
          class="cursor-pointer rounded-lg border px-2.5 py-1 text-[12px] font-medium transition-colors"
          :class="
            selectedSurface === s.key
              ? 'border-[#38bdf8]/60 bg-[#38bdf8]/18 text-white shadow-[0_0_12px_rgba(56,189,248,0.18)]'
              : 'border-white/[0.08] bg-white/[0.03] text-[#9aa5b8] hover:bg-white/[0.08] hover:text-white'
          "
          @click="selectedSurface = s.key"
        >
          {{ s.label }}
        </button>
      </div>

      <!-- 16:9 Visual Map Showing All 5 Surfaces -->
      <div
        class="relative aspect-video w-full overflow-hidden rounded-xl border border-white/10 bg-[#0b0e14]"
        style="
          background-image:
            linear-gradient(rgba(255, 255, 255, 0.04) 1px, transparent 1px),
            linear-gradient(90deg, rgba(255, 255, 255, 0.04) 1px, transparent 1px);
          background-size: 26px 26px;
        "
      >
        <!-- Subtle Vertical Center Guide Line -->
        <div class="pointer-events-none absolute bottom-0 left-1/2 top-0 w-px -translate-x-1/2 border-l border-dashed border-white/12" />

        <!-- Draft Overlay (shown cleanly when editing draft, or subtle border otherwise) -->
        <button
          v-if="selectedSurface === 'draft'"
          type="button"
          class="absolute flex cursor-pointer flex-col justify-between rounded-xl border-2 border-[#c084fc] bg-[#a855f7]/16 p-2.5 text-left text-[12px] font-semibold text-white shadow-[0_0_20px_rgba(192,132,252,0.22)]"
          :style="{
            left: store.layout.draft.x * 100 + '%',
            top: store.layout.draft.y * 100 + '%',
            width: store.layout.draft.w * 100 + '%',
            height: store.layout.draft.h * 100 + '%',
            opacity: store.layout.draft.enabled ? 1 : 0.35,
          }"
          @click="selectedSurface = 'draft'"
        >
          <div class="flex items-center justify-between">
            <span>选人覆盖层（ChampSelect 独占显示，与局内四面互斥）</span>
            <span class="num text-[11px] font-normal text-[#e9d5ff]">
              {{ pctLabel(store.layout.draft.w) }} × {{ pctLabel(store.layout.draft.h) }}
            </span>
          </div>
          <div class="text-[12px] font-normal text-[#e9d5ff]/80">
            锚定大厅客户端窗口 · 我方 5 槽 + 备战席海斗胜率 / 峡谷十人分路板
          </div>
        </button>

        <template v-else>
          <!-- Death Bar -->
          <button
            type="button"
            class="absolute flex cursor-pointer items-center justify-between rounded-lg border px-2 text-left text-[11px] font-medium text-white transition-all"
            :class="
              selectedSurface === 'death'
                ? 'z-20 border-[#ff6961] bg-[#ff453a]/28 ring-2 ring-[#ff6961]/45'
                : 'border-[#ff6961]/65 bg-[#ff453a]/14 hover:bg-[#ff453a]/22'
            "
            :style="{
              left: store.layout.death.x * 100 + '%',
              top: store.layout.death.y * 100 + '%',
              width: store.layout.death.w * 100 + '%',
              height: Math.max(store.layout.death.h * 100, 8) + '%',
              opacity: store.layout.death.enabled ? 1 : 0.3,
            }"
            @click="selectedSurface = 'death'"
          >
            <span class="truncate">阵亡提示</span>
            <span class="num shrink-0 text-[10.5px] text-[#ffb4ae]">{{ pctLabel(store.layout.death.w) }}</span>
          </button>

          <!-- Centered Augment Bar -->
          <button
            type="button"
            class="absolute flex cursor-pointer flex-col justify-center rounded-lg border px-2 py-0.5 text-left text-[11px] font-semibold text-white transition-all"
            :class="
              selectedSurface === 'augments'
                ? 'z-20 border-[#f5c97a] bg-[#f5c97a]/24 ring-2 ring-[#f5c97a]/45'
                : 'border-[#f5c97a]/75 bg-[#f5c97a]/14 hover:bg-[#f5c97a]/20'
            "
            :style="{
              left: store.layout.augments.x * 100 + '%',
              top: store.layout.augments.y * 100 + '%',
              width: store.layout.augments.w * 100 + '%',
              height: Math.max(store.layout.augments.h * 100, 9.5) + '%',
              opacity: store.layout.augments.enabled ? 1 : 0.3,
            }"
            @click="selectedSurface = 'augments'"
          >
            <div class="flex items-center justify-between gap-2">
              <span class="truncate">强化三选一</span>
              <span class="num shrink-0 text-[10.5px] font-normal text-[#fcd34d]">
                x:{{ store.layout.augments.x.toFixed(3) }} y:{{ store.layout.augments.y.toFixed(3) }} w:{{ pctLabel(store.layout.augments.w) }}
              </span>
            </div>
          </button>

          <!-- Centered Native 3-Card Augment Selection Reference -->
          <div
            class="pointer-events-none absolute grid grid-cols-3 gap-2 rounded-xl border border-dashed border-white/20 bg-white/[0.025] p-2"
            style="left: 21.5%; top: 27.5%; width: 57%; height: 43%"
          >
            <div
              v-for="idx in [1, 2, 3]"
              :key="idx"
              class="flex flex-col items-center justify-center rounded-lg border border-white/10 bg-black/25 text-center"
            >
              <div class="text-[11px] font-medium text-white/75">原生强化卡 {{ idx }}</div>
              <div class="mt-0.5 text-[10.5px] text-[#7c879b]">1:1 居中对齐</div>
            </div>
          </div>

          <!-- Right Build Panel -->
          <button
            type="button"
            class="absolute flex cursor-pointer flex-col items-start justify-start rounded-lg border px-2 py-1 text-left text-[11px] font-medium text-white transition-all"
            :class="
              selectedSurface === 'build'
                ? 'z-20 border-[#38bdf8] bg-[#38bdf8]/24 ring-2 ring-[#38bdf8]/45'
                : 'border-[#38bdf8]/65 bg-[#38bdf8]/12 hover:bg-[#38bdf8]/18'
            "
            :style="{
              left: store.layout.build.x * 100 + '%',
              top: store.layout.build.y * 100 + '%',
              width: store.layout.build.w * 100 + '%',
              height: store.layout.build.h * 100 + '%',
              opacity: store.layout.build.enabled ? 1 : 0.3,
            }"
            @click="selectedSurface = 'build'"
          >
            <span>实时流派参考</span>
            <span class="num mt-0.5 text-[10.5px] font-normal text-[#9aa5b8]">
              {{ pctLabel(store.layout.build.w) }} × {{ pctLabel(store.layout.build.h) }}
            </span>
          </button>

          <!-- Right Players Panel -->
          <button
            type="button"
            class="absolute flex cursor-pointer flex-col items-start justify-start rounded-lg border px-2 py-1 text-left text-[11px] font-medium text-white transition-all"
            :class="
              selectedSurface === 'players'
                ? 'z-20 border-[#5eead4] bg-[#5eead4]/24 ring-2 ring-[#5eead4]/45'
                : 'border-[#5eead4]/65 bg-[#5eead4]/12 hover:bg-[#5eead4]/18'
            "
            :style="{
              left: store.layout.players.x * 100 + '%',
              top: store.layout.players.y * 100 + '%',
              width: store.layout.players.w * 100 + '%',
              height: store.layout.players.h * 100 + '%',
              opacity: store.layout.players.enabled ? 1 : 0.3,
            }"
            @click="selectedSurface = 'players'"
          >
            <span>本局十人速览</span>
            <span class="num mt-0.5 text-[10.5px] font-normal text-[#9aa5b8]">
              {{ pctLabel(store.layout.players.w) }} × {{ pctLabel(store.layout.players.h) }} · {{ store.layout.toggleSideHotkey }}
            </span>
          </button>
        </template>
      </div>

      <!-- Per-Surface Enable Pills + Anchor Status -->
      <div class="mac-well mt-3 flex flex-wrap items-center justify-between gap-2 px-3 py-2">
        <div class="flex flex-wrap items-center gap-1.5">
          <button
            v-for="s in surfaceToggles"
            :key="s.key"
            type="button"
            class="cursor-pointer rounded-full border px-2.5 py-0.5 text-[12px] font-medium transition-colors"
            :class="
              store.layout[s.key].enabled
                ? 'border-[#5eead4]/35 bg-[#5eead4]/12 text-[#5eead4]'
                : 'border-white/[0.08] bg-white/[0.03] text-[#707b8f]'
            "
            @click="store.layout[s.key].enabled = !store.layout[s.key].enabled"
          >
            {{ store.layout[s.key].enabled ? "✓ " : "○ " }}{{ s.label }}
          </button>
        </div>
        <span class="num text-[12px] text-[#8d98ab]">
          {{ store.overlayState.gameWindowFound ? "游戏窗口已锚定" : "未检测到游戏窗" }} · 已显 {{ store.overlayState.visibleSurfaces.length }} 面
        </span>
      </div>

      <!-- Active Surface Context & Precision Sliders (Works for ALL 5 Surfaces!) -->
      <div class="mt-2.5 flex items-center justify-between text-[12px] text-[#9aa5b8]">
        <span>
          正在调节：<b class="text-white">{{ activeSurfaceMeta.label }}</b>（{{ activeSurfaceMeta.shortHint }}）
        </span>
        <button
          type="button"
          class="inline-flex cursor-pointer items-center gap-1 rounded bg-white/[0.06] px-2 py-0.5 text-[12px] text-[#f5c97a] hover:bg-white/[0.12]"
          @click="centerActiveHorizontally"
        >
          <AlignHorizontalJustifyCenter class="h-3.5 w-3.5" />
          水平居中
        </button>
      </div>

      <div class="mt-2 grid grid-cols-2 gap-2.5">
        <div class="mac-well p-2.5">
          <div class="flex items-center justify-between text-[12px] text-[#9aa5b8]">
            <span>水平位置 (x)</span>
            <b class="num text-white">{{ activeBox.x.toFixed(3) }}</b>
          </div>
          <input
            v-model.number="activeBox.x"
            type="range"
            min="0"
            :max="Number(Math.max(0, 1 - activeBox.w).toFixed(3))"
            step="0.005"
            class="mac-range mt-2 w-full"
          />
        </div>

        <div class="mac-well p-2.5">
          <div class="flex items-center justify-between text-[12px] text-[#9aa5b8]">
            <span>垂直位置 (y)</span>
            <b class="num text-white">{{ activeBox.y.toFixed(3) }}</b>
          </div>
          <input
            v-model.number="activeBox.y"
            type="range"
            min="0"
            :max="Number(Math.max(0, 1 - activeBox.h).toFixed(3))"
            step="0.005"
            class="mac-range mt-2 w-full"
          />
        </div>

        <div class="mac-well p-2.5">
          <div class="flex items-center justify-between text-[12px] text-[#9aa5b8]">
            <span>宽度占比 (w)</span>
            <b class="num text-white">{{ pctLabel(activeBox.w) }}</b>
          </div>
          <input
            v-model.number="activeBox.w"
            type="range"
            min="0.14"
            max="1"
            step="0.005"
            class="mac-range mt-2 w-full"
            @input="clampActivePosition"
          />
        </div>

        <div class="mac-well p-2.5">
          <div class="flex items-center justify-between text-[12px] text-[#9aa5b8]">
            <span>高度占比 (h)</span>
            <b class="num text-white">{{ pctLabel(activeBox.h) }}</b>
          </div>
          <input
            v-model.number="activeBox.h"
            type="range"
            min="0.04"
            max="1"
            step="0.005"
            class="mac-range mt-2 w-full"
            @input="clampActivePosition"
          />
        </div>
      </div>

      <div class="mac-well mt-2.5 p-2.5">
        <div class="flex items-center justify-between text-[12px] text-[#9aa5b8]">
          <span>全局浮层不透明度</span>
          <b class="num text-white">{{ Math.round(store.layout.opacity * 100) }}%</b>
        </div>
        <input
          v-model.number="store.layout.opacity"
          type="range"
          min="0.55"
          max="0.98"
          step="0.01"
          class="mac-range mt-2 w-full"
        />
      </div>

      <div class="mt-3.5 flex items-center justify-between border-t border-white/[0.06] pt-3">
        <div class="flex items-center gap-2 text-[12px]">
          <span
            v-if="hasUnsavedChanges"
            class="rounded-md border border-[#f5c97a]/40 bg-[#f5c97a]/12 px-2 py-0.5 font-medium text-[#fcd34d]"
          >
            有未保存修改
          </span>
          <span v-else class="text-[#5eead4]">
            {{ store.saveNotice || "微调后点击保存立即同步到悬浮窗" }}
          </span>
        </div>
        <div class="flex items-center gap-2">
          <button
            v-if="hasUnsavedChanges"
            type="button"
            class="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-white/[0.08] bg-white/[0.04] px-2.5 py-1.5 text-[12px] font-medium text-[#a9b5c6] transition-colors hover:bg-white/[0.1] hover:text-white"
            @click="store.revertUnsavedLayout()"
          >
            放弃修改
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
            {{ confirmResetArmed ? "再次点击确认重置" : "恢复默认" }}
          </button>
          <button
            type="button"
            class="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-[#38bdf8] px-3.5 py-1.5 text-[12px] font-semibold text-[#081018] shadow-[inset_0_1px_0_rgba(255,255,255,0.35)] transition-all hover:bg-[#56cbf9] active:scale-[0.98]"
            @click="handleSave"
          >
            <Save class="h-3.5 w-3.5" />
            保存配置
          </button>
        </div>
      </div>
    </section>
  </div>
</template>
