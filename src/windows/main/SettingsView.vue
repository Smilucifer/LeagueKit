<script setup lang="ts">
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
} from "lucide-vue-next";

const store = useAppStore();
const ocrHotkeyOptions = ["F8", "Alt+`", "F7"];
const sideHotkeyOptions = ["F6", "F9", "Alt+S"];
const surfaceToggles: {
  key: "augments" | "death" | "build" | "players" | "draft";
  label: string;
}[] = [
  { key: "augments", label: "强化三选一" },
  { key: "death", label: "阵亡提示" },
  { key: "build", label: "实时流派" },
  { key: "players", label: "本局十人" },
  { key: "draft", label: "选人覆盖层" },
];

function centerAugmentsHorizontally() {
  store.layout.augments.x = Number(((1 - store.layout.augments.w) / 2).toFixed(3));
}
</script>

<template>
  <div class="mx-auto grid max-w-[1280px] grid-cols-[1fr_1.18fr] gap-5">
    <!-- Left Column: Hotkeys + WindowMode + L2 Policy -->
    <div class="flex flex-col gap-4">
      <!-- Global Hotkeys & Win32 Conflict Audit -->
      <section class="mac-card p-4">
        <div class="mb-3 flex items-center justify-between">
          <div class="flex items-center gap-2 text-[13.5px] font-semibold text-white">
            <Keyboard class="h-4 w-4 text-[#38bdf8]" />
            <span>全局快捷键与冲突检测</span>
          </div>
          <button
            type="button"
            class="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-white/[0.08] bg-white/[0.05] px-2.5 py-1 text-[11px] font-medium text-[#c7d0de] transition-colors hover:bg-white/[0.1] hover:text-white"
            :disabled="store.hotkeysLoading"
            @click="store.probeHotkeys"
          >
            <RefreshCw class="h-3 w-3" :class="store.hotkeysLoading ? 'animate-spin' : ''" />
            重新检测
          </button>
        </div>

        <div class="mac-well mb-2.5 flex flex-wrap items-center justify-between gap-2 px-3 py-2.5">
          <div>
            <div class="text-xs font-medium text-white">海斗强化三选一 OCR 热键</div>
            <div class="mt-0.5 text-[10.5px] text-[#7c879b]">
              紧贴三选一卡片正上方弹出；Esc / 15s 自动收起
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
            <div class="text-xs font-medium text-white">局内侧栏（十人 / 流派）显隐热键</div>
            <div class="mt-0.5 text-[10.5px] text-[#7c879b]">
              状态：{{
                store.hotkeyStatus
                  ? store.hotkeyStatus.sideBound
                    ? "已绑定 " + store.hotkeyStatus.sideCombo
                    : "绑定失败(" + store.hotkeyStatus.sideError + ")"
                  : "待检测"
              }}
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
            class="flex items-center justify-between gap-2 rounded-[9px] border px-2.5 py-1.5 text-[11px]"
            :class="
              item.ownedBySelf
                ? 'border-[#38bdf8]/30 bg-[#38bdf8]/[0.08]'
                : item.free
                  ? 'border-white/[0.06] bg-white/[0.03]'
                  : 'border-[#ff453a]/30 bg-[#ff453a]/[0.08]'
            "
          >
            <div class="min-w-0 truncate">
              <span class="num font-semibold text-white">{{ item.keyCombo }}</span>
              <span class="ml-1.5 text-[10px] text-[#8d98ab]">{{ item.conflictHint || item.label }}</span>
            </div>
            <span
              class="shrink-0 text-[10.5px] font-medium"
              :class="
                item.ownedBySelf
                  ? 'text-[#7dd3fc]'
                  : item.free
                    ? 'text-[#30d158]'
                    : 'text-[#ff6961]'
              "
            >
              {{
                item.ownedBySelf
                  ? "已绑定"
                  : item.free
                    ? "空闲"
                    : "占用(" + item.win32Error + ")"
              }}
            </span>
          </div>
        </div>
        <div
          v-else
          class="mac-well border-dashed p-3 text-center text-xs text-[#7c879b]"
        >
          {{ store.inTauri ? "点击「重新检测」执行 Win32 RegisterHotKey 探测" : "浏览器预览模式无法调用 Win32 热键探测" }}
        </div>
      </section>

      <!-- Game Window Mode Read-Only Audit -->
      <section class="mac-card p-4">
        <div class="mb-2.5 flex items-center justify-between">
          <div class="flex items-center gap-2 text-[13.5px] font-semibold text-white">
            <MonitorCheck class="h-4 w-4 text-[#5eead4]" />
            <span>游戏窗口模式检查</span>
          </div>
          <button
            type="button"
            class="cursor-pointer rounded-lg border border-white/[0.08] bg-white/[0.05] px-2.5 py-1 text-[11px] font-medium text-[#c7d0de] transition-colors hover:bg-white/[0.1] hover:text-white"
            @click="store.checkWindowMode"
          >
            复检
          </button>
        </div>

        <div
          v-if="store.windowMode"
          class="flex items-start gap-2.5 rounded-[10px] border p-3 text-xs"
          :class="
            store.windowMode.overlayCompatible
              ? 'border-[#30d158]/25 bg-[#30d158]/[0.07] text-[#d1fae5]'
              : 'border-[#ffd60a]/30 bg-[#ffd60a]/[0.08] text-[#fef3c7]'
          "
        >
          <CheckCircle2 v-if="store.windowMode.overlayCompatible" class="mt-0.5 h-4 w-4 shrink-0 text-[#30d158]" />
          <AlertTriangle v-else class="mt-0.5 h-4 w-4 shrink-0 text-[#ffd60a]" />
          <div class="min-w-0">
            <div class="font-semibold">{{ store.windowMode.modeLabel }}</div>
            <div class="mt-0.5 text-[11px] opacity-85">{{ store.windowMode.advisory }}</div>
            <div v-if="store.windowMode.configPath" class="mt-1 truncate text-[10px] opacity-65">
              {{ store.windowMode.configPath }}
            </div>
          </div>
        </div>
        <div v-else class="text-xs text-[#7c879b]">仅桌面端可执行本地 game.cfg 只读检测。</div>
      </section>

      <!-- L2 Automation Policy Notice -->
      <section class="mac-card p-4">
        <div class="flex items-center justify-between">
          <span class="text-xs font-semibold text-[#f5c97a]">L2 · 对局自动化（默认全部关闭）</span>
          <span class="rounded-full border border-[#f5c97a]/30 bg-[#f5c97a]/10 px-2 py-0.5 text-[10px] font-medium text-[#f5c97a]">
            M4 可选扩展
          </span>
        </div>
        <p class="mt-1.5 text-[11px] leading-relaxed text-[#9aa5b8]">
          当前运行在 <b class="font-medium text-[#5eead4]">L0 + L1 纯只读观测模式</b>，绝不向 LCU
          发送自动接受、自动选禁人或自动发消息请求。
        </p>
      </section>
    </div>

    <!-- Right Column: Centered 16:9 Overlay Layout Editor -->
    <section class="mac-card flex flex-col p-4">
      <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div>
          <h3 class="text-[13.5px] font-semibold text-white">五面覆盖层位置编辑器（16:9 居中安全盒）</h3>
          <p class="mt-0.5 text-[11px] text-[#7c879b]">
            强化三选一默认严格水平居中（x=0.215, w=0.57），1:1 垂直对齐三张原生强化卡
          </p>
        </div>
        <div class="flex items-center gap-1.5">
          <button
            type="button"
            class="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-[#38bdf8]/35 bg-[#38bdf8]/14 px-2.5 py-1 text-[11px] font-medium text-[#7dd3fc] transition-colors hover:bg-[#38bdf8]/22"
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
            class="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-white/[0.08] bg-white/[0.05] px-2.5 py-1 text-[11px] font-medium text-[#c7d0de] transition-colors hover:bg-white/[0.1] hover:text-white"
            @click="store.hideOverlaysNow"
          >
            <EyeOff class="h-3.5 w-3.5" />
            隐藏
          </button>
        </div>
      </div>

      <!-- 16:9 Visual Map with Centered 3-Card Reference -->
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
        <div class="pointer-events-none absolute bottom-0 left-1/2 top-0 w-px -translate-x-1/2 border-l border-dashed border-white/10" />

        <!-- Death Bar -->
        <div
          class="absolute flex items-center justify-between rounded-lg border border-[#ff6961]/70 bg-[#ff453a]/14 px-2 text-[10px] font-medium text-white"
          :style="{
            left: store.layout.death.x * 100 + '%',
            top: store.layout.death.y * 100 + '%',
            width: store.layout.death.w * 100 + '%',
            height: Math.max(store.layout.death.h * 100, 7.5) + '%',
            opacity: store.layout.death.enabled ? 1 : 0.3,
          }"
        >
          <span>阵亡提示</span>
          <span class="num text-[9px] text-[#ffb4ae]">504×50</span>
        </div>

        <!-- Centered Augment Bar -->
        <div
          class="absolute flex flex-col justify-center rounded-lg border border-[#f5c97a]/85 bg-[#f5c97a]/16 px-2 py-0.5 text-[10px] font-semibold text-white shadow-[0_0_16px_rgba(245,201,122,0.18)]"
          :style="{
            left: store.layout.augments.x * 100 + '%',
            top: store.layout.augments.y * 100 + '%',
            width: store.layout.augments.w * 100 + '%',
            height: store.layout.augments.h * 100 + '%',
            opacity: store.layout.augments.enabled ? 1 : 0.3,
          }"
        >
          <div class="flex items-center justify-between">
            <span>强化三选一 · overlay-augments</span>
            <span class="num text-[9px] font-normal text-[#f5c97a]">
              x:{{ store.layout.augments.x.toFixed(3) }} y:{{ store.layout.augments.y.toFixed(3) }} w:{{ store.layout.augments.w.toFixed(2) }}
            </span>
          </div>
        </div>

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
            <div class="text-[10px] font-medium text-white/70">原生强化卡 {{ idx }}</div>
            <div class="mt-0.5 text-[9px] text-[#7c879b]">1:1 居中对齐</div>
          </div>
        </div>

        <!-- Right Build Panel -->
        <div
          class="absolute rounded-lg border border-[#38bdf8]/70 bg-[#38bdf8]/12 px-2 py-1 text-[10px] font-medium text-white"
          :style="{
            left: store.layout.build.x * 100 + '%',
            top: store.layout.build.y * 100 + '%',
            width: store.layout.build.w * 100 + '%',
            height: store.layout.build.h * 100 + '%',
            opacity: store.layout.build.enabled ? 1 : 0.3,
          }"
        >
          实时流派参考
          <div class="num text-[9px] font-normal text-[#9aa5b8]">414×454</div>
        </div>

        <!-- Right Players Panel -->
        <div
          class="absolute rounded-lg border border-[#38bdf8]/70 bg-[#38bdf8]/12 px-2 py-1 text-[10px] font-medium text-white"
          :style="{
            left: store.layout.players.x * 100 + '%',
            top: store.layout.players.y * 100 + '%',
            width: store.layout.players.w * 100 + '%',
            height: store.layout.players.h * 100 + '%',
            opacity: store.layout.players.enabled ? 1 : 0.3,
          }"
        >
          本局十人速览
          <div class="num text-[9px] font-normal text-[#9aa5b8]">414×273 · {{ store.layout.toggleSideHotkey }}</div>
        </div>
      </div>

      <!-- Per-Surface Enable Pills + Anchor Status -->
      <div class="mac-well mt-3 flex flex-wrap items-center justify-between gap-2 px-3 py-2">
        <div class="flex flex-wrap items-center gap-1.5">
          <button
            v-for="s in surfaceToggles"
            :key="s.key"
            type="button"
            class="cursor-pointer rounded-full border px-2.5 py-0.5 text-[11px] font-medium transition-colors"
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
        <span class="num text-[10.5px] text-[#7c879b]">
          {{ store.overlayState.gameWindowFound ? "RiotWindowClass 已锚定" : "未检测到游戏窗" }} · 已显 {{ store.overlayState.visibleSurfaces.length }} 面
        </span>
      </div>

      <!-- Precision Sliders for Opacity & Augment Card Alignment -->
      <div class="mt-3 grid grid-cols-2 gap-2.5">
        <div class="mac-well p-2.5">
          <div class="flex items-center justify-between text-[10.5px] text-[#8d98ab]">
            <span>强化框水平位置 (x)</span>
            <button
              type="button"
              class="inline-flex cursor-pointer items-center gap-1 rounded bg-white/[0.06] px-1.5 py-0.5 text-[9.5px] text-[#f5c97a] hover:bg-white/[0.12]"
              @click="centerAugmentsHorizontally"
            >
              <AlignHorizontalJustifyCenter class="h-2.5 w-2.5" />
              一键居中
            </button>
          </div>
          <input
            v-model.number="store.layout.augments.x"
            type="range"
            min="0.10"
            max="0.35"
            step="0.005"
            class="mac-range mt-2 w-full"
          />
        </div>

        <div class="mac-well p-2.5">
          <div class="flex items-center justify-between text-[10.5px] text-[#8d98ab]">
            <span>强化框垂直微调 (y)</span>
            <b class="num text-white">{{ store.layout.augments.y.toFixed(3) }}</b>
          </div>
          <input
            v-model.number="store.layout.augments.y"
            type="range"
            min="0.08"
            max="0.30"
            step="0.005"
            class="mac-range mt-2 w-full"
          />
        </div>

        <div class="mac-well p-2.5">
          <div class="flex items-center justify-between text-[10.5px] text-[#8d98ab]">
            <span>强化框宽度 (w)</span>
            <b class="num text-white">{{ Math.round(store.layout.augments.w * 100) }}%</b>
          </div>
          <input
            v-model.number="store.layout.augments.w"
            type="range"
            min="0.44"
            max="0.74"
            step="0.005"
            class="mac-range mt-2 w-full"
          />
        </div>

        <div class="mac-well p-2.5">
          <div class="flex items-center justify-between text-[10.5px] text-[#8d98ab]">
            <span>浮层不透明度</span>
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
      </div>

      <div class="mt-3.5 flex items-center justify-between border-t border-white/[0.06] pt-3">
        <span class="text-xs text-[#5eead4]">{{ store.saveNotice || "微调后点击保存立即同步到悬浮窗" }}</span>
        <div class="flex items-center gap-2">
          <button
            type="button"
            class="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-white/[0.08] bg-white/[0.05] px-3 py-1.5 text-xs font-medium text-[#c7d0de] transition-colors hover:bg-white/[0.1] hover:text-white"
            @click="store.resetLayout"
          >
            <RotateCcw class="h-3.5 w-3.5" />
            恢复默认
          </button>
          <button
            type="button"
            class="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-[#38bdf8] px-3.5 py-1.5 text-xs font-semibold text-[#081018] shadow-[inset_0_1px_0_rgba(255,255,255,0.35)] transition-all hover:bg-[#56cbf9] active:scale-[0.98]"
            @click="store.saveLayout"
          >
            <Save class="h-3.5 w-3.5" />
            保存配置
          </button>
        </div>
      </div>
    </section>
  </div>
</template>
