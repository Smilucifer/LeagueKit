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
</script>

<template>
  <div class="mx-auto grid max-w-[1320px] grid-cols-[1fr_1.15fr] gap-4">
    <!-- Left Column: Hotkey Conflict Audit + Game WindowMode + L2 Tiers -->
    <div class="flex flex-col gap-4">
      <!-- Live Win32 Global Hotkey Probe -->
      <section class="rounded-xl border border-white/8 bg-[#12161e]/85 p-4 backdrop-blur-md">
        <div class="mb-3 flex items-center justify-between">
          <div class="flex items-center gap-2 text-[13.5px] font-bold">
            <Keyboard class="h-4 w-4 text-[#38d9e8]" />
            <span>全局快捷键与本机 Win32 冲突检测</span>
          </div>
          <button
            type="button"
            class="inline-flex cursor-pointer items-center gap-1 rounded-md border border-white/10 bg-white/[0.04] px-2.5 py-1 text-[11px] text-[#a9b5c6] hover:border-[#38d9e8]/45 hover:text-[#f2f5f9]"
            :disabled="store.hotkeysLoading"
            @click="store.probeHotkeys"
          >
            <RefreshCw class="h-3 w-3" :class="store.hotkeysLoading ? 'animate-spin' : ''" />
            重新检测
          </button>
        </div>

        <div class="mb-3 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-white/8 bg-[#090d14]/70 px-3 py-2">
          <div>
            <div class="text-xs font-semibold text-[#f2f5f9]">海斗强化三选一 OCR 触发热键</div>
            <div class="text-[10.5px] text-[#6c788b]">
              按一次识别并紧贴选取 UI 上方弹出；刷新后再按一次重扫，Esc / 15s 收起
            </div>
          </div>
          <div class="flex items-center gap-1.5">
            <button
              v-for="key in ocrHotkeyOptions"
              :key="key"
              type="button"
              class="num cursor-pointer rounded-md border px-2.5 py-1 text-xs font-bold transition-colors"
              :class="
                store.layout.ocrHotkey === key
                  ? 'border-[#38d9e8]/60 bg-[#38d9e8]/18 text-[#38d9e8]'
                  : 'border-white/10 bg-white/[0.04] text-[#a9b5c6] hover:text-[#f2f5f9]'
              "
              @click="store.layout.ocrHotkey = key"
            >
              {{ key }}
            </button>
          </div>
        </div>

        <div class="mb-3 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-white/8 bg-[#090d14]/70 px-3 py-2">
          <div>
            <div class="text-xs font-semibold text-[#f2f5f9]">局内侧栏（十人 / 流派）显隐热键</div>
            <div class="text-[10.5px] text-[#6c788b]">
              一键切换右侧流派与十人浮层，不销毁窗口；当前：{{
                store.hotkeyStatus
                  ? store.hotkeyStatus.sideBound
                    ? "已绑定 " + store.hotkeyStatus.sideCombo
                    : "绑定失败(" + store.hotkeyStatus.sideError + ")"
                  : "待检测"
              }}
            </div>
          </div>
          <div class="flex items-center gap-1.5">
            <button
              v-for="key in sideHotkeyOptions"
              :key="key"
              type="button"
              class="num cursor-pointer rounded-md border px-2.5 py-1 text-xs font-bold transition-colors"
              :class="
                store.layout.toggleSideHotkey === key
                  ? 'border-[#63e2b7]/60 bg-[#63e2b7]/18 text-[#63e2b7]'
                  : 'border-white/10 bg-white/[0.04] text-[#a9b5c6] hover:text-[#f2f5f9]'
              "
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
            class="flex items-center justify-between gap-2 rounded-lg border px-2.5 py-1.5 text-[11px]"
            :class="
              item.ownedBySelf
                ? 'border-[#38d9e8]/35 bg-[#38d9e8]/[0.08]'
                : item.free
                  ? 'border-[#4ade80]/25 bg-[#4ade80]/[0.06]'
                  : 'border-[#fb7185]/35 bg-[#fb7185]/[0.08]'
            "
          >
            <div class="min-w-0">
              <span class="num font-bold text-[#f2f5f9]">{{ item.keyCombo }}</span>
              <span class="ml-1.5 text-[10px] text-[#a9b5c6]">{{ item.conflictHint || item.label }}</span>
            </div>
            <span
              class="shrink-0 font-semibold"
              :class="
                item.ownedBySelf
                  ? 'text-[#38d9e8]'
                  : item.free
                    ? 'text-[#4ade80]'
                    : 'text-[#fb7185]'
              "
            >
              {{
                item.ownedBySelf
                  ? "本应用已绑定"
                  : item.free
                    ? "空闲"
                    : "已占用(" + item.win32Error + ")"
              }}
            </span>
          </div>
        </div>
        <div
          v-else
          class="rounded-lg border border-dashed border-white/12 bg-[#090d14]/50 p-3 text-center text-xs text-[#6c788b]"
        >
          {{ store.inTauri ? "点击「重新检测」执行 Win32 RegisterHotKey 探测" : "浏览器预览模式无法调用 Win32 热键探测，请在桌面端运行" }}
        </div>
      </section>

      <!-- Game Window Mode Read-Only Audit -->
      <section class="rounded-xl border border-white/8 bg-[#12161e]/85 p-4 backdrop-blur-md">
        <div class="mb-2 flex items-center justify-between">
          <div class="flex items-center gap-2 text-[13.5px] font-bold">
            <MonitorCheck class="h-4 w-4 text-[#63e2b7]" />
            <span>游戏窗口模式检查（只读 game.cfg）</span>
          </div>
          <button
            type="button"
            class="cursor-pointer rounded-md border border-white/10 bg-white/[0.04] px-2.5 py-1 text-[11px] text-[#a9b5c6] hover:text-[#f2f5f9]"
            @click="store.checkWindowMode"
          >
            复检
          </button>
        </div>

        <div
          v-if="store.windowMode"
          class="flex items-start gap-2.5 rounded-lg border p-3 text-xs"
          :class="
            store.windowMode.overlayCompatible
              ? 'border-[#4ade80]/30 bg-[#4ade80]/[0.07] text-[#dcfce7]'
              : 'border-[#fbbf24]/35 bg-[#fbbf24]/[0.08] text-[#fef3c7]'
          "
        >
          <CheckCircle2 v-if="store.windowMode.overlayCompatible" class="mt-0.5 h-4 w-4 shrink-0 text-[#4ade80]" />
          <AlertTriangle v-else class="mt-0.5 h-4 w-4 shrink-0 text-[#fbbf24]" />
          <div class="min-w-0">
            <div class="font-semibold">{{ store.windowMode.modeLabel }}</div>
            <div class="mt-0.5 text-[11px] opacity-85">{{ store.windowMode.advisory }}</div>
            <div v-if="store.windowMode.configPath" class="mt-1 truncate text-[10px] opacity-65">
              {{ store.windowMode.configPath }}
            </div>
          </div>
        </div>
        <div v-else class="text-xs text-[#6c788b]">仅桌面端可执行本地 game.cfg 只读检测。</div>
      </section>

      <!-- L2 Automation Policy Notice -->
      <section class="rounded-xl border border-[#fbbf24]/30 bg-[#fbbf24]/[0.04] p-4">
        <div class="flex items-center justify-between">
          <span class="text-xs font-bold text-[#fbbf24]">L2 · 对局自动化（默认全部关闭）</span>
          <span class="rounded-full border border-[#fbbf24]/40 px-2 py-0.5 text-[10px] text-[#fbbf24]">
            涉及 LCU 写入 · M4 可选扩展
          </span>
        </div>
        <p class="mt-1.5 text-[11px] leading-relaxed text-[#a9b5c6]">
          当前版本严格运行在 <b class="text-[#63e2b7]">L0 + L1 纯只读观测模式</b>，绝不向 LCU
          发送自动接受、自动选禁人或自动发聊天消息请求。
        </p>
      </section>
    </div>

    <!-- Right Column: Normalized 16:9 Overlay Layout Editor + Live Desktop Preview -->
    <section class="flex flex-col rounded-xl border border-white/8 bg-[#12161e]/85 p-4 backdrop-blur-md">
      <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div>
          <h3 class="text-[13.5px] font-bold">五面覆盖层位置编辑器（RiotWindowClass 16:9 锚定）</h3>
          <p class="text-[11px] text-[#6c788b]">
            紧凑强化框默认紧贴游戏三选一选取 UI 正上方 · 支持多屏 / DPI / 带鱼屏居中适配
          </p>
        </div>
        <div class="flex items-center gap-1.5">
          <button
            type="button"
            class="inline-flex cursor-pointer items-center gap-1 rounded-md border border-[#38d9e8]/45 bg-[#38d9e8]/14 px-2.5 py-1 text-[11px] font-semibold text-[#38d9e8] hover:bg-[#38d9e8]/22"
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
            class="inline-flex cursor-pointer items-center gap-1 rounded-md border border-white/10 bg-white/[0.04] px-2.5 py-1 text-[11px] text-[#a9b5c6] hover:text-[#f2f5f9]"
            @click="store.hideOverlaysNow"
          >
            <EyeOff class="h-3.5 w-3.5" />
            立即隐藏
          </button>
        </div>
      </div>

      <!-- 16:9 Visual Map -->
      <div
        class="relative aspect-video w-full overflow-hidden rounded-xl border border-white/14 bg-[#091019]"
        style="
          background-image:
            linear-gradient(rgba(164, 198, 232, 0.08) 1px, transparent 1px),
            linear-gradient(90deg, rgba(164, 198, 232, 0.08) 1px, transparent 1px);
          background-size: 28px 28px;
        "
      >
        <div
          class="absolute rounded-lg border border-[#fb7185] bg-[#fb7185]/14 px-2 py-1 text-[10.5px] font-bold"
          :style="{
            left: store.layout.death.x * 100 + '%',
            top: store.layout.death.y * 100 + '%',
            width: store.layout.death.w * 100 + '%',
            height: Math.max(store.layout.death.h * 100, 9.5) + '%',
          }"
        >
          阵亡提示 · overlay-death
          <div class="num text-[9.5px] font-normal text-[#a9b5c6]">504×50 · 顶部居中</div>
        </div>

        <div
          class="absolute rounded-lg border border-[#e5c07b] bg-[#e5c07b]/15 px-2 py-1 text-[10.5px] font-bold"
          :style="{
            left: store.layout.augments.x * 100 + '%',
            top: store.layout.augments.y * 100 + '%',
            width: store.layout.augments.w * 100 + '%',
            height: store.layout.augments.h * 100 + '%',
          }"
        >
          强化三选一 · overlay-augments（HexBox 紧凑框）
          <div class="num text-[9.5px] font-normal text-[#a9b5c6]">
            x:{{ store.layout.augments.x.toFixed(2) }} y:{{ store.layout.augments.y.toFixed(2) }} · 紧贴选取 UI 上方
          </div>
        </div>

        <div
          class="absolute rounded-lg border border-dashed border-[#f0e6d2]/35 bg-[#f0e6d2]/[0.04] px-2.5 py-1.5 text-[10.5px] text-[#f0e6d2]/75"
          style="left: 15%; top: 31.5%; width: 57%; height: 43%"
        >
          游戏原生「海克斯强化三选一」选取 UI 参考位
          <div class="text-[9.5px] text-[#a9b5c6]">覆盖层悬浮于其上方 ~10px · 点击穿透</div>
        </div>

        <div
          class="absolute rounded-lg border border-[#38d9e8] bg-[#38d9e8]/12 px-2 py-1 text-[10.5px] font-bold"
          :style="{
            left: store.layout.build.x * 100 + '%',
            top: store.layout.build.y * 100 + '%',
            width: store.layout.build.w * 100 + '%',
            height: store.layout.build.h * 100 + '%',
          }"
        >
          实时流派参考
          <div class="num text-[9.5px] font-normal text-[#a9b5c6]">414×454</div>
        </div>

        <div
          class="absolute rounded-lg border border-[#38d9e8] bg-[#38d9e8]/12 px-2 py-1 text-[10.5px] font-bold"
          :style="{
            left: store.layout.players.x * 100 + '%',
            top: store.layout.players.y * 100 + '%',
            width: store.layout.players.w * 100 + '%',
            height: store.layout.players.h * 100 + '%',
          }"
        >
          本局十人速览
          <div class="num text-[9.5px] font-normal text-[#a9b5c6]">414×273 · {{ store.layout.toggleSideHotkey }}</div>
        </div>
      </div>

      <!-- Per-Surface Enable Toggles + Live Overlay Status -->
      <div class="mt-3 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-white/8 bg-[#090d14]/65 px-3 py-2">
        <div class="flex flex-wrap items-center gap-1.5">
          <button
            v-for="s in surfaceToggles"
            :key="s.key"
            type="button"
            class="cursor-pointer rounded-md border px-2 py-0.5 text-[11px] font-medium transition-colors"
            :class="
              store.layout[s.key].enabled
                ? 'border-[#63e2b7]/45 bg-[#63e2b7]/12 text-[#63e2b7]'
                : 'border-white/10 bg-white/[0.03] text-[#6c788b]'
            "
            @click="store.layout[s.key].enabled = !store.layout[s.key].enabled"
          >
            {{ store.layout[s.key].enabled ? "✓ " : "○ " }}{{ s.label }}
          </button>
        </div>
        <span class="num text-[10.5px] text-[#6c788b]">
          游戏窗：{{ store.overlayState.gameWindowFound ? "RiotWindowClass 已锚定" : "未检测到对局窗口" }} ·
          已显 {{ store.overlayState.visibleSurfaces.length }} 面
        </span>
      </div>

      <!-- Opacity & Quick Controls -->
      <div class="mt-3 grid grid-cols-3 gap-2.5">
        <div class="rounded-lg border border-white/8 bg-[#090d14]/70 p-2.5">
          <div class="flex items-center justify-between text-[10.5px] text-[#6c788b]">
            <span>浮层不透明度</span>
            <b class="num text-[#f2f5f9]">{{ Math.round(store.layout.opacity * 100) }}%</b>
          </div>
          <input
            v-model.number="store.layout.opacity"
            type="range"
            min="0.55"
            max="0.98"
            step="0.01"
            class="mt-2 w-full accent-[#63e2b7]"
          />
        </div>
        <div class="rounded-lg border border-white/8 bg-[#090d14]/70 p-2.5">
          <div class="text-[10.5px] text-[#6c788b]">强化框垂直微调 (y)</div>
          <input
            v-model.number="store.layout.augments.y"
            type="range"
            min="0.08"
            max="0.28"
            step="0.005"
            class="mt-2 w-full accent-[#e5c07b]"
          />
        </div>
        <div class="rounded-lg border border-white/8 bg-[#090d14]/70 p-2.5">
          <div class="text-[10.5px] text-[#6c788b]">隐藏策略</div>
          <div class="num mt-1 text-sm font-bold text-[#f2f5f9]">(-32000, -32000)</div>
          <div class="text-[10px] text-[#6c788b]">不销毁 HWND · 零闪烁</div>
        </div>
      </div>

      <div class="mt-3.5 flex items-center justify-between border-t border-white/8 pt-3">
        <span class="text-xs text-[#63e2b7]">{{ store.saveNotice || "改动后点击保存即可持久化到本地配置" }}</span>
        <div class="flex items-center gap-2">
          <button
            type="button"
            class="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-white/10 bg-white/[0.04] px-3 py-1.5 text-xs text-[#a9b5c6] hover:text-[#f2f5f9]"
            @click="store.resetLayout"
          >
            <RotateCcw class="h-3.5 w-3.5" />
            恢复默认
          </button>
          <button
            type="button"
            class="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-[#63e2b7]/50 bg-[#63e2b7]/16 px-3.5 py-1.5 text-xs font-bold text-[#63e2b7] hover:bg-[#63e2b7]/25"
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
