<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { useOverlayLayout } from "@/composables/useOverlayLayout";
import { useOverlayHover } from "@/composables/useOverlayHover";
import { useLiveStore } from "@/stores/live";
import { safeListen } from "@/lib/tauri";
import { hexValueTierClass } from "@/lib/scoreTheme";
import PatchDeltaBadge from "@/components/PatchDeltaBadge.vue";
import type { OcrAugmentSlot, OcrTriggerEvent } from "@/types/ipc";

const { layout, previewActive } = useOverlayLayout();
const { hoveredTipId } = useOverlayHover(8);
const liveStore = useLiveStore();
const lastTriggerText = ref<string | null>(null);
let unlistenTrigger: (() => void) | null = null;
let unlistenClear: (() => void) | null = null;
let disposed = false;

onMounted(async () => {
  const fn1 = await safeListen<OcrTriggerEvent>("hotkey:ocr-trigger", (ev) => {
    const dt = new Date(ev.timestampMs);
    const hh = String(dt.getHours()).padStart(2, "0");
    const mm = String(dt.getMinutes()).padStart(2, "0");
    const ss = String(dt.getSeconds()).padStart(2, "0");
    lastTriggerText.value = ev.preview
      ? `预览响应 ${layout.value.ocrHotkey || "自动识别"} (${hh}:${mm}:${ss})`
      : `OCR 识别中 (${hh}:${mm}:${ss})…`;
  });
  if (disposed) {
    fn1();
    return;
  }
  unlistenTrigger = fn1;

  const fn2 = await safeListen<boolean>("ocr:augment-clear", () => {
    lastTriggerText.value = null;
  });
  if (disposed) {
    fn2();
    return;
  }
  unlistenClear = fn2;
});

onUnmounted(() => {
  disposed = true;
  if (unlistenTrigger) {
    unlistenTrigger();
    unlistenTrigger = null;
  }
  if (unlistenClear) {
    unlistenClear();
    unlistenClear = null;
  }
});

watch(previewActive, (active) => {
  if (!active && !liveStore.ocrResult) {
    lastTriggerText.value = null;
  }
});

// Protect HUD legibility over bright game VFX: gently clamp opacity to [0.92, 0.98]
const safeOpacity = computed(() => {
  const raw = typeof layout.value?.opacity === "number" ? layout.value.opacity : 0.96;
  const clamped = Math.max(0, Math.min(1, raw));
  return Number((0.92 + clamped * 0.06).toFixed(3));
});

// Dynamically supports BOTH standard 3-choice and random encounter 4-choice
const slots = computed<OcrAugmentSlot[]>(() => {
  const res = liveStore.ocrResult;
  if (res && (res.slots.length === 3 || res.slots.length === 4)) {
    return res.slots;
  }
  return [];
});

const isFourCards = computed(
  () => slots.value.length === 4 || liveStore.ocrResult?.cardCount === 4
);

const standbyLabels = computed(() =>
  isFourCards.value
    ? ["卡槽 1", "卡槽 2", "卡槽 3", "卡槽 4"]
    : ["左卡槽", "中卡槽", "右卡槽"]
);

const shouldRender = computed(
  () =>
    layout.value.augments.enabled &&
    (previewActive.value ||
      slots.value.length > 0 ||
      Boolean(liveStore.ocrResult?.error) ||
      Boolean(lastTriggerText.value))
);

const compContextLine = computed(() => {
  const res = liveStore.ocrResult;
  const enemy = res?.enemySummary ?? null;
  const selfArch = res?.selfArchetypeLabel ?? null;
  if (enemy && selfArch) return `敌方 ${enemy} ｜ 当前 ${selfArch}`;
  if (enemy) return `敌方 ${enemy}`;
  if (selfArch) return `当前 ${selfArch}`;
  return null;
});

const bigDataLabel = computed(() => {
  const n = liveStore.ocrResult?.bigDataMatches ?? 0;
  if (n >= 10000) return `高分样本 ${Math.round(n / 10000)}万场`;
  if (n > 0) return `高分样本 ${n}场`;
  return null;
});

const displayRound = computed(() => liveStore.ocrResult?.currentRound || 1);
// The statistics provider only has four rounds, even for bonus selections.
const stageLabel = computed(() => displayRound.value > 4 ? "参考R4" : `R${displayRound.value}`);

function topAccentBarCls(slot: OcrAugmentSlot): string {
  if (!slot.matched) return "bg-white/15";
  if (slot.isBestPick) {
    return "bg-gradient-to-r from-[#b88224] via-[#fef08a] to-[#e0a63b]";
  }
  if (slot.verdict === "late_trap") {
    return "bg-gradient-to-r from-[#be123c] via-[#fb7185] to-[#e11d48]";
  }
  if (slot.verdict === "conflict") {
    return "bg-gradient-to-r from-[#b45309] via-[#fbbf24] to-[#d97706]";
  }
  if (slot.level === "kPrismatic") {
    return "bg-gradient-to-r from-[#7e22ce] via-[#e879f9] to-[#818cf8]";
  }
  if (slot.level === "kGold") {
    return "bg-gradient-to-r from-[#a16207] via-[#f5c97a] to-[#ca8a04]";
  }
  if (slot.level === "kSilver") {
    return "bg-gradient-to-r from-[#64748b] via-[#e2e8f0] to-[#94a3b8]";
  }
  return "bg-gradient-to-r from-[#334155] via-[#7dd3fc] to-[#334155]";
}

function cardSurfaceCls(slot: OcrAugmentSlot): string {
  if (!slot.matched) {
    return "border-dashed border-white/16 bg-[#101622]/[0.95]";
  }
  if (slot.isBestPick) {
    return "border-[#f5c97a] bg-gradient-to-b from-[#261d0f] via-[#151621] to-[#0f131d] ring-1 ring-[#fde68a]/45 shadow-[inset_0_1px_0_rgba(254,240,138,0.28)]";
  }
  if (slot.verdict === "late_trap") {
    return "border-[#f43f5e]/75 bg-gradient-to-b from-[#241017] via-[#151119] to-[#0f1118] shadow-[inset_0_1px_0_rgba(251,113,133,0.20)]";
  }
  if (slot.verdict === "conflict") {
    return "border-[#f59e0b]/65 bg-gradient-to-b from-[#22180e] via-[#15151d] to-[#0f121a] shadow-[inset_0_1px_0_rgba(251,191,36,0.18)]";
  }
  if (slot.level === "kPrismatic") {
    return "border-[#c084fc]/55 bg-gradient-to-b from-[#1b142b] via-[#121623] to-[#0d121d] shadow-[inset_0_1px_0_rgba(216,180,254,0.18)]";
  }
  if (slot.level === "kGold") {
    return "border-[#e0b25c]/50 bg-gradient-to-b from-[#1c1811] via-[#121622] to-[#0d121d] shadow-[inset_0_1px_0_rgba(245,201,122,0.16)]";
  }
  return "border-[#94a3b8]/38 bg-gradient-to-b from-[#141c2b] via-[#101622] to-[#0c111b] shadow-[inset_0_1px_0_rgba(226,232,240,0.12)]";
}

function rarityFrameCls(slot: OcrAugmentSlot): string {
  const bestRing = slot.isBestPick ? " ring-1 ring-[#fde68a]/70" : "";
  if (slot.level === "kPrismatic") {
    return (
      "border-[#d8b4fe]/90 bg-[#25133b] shadow-[0_0_10px_rgba(192,132,252,0.32)]" + bestRing
    );
  }
  if (slot.level === "kGold") {
    return (
      "border-[#f5c97a]/90 bg-[#2b200d] shadow-[0_0_10px_rgba(245,201,122,0.26)]" + bestRing
    );
  }
  if (slot.level === "kSilver") {
    return (
      "border-[#cbd5e1]/80 bg-[#1e293b] shadow-[0_0_8px_rgba(203,213,225,0.18)]" + bestRing
    );
  }
  return "border-white/25 bg-[#161e2e]" + bestRing;
}

function verdictCls(verdict: string): string {
  switch (verdict) {
    case "strong":
      return "border-[#34d399]/70 bg-[#064e3b]/85 text-[#6ee7b7]";
    case "good":
      return "border-[#38bdf8]/65 bg-[#0c4a6e]/85 text-[#7dd3fc]";
    case "late_trap":
      return "border-[#fb7185]/80 bg-[#881337]/90 text-[#ffe4e6]";
    case "conflict":
      return "border-[#fbbf24]/75 bg-[#78350f]/85 text-[#fef3c7]";
    default:
      return "border-white/16 bg-white/[0.08] text-[#cbd5e1]";
  }
}

function stageGradeCls(tier: string | null): string {
  switch ((tier || "").toUpperCase()) {
    case "S":
      return "border-[#f5c97a] bg-gradient-to-b from-[#453112] to-[#261a0a] text-[#fef08a] shadow-[0_0_10px_rgba(245,201,122,0.28)]";
    case "A":
      return "border-[#34d399]/80 bg-gradient-to-b from-[#0b3d2e] to-[#07261d] text-[#6ee7b7]";
    case "B":
      return "border-[#38bdf8]/75 bg-gradient-to-b from-[#0c3654] to-[#082236] text-[#7dd3fc]";
    case "C":
      return "border-[#fb923c]/75 bg-gradient-to-b from-[#4a220c] to-[#2b1408] text-[#fdba74]";
    case "D":
      return "border-[#fb7185]/80 bg-gradient-to-b from-[#4c1020] to-[#2b0913] text-[#fda4af]";
    default:
      return "border-white/18 bg-white/[0.07] text-[#cbd5e1]";
  }
}

function winRateColorCls(slot: OcrAugmentSlot): string {
  if (slot.verdict === "late_trap") return "text-[#fb7185]";
  if (slot.isBestPick) return "text-[#fef08a]";
  if (slot.verdict === "conflict") return "text-[#fcd34d]";
  if (slot.stageWinRate !== null) return "text-[#7dd3fc]";
  return "text-[#f8fafc]";
}

function reasonTextCls(slot: OcrAugmentSlot): string {
  if (slot.verdict === "late_trap") return "font-semibold text-[#fecdd3]";
  if (slot.verdict === "conflict") return "font-semibold text-[#fde68a]";
  if (slot.specialBuildHint) return "font-semibold text-[#fef08a]";
  if (slot.isBestPick) return "font-medium text-[#f8fafc]";
  return "font-medium text-[#dbe4f0]";
}

function reasonText(slot: OcrAugmentSlot): string {
  if (slot.verdict === "late_trap") return slot.synergyReason;
  if (slot.specialBuildHint) return slot.specialBuildHint;
  return slot.synergyReason;
}

function slotLabel(idx: number): string {
  if (isFourCards.value) {
    return ["卡槽 1", "卡槽 2", "卡槽 3", "卡槽 4"][idx] ?? `卡槽 #${idx + 1}`;
  }
  return ["左卡槽", "中卡槽", "右卡槽"][idx] ?? `卡槽 #${idx + 1}`;
}

function formatGold(v?: number): string {
  if (!v || v <= 0) return "";
  return Math.round(v).toLocaleString("en-US");
}

function goldTooltip(slot: OcrAugmentSlot): string {
  if (slot.bonusGoldNote) {
    return `本体约 ${formatGold(slot.baseGoldValue)}G + ${slot.bonusGoldNote}`;
  }
  return "基于稀有度与当前轮次胜率强度估算";
}
</script>

<template>
  <!-- Outer full-HWND container: top 52.63% (1 / 1.90) is the visible Obsidian Hextech HUD bar;
       lower 47.37% is 100% invisible click-through headroom so hover tooltips below badges never clip. -->
  <div
    v-if="shouldRender"
    class="pointer-events-none flex h-full w-full flex-col bg-transparent select-none"
  >
    <div
      class="hex-hud-shell flex h-[52.63%] w-full shrink-0 flex-col justify-between overflow-visible rounded-2xl border border-[#d4a853]/45 bg-[#0c111b]/[0.96] px-2.5 pt-1.5 pb-2 shadow-[inset_0_1px_0_rgba(255,255,255,0.09)]"
      :style="safeOpacity < 0.975 ? { opacity: safeOpacity } : undefined"
    >
    <!-- Top Tactical Status Ribbon (Zero Esc hint) -->
    <div class="flex h-[22px] shrink-0 items-center justify-between gap-2 border-b border-white/[0.09] pb-1.5">
      <div class="flex min-w-0 items-center gap-1.5">
        <span
          class="num inline-flex shrink-0 items-center gap-1 rounded-md border border-[#f5c97a]/65 bg-gradient-to-r from-[#3a2a10] to-[#241b0c] px-2 py-[3px] text-[11.5px] font-extrabold leading-none text-[#fef08a]"
        >
          <svg class="h-2.5 w-2.5 shrink-0 text-[#f5c97a]" viewBox="0 0 12 12" fill="currentColor" aria-hidden="true">
            <path d="M6 0.75L11.25 6L6 11.25L0.75 6L6 0.75Z" />
          </svg>
          第 {{ displayRound }} 轮 · {{ isFourCards ? "4选1" : "3选1" }}
        </span>

        <span
          v-if="bigDataLabel"
          class="num shrink-0 rounded-md border border-[#38bdf8]/45 bg-[#0c2a42]/90 px-1.5 py-[3px] text-[11px] font-bold leading-none text-[#7dd3fc]"
        >
          {{ bigDataLabel }}
        </span>

        <span
          v-if="compContextLine"
          class="truncate pl-0.5 text-[12px] font-medium leading-none text-[#e2e8f0]"
        >
          {{ compContextLine }}
        </span>
        <span
          v-else-if="lastTriggerText"
          class="truncate pl-0.5 text-[11.5px] font-medium leading-none text-[#7dd3fc]"
        >
          {{ lastTriggerText }}
        </span>
      </div>

      <div class="flex shrink-0 items-center gap-2 text-[11px]">
        <span v-if="liveStore.ocrResult" class="num font-medium text-[#7c8ea6]">
          {{ liveStore.ocrResult.elapsedMs }}ms
        </span>
        <span
          class="inline-flex items-center gap-1.5 rounded-md border border-white/[0.11] bg-white/[0.05] px-2 py-[3px] text-[11px] font-semibold leading-none text-[#cbd5e1]"
        >
          <span class="h-1.5 w-1.5 rounded-full bg-[#34d399]" />
          选完自动隐藏
        </span>
      </div>
    </div>

    <!-- Error Banner -->
    <div
      v-if="liveStore.ocrResult?.error"
      class="flex min-h-0 flex-1 items-center justify-center gap-1.5 overflow-hidden px-2 text-[13px] font-semibold text-[#fda4af]"
    >
      <svg class="h-4 w-4 shrink-0" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">
        <path
          fill-rule="evenodd"
          d="M8 1.5a6.5 6.5 0 100 13 6.5 6.5 0 000-13zM7.25 4.75a.75.75 0 011.5 0v3.5a.75.75 0 01-1.5 0v-3.5zm.75 6.5a.875.875 0 100-1.75.875.875 0 000 1.75z"
          clip-rule="evenodd"
        />
      </svg>
      <span class="line-clamp-2 min-w-0 break-words leading-snug">{{ liveStore.ocrResult.error }}</span>
    </div>

    <!-- 3 or 4 Aligned Hextech Recommendation Cards -->
    <div
      v-else-if="slots.length === 3 || slots.length === 4"
      class="grid min-h-0 flex-1 pt-1.5"
      :class="isFourCards ? 'grid-cols-4 gap-2' : 'grid-cols-3 gap-2.5'"
    >
      <div
        v-for="slot in slots"
        :key="slot.slotIndex"
        class="relative flex min-w-0 flex-col overflow-visible rounded-xl border hover:z-50"
        :class="[
          cardSurfaceCls(slot),
          hoveredTipId === `aug-${slot.slotIndex}-${slot.augmentId ?? 0}` ? 'z-50' : 'z-10',
        ]"
      >
        <!-- Top 2px Rarity / Status Light Bar -->
        <div class="h-[2px] w-full shrink-0 rounded-t-xl" :class="topAccentBarCls(slot)" />

        <!-- Subtle Champion Gold Ambient Top Glow -->
        <div
          v-if="slot.matched && slot.isBestPick"
          class="best-pick-sheen pointer-events-none absolute inset-x-0 top-[2px] h-8"
        />

        <!-- Card Body -->
        <div
          class="relative z-10 flex min-h-0 flex-1 flex-col justify-between py-1.5"
          :class="isFourCards ? 'px-2.5' : 'px-3'"
        >
          <template v-if="slot.matched">
            <!-- Row 1: 36x36 Rarity Frame + Bold Name & Verdict + Tier Emblem + Giant Win Rate -->
            <div class="flex min-w-0 items-center justify-between gap-2">
              <div class="flex min-w-0 flex-1 items-center gap-2">
                <!-- 36x36 Rarity Frame Icon -->
                <div
                  class="flex h-9 w-9 shrink-0 items-center justify-center overflow-hidden rounded-lg border"
                  :class="rarityFrameCls(slot)"
                >
                  <img
                    v-if="slot.iconUrl"
                    :src="slot.iconUrl"
                    :alt="slot.name || ''"
                    decoding="async"
                    width="36"
                    height="36"
                    class="h-full w-full object-cover"
                  />
                  <svg
                    v-else
                    class="h-4 w-4 text-[#94a3b8]"
                    viewBox="0 0 16 16"
                    fill="currentColor"
                    aria-hidden="true"
                  >
                    <path d="M8 1.2L14.2 8L8 14.8L1.8 8L8 1.2Z" />
                  </svg>
                </div>

                <!-- Augment Name + Compact Tag Strip -->
                <div class="min-w-0 flex-1 leading-tight">
                  <div
                    class="truncate font-black tracking-[-0.01em]"
                    :class="[
                      isFourCards ? 'text-[14.5px]' : 'text-[16px]',
                      slot.verdict === 'late_trap'
                        ? 'text-[#ffe4e6]'
                        : slot.isBestPick
                          ? 'text-[#fffbeb]'
                          : 'text-[#ffffff]',
                    ]"
                  >
                    {{ slot.name }}
                  </div>

                  <div class="mt-1 flex items-center gap-1 overflow-hidden">
                    <span
                      v-if="slot.isBestPick"
                      class="inline-flex shrink-0 items-center gap-0.5 whitespace-nowrap rounded bg-gradient-to-r from-[#f5c97a] to-[#fef08a] px-1.5 py-[2px] text-[10.5px] font-black leading-none text-[#161006] shadow-[0_1px_6px_rgba(245,201,122,0.45)]"
                    >
                      {{
                        slot.verdictLabel && slot.verdictLabel.includes("质变联动")
                          ? "★ 质变联动 · 首选"
                          : "★ 本局首选"
                      }}
                    </span>
                    <span
                      v-else-if="slot.verdictLabel"
                      class="shrink-0 whitespace-nowrap rounded border px-1.5 py-[2px] text-[10.5px] font-bold leading-none"
                      :class="verdictCls(slot.verdict)"
                    >
                      {{ slot.verdictLabel }}
                    </span>

                    <span
                      v-if="slot.heroGrade"
                      class="num shrink-0 whitespace-nowrap rounded border border-[#5eead4]/60 bg-[#0d3b38]/90 px-1.5 py-[2px] text-[10.5px] font-bold leading-none text-[#5eead4]"
                    >
                      本命{{ slot.heroGrade }}
                    </span>
                    <span
                      v-else-if="slot.globalValueTier"
                      class="shrink-0 whitespace-nowrap rounded border px-1.5 py-[2px] text-[10.5px] font-bold leading-none"
                      :class="hexValueTierClass(slot.globalValueTier)"
                    >
                      {{ slot.globalValueTier }}
                    </span>
                    <span
                      v-if="
                        (slot.personalGames ?? 0) >= 5 &&
                        slot.personalWinRate != null &&
                        (slot.personalWinRate >= 0.6 || slot.personalWinRate <= 0.4)
                      "
                      class="num shrink-0 whitespace-nowrap rounded border px-1.5 py-[2px] text-[10px] font-bold leading-none"
                      :class="
                        slot.personalWinRate >= 0.6
                          ? 'border-[#34d399]/60 bg-[#0b3d2e]/90 text-[#6ee7b7]'
                          : 'border-[#fb7185]/60 bg-[#4c1020]/90 text-[#fda4af]'
                      "
                    >
                      我{{ slot.personalGames }}场{{ Math.round(slot.personalWinRate * 100) }}%
                    </span>
                  </div>
                </div>
              </div>

              <!-- Right Metric Cluster: S/A/B/C/D Badge + Version Delta + Giant Tabular Win Rate -->
              <div class="flex shrink-0 items-center gap-1.5">
                <div class="flex shrink-0 items-center gap-1">
                  <span
                    v-if="slot.stageTier"
                    class="flex shrink-0 items-center justify-center rounded-md border font-black leading-none"
                    :class="[
                      isFourCards ? 'h-[26px] w-[26px] text-[13px]' : 'h-7 w-7 text-[14px]',
                      stageGradeCls(slot.stageTier),
                    ]"
                  >
                    {{ slot.stageTier }}
                  </span>
                  <PatchDeltaBadge
                    :tip-id="`aug-${slot.slotIndex}-${slot.augmentId ?? 0}`"
                    :note="liveStore.augmentPatchNote(slot.augmentId)"
                    :patch-version="liveStore.patchNotes.patchVersion"
                    :published-at="liveStore.patchNotes.publishedAt"
                    :hovered-tip-id="hoveredTipId"
                    :align="
                      slot.slotIndex === 0
                        ? 'left'
                        : slot.slotIndex >= slots.length - 1
                          ? 'right'
                          : 'center'
                    "
                  />
                </div>

                <div class="num text-right leading-none">
                  <div
                    v-if="slot.stageWinRate !== null"
                    class="font-black tracking-tight"
                    :class="[
                      isFourCards ? 'text-[17px]' : 'text-[19px]',
                      winRateColorCls(slot),
                    ]"
                  >
                    {{ (slot.stageWinRate * 100).toFixed(1) }}%
                  </div>
                  <div
                    v-else
                    class="font-black tracking-tight text-[#fde68a]"
                    :class="isFourCards ? 'text-[16px]' : 'text-[18px]'"
                  >
                    {{ slot.globalWinRate !== null ? (slot.globalWinRate * 100).toFixed(1) + "%" : "—" }}
                  </div>
                  <div class="mt-0.5 text-[10px] font-semibold text-[#94a3b8]">
                    {{
                      slot.stageWinRate !== null
                        ? slot.stageScope === "hero_stage"
                          ? `${stageLabel} 本英雄`
                          : slot.stageScope === "hero_all"
                            ? "本英雄高分"
                            : `${stageLabel} 全局`
                        : "全局胜率"
                    }}
                  </div>
                </div>
              </div>
            </div>

            <!-- Row 1.5: Dual-Augment Synergy Combo Banner (Round 2/3/4 when pairing with picked augment) -->
            <div
              v-if="slot.comboPartnerName && slot.comboWinRate"
              class="mt-0.5 flex items-center justify-between gap-1.5 rounded-md border border-[#fbbf24]/70 bg-gradient-to-r from-[#78350f]/55 to-[#f59e0b]/15 px-1.5 py-[2px] text-[10.5px] font-extrabold leading-none text-[#fef3c7]"
            >
              <span class="min-w-0 truncate" :title="`与已选「${slot.comboPartnerName}」质变联动`">
                {{ isFourCards ? `⚡「${slot.comboPartnerName}」` : `⚡ 联动「${slot.comboPartnerName}」` }}
              </span>
              <span class="num shrink-0 text-[#6ee7b7]">
                {{ (slot.comboWinRate * 100).toFixed(1) }}%
                <template v-if="!isFourCards && slot.comboSampleCount"> · {{ slot.comboSampleCount }}场</template>
              </span>
            </div>

            <!-- Row 2: Tactical Reason + Equivalent Gold Valuation Capsule -->
            <div
              class="flex items-center justify-between gap-2 border-t"
              :class="[
                slot.comboPartnerName && slot.comboWinRate ? 'mt-0.5 pt-1' : 'mt-1 pt-1.5',
                slot.isBestPick ? 'border-[#f5c97a]/24' : 'border-white/[0.08]',
              ]"
            >
              <!-- Left: Reason / Special Build / Trap Guidance -->
              <div class="flex min-w-0 flex-1 items-center gap-1">
                <!-- Warning icon for late_trap / conflict -->
                <svg
                  v-if="slot.verdict === 'late_trap' || slot.verdict === 'conflict'"
                  class="h-3.5 w-3.5 shrink-0"
                  :class="slot.verdict === 'late_trap' ? 'text-[#fb7185]' : 'text-[#fbbf24]'"
                  viewBox="0 0 16 16"
                  fill="currentColor"
                  aria-hidden="true"
                >
                  <path
                    fill-rule="evenodd"
                    d="M7.134 2.25a1 1 0 011.732 0l5.42 9.5A1 1 0 0113.42 13.25H2.58a1 1 0 01-.866-1.5l5.42-9.5zM8 5.25a.75.75 0 01.75.75v2.75a.75.75 0 01-1.5 0V6A.75.75 0 018 5.25zm0 6.25a.875.875 0 100-1.75.875.875 0 000 1.75z"
                    clip-rule="evenodd"
                  />
                </svg>
                <!-- Bolt icon for specialBuildHint -->
                <svg
                  v-else-if="slot.specialBuildHint"
                  class="h-3.5 w-3.5 shrink-0 text-[#fde047]"
                  viewBox="0 0 16 16"
                  fill="currentColor"
                  aria-hidden="true"
                >
                  <path d="M9.5 1.25L3.25 9h4.1l-.85 5.75L12.75 7h-4.1l.85-5.75z" />
                </svg>

                <span
                  class="min-w-0 flex-1 truncate text-[12px] leading-tight"
                  :class="reasonTextCls(slot)"
                  :title="reasonText(slot)"
                >
                  {{ reasonText(slot) }}
                </span>
              </div>

              <!-- Right: Equivalent Gold Capsule + Emerald Bonus Pill -->
              <div
                v-if="slot.equivalentGold && slot.equivalentGold > 0"
                class="num flex shrink-0 items-center gap-1"
              >
                <span
                  class="inline-flex items-center gap-1 rounded-md border border-[#e5b963]/55 bg-gradient-to-r from-[#2c210e] to-[#1a150e] px-1.5 py-[3px] text-[11px] leading-none shadow-[inset_0_1px_0_rgba(254,240,138,0.16)]"
                  :title="goldTooltip(slot)"
                >
                  <!-- Inline Hextech Gold Coin SVG -->
                  <svg class="h-3 w-3 shrink-0" viewBox="0 0 16 16" fill="none" aria-hidden="true">
                    <circle cx="8" cy="8" r="6.75" fill="#d99b26" stroke="#fef08a" stroke-width="1.1" />
                    <circle cx="8" cy="8" r="4.3" stroke="#78350f" stroke-opacity="0.55" stroke-width="0.9" />
                    <path d="M8 4.9L9.85 8L8 11.1L6.15 8L8 4.9Z" fill="#fef9c3" />
                  </svg>
                  <span class="font-semibold text-[#e2c27e]">等价</span>
                  <span class="font-black text-[#fef08a]">{{ formatGold(slot.equivalentGold) }}</span>
                  <span class="font-semibold text-[#e2c27e]">金币</span>
                </span>

                <span
                  v-if="slot.bonusGoldValue && slot.bonusGoldValue > 0"
                  class="inline-flex items-center rounded-md border border-[#34d399]/70 bg-[#064e3b]/95 px-1.5 py-[3px] text-[10.5px] font-extrabold leading-none text-[#6ee7b7] shadow-[0_0_8px_rgba(16,185,129,0.22)]"
                  :title="slot.bonusGoldNote || '附带额外金币或赠品价值'"
                >
                  +{{ formatGold(slot.bonusGoldValue) }}G
                </span>
              </div>
            </div>
          </template>

          <!-- Unmatched Slot Fallback -->
          <template v-else>
            <div class="flex h-full flex-col justify-center">
              <div class="text-[14px] font-bold text-[#94a3b8]">
                {{ slotLabel(slot.slotIndex) }} · 未识别
              </div>
              <div class="mt-0.5 truncate text-[12px] text-[#64748b]">
                {{ slot.synergyReason }}
              </div>
            </div>
          </template>
        </div>
      </div>
    </div>

    <!-- Preview / Standby Skeleton -->
    <div
      v-else
      class="grid min-h-0 flex-1 pt-1.5"
      :class="isFourCards ? 'grid-cols-4 gap-2' : 'grid-cols-3 gap-2.5'"
    >
      <div
        v-for="label in standbyLabels"
        :key="label"
        class="flex flex-col overflow-hidden rounded-xl border border-dashed border-white/18 bg-[#111826]/[0.95]"
      >
        <div class="h-[2px] w-full shrink-0 bg-gradient-to-r from-[#334155] via-[#f5c97a]/50 to-[#334155]" />
        <div class="flex flex-1 flex-col justify-center px-3 py-1.5">
          <div class="text-[14.5px] font-extrabold text-[#f1f5f9]">
            {{ label }} · 1:1 对齐（支持 3/4 选一）
          </div>
          <div class="mt-0.5 text-[12px] text-[#94a3b8]">
            识别后展示本局首选 / 高分胜率 / 等价金币估值
          </div>
        </div>
      </div>
    </div>
    </div>
  </div>
</template>

<style scoped>
.best-pick-sheen {
  background: radial-gradient(
    ellipse 78% 100% at 50% 0%,
    rgba(245, 201, 122, 0.24) 0%,
    rgba(245, 201, 122, 0.06) 55%,
    transparent 100%
  );
}
</style>
