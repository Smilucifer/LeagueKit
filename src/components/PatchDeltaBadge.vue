<script setup lang="ts">
import { computed, ref } from "vue";
import type { EntityPatchNote } from "@/types/ipc";

const props = withDefaults(
  defineProps<{
    tipId: string;
    note: EntityPatchNote | null;
    patchVersion: string;
    publishedAt?: string;
    hoveredTipId: string | null;
    size?: "sm" | "md";
    align?: "center" | "left" | "right";
    placement?: "bottom" | "top";
  }>(),
  {
    publishedAt: "",
    size: "md",
    align: "center",
    placement: "bottom",
  }
);

const localHover = ref(false);
const isOpen = computed(() => localHover.value || props.hoveredTipId === props.tipId);

const badgeCls = computed(() => {
  if (!props.note) return "";
  const dim = props.size === "sm" ? "h-[15px] w-[15px] rounded-[4px]" : "h-[18px] w-[18px] rounded-[5px]";
  if (props.note.direction === "buff") {
    return `${dim} border border-[#34d399]/60 bg-[#10b981]/20 text-[#34d399] shadow-[0_0_8px_rgba(52,211,153,0.24)]`;
  }
  if (props.note.direction === "nerf") {
    return `${dim} border border-[#fb7185]/60 bg-[#f43f5e]/20 text-[#fb7185] shadow-[0_0_8px_rgba(251,113,133,0.24)]`;
  }
  return `${dim} border border-[#fbbf24]/65 bg-[#f59e0b]/20 text-[#fbbf24] shadow-[0_0_8px_rgba(251,191,36,0.24)]`;
});

const tipBorderCls = computed(() => {
  if (!props.note) return "border-white/20";
  if (props.note.direction === "buff") return "border-[#34d399]/55";
  if (props.note.direction === "nerf") return "border-[#fb7185]/55";
  return "border-[#fbbf24]/55";
});

const tipHeaderCls = computed(() => {
  if (!props.note) return "text-white";
  if (props.note.direction === "buff") return "text-[#6ee7b7]";
  if (props.note.direction === "nerf") return "text-[#fda4af]";
  return "text-[#fde68a]";
});

const directionGlyph = computed(() => {
  if (!props.note) return "";
  if (props.note.direction === "buff") return "▲";
  if (props.note.direction === "nerf") return "▼";
  return "●";
});

const directionLabel = computed(() => {
  if (!props.note) return "";
  if (props.note.direction === "buff") return "版本增强";
  if (props.note.direction === "nerf") return "版本削弱";
  return "版本调整";
});

const tipPosCls = computed(() => {
  const vertical = props.placement === "top" ? "bottom-full mb-2" : "top-full mt-2";
  if (props.align === "left") return `${vertical} left-[-6px]`;
  if (props.align === "right") return `${vertical} right-[-6px]`;
  return `${vertical} left-1/2 -translate-x-1/2`;
});

function scopeBadgeCls(scope: string): string {
  if (scope.includes("海斗")) return "border-[#f5c97a]/45 bg-[#f5c97a]/15 text-[#fde68a]";
  if (scope.includes("大乱斗")) return "border-[#38bdf8]/45 bg-[#38bdf8]/15 text-[#7dd3fc]";
  return "border-white/15 bg-white/[0.08] text-[#cbd5e1]";
}
</script>

<template>
  <span
    v-if="note && note.changes.length > 0"
    :data-patch-tip-id="tipId"
    class="relative inline-flex shrink-0 items-center justify-center"
    @mouseenter="localHover = true"
    @mouseleave="localHover = false"
  >
    <span
      class="inline-flex items-center justify-center transition-transform duration-150"
      :class="[badgeCls, isOpen ? 'scale-110' : '']"
    >
      <!-- Buff: Green Up Triangle -->
      <svg
        v-if="note.direction === 'buff'"
        :width="size === 'sm' ? 8 : 10"
        :height="size === 'sm' ? 8 : 10"
        viewBox="0 0 10 10"
        fill="currentColor"
        aria-hidden="true"
      >
        <path d="M5 1.4L9.1 8.3H0.9L5 1.4Z" />
      </svg>
      <!-- Nerf: Red Down Triangle -->
      <svg
        v-else-if="note.direction === 'nerf'"
        :width="size === 'sm' ? 8 : 10"
        :height="size === 'sm' ? 8 : 10"
        viewBox="0 0 10 10"
        fill="currentColor"
        aria-hidden="true"
      >
        <path d="M5 8.6L9.1 1.7H0.9L5 8.6Z" />
      </svg>
      <!-- Mixed Adjust: Yellow Dot -->
      <svg
        v-else
        :width="size === 'sm' ? 7 : 8"
        :height="size === 'sm' ? 7 : 8"
        viewBox="0 0 10 10"
        fill="currentColor"
        aria-hidden="true"
      >
        <circle cx="5" cy="5" r="3.6" />
      </svg>
    </span>

    <!-- Rich Floating Hextech Detail Card -->
    <div
      v-if="isOpen"
      class="pointer-events-none absolute z-[90] w-[290px] rounded-[10px] border bg-[#080d18]/[0.98] px-3 py-2.5 text-left shadow-[0_14px_36px_rgba(0,0,0,0.85)]"
      :class="[tipBorderCls, tipPosCls]"
    >
      <div
        class="mb-1.5 flex items-center justify-between gap-2 border-b border-white/10 pb-1.5 text-[12px] font-extrabold leading-tight"
        :class="tipHeaderCls"
      >
        <span class="truncate">
          {{ directionGlyph }} {{ patchVersion || "当前" }} {{ directionLabel }} · {{ note.name }}
        </span>
      </div>

      <ul class="m-0 flex list-none flex-col gap-1 p-0">
        <li
          v-for="(line, idx) in note.changes.slice(0, 6)"
          :key="idx"
          class="flex items-start gap-1.5 text-[11.5px] leading-[1.4] text-[#e2e8f0]"
        >
          <span
            class="mt-[1px] shrink-0 rounded border px-1 py-[1px] text-[9.5px] font-bold leading-none"
            :class="scopeBadgeCls(line.scope)"
          >
            {{ line.scope }}
          </span>
          <span class="min-w-0 flex-1 break-words">{{ line.text }}</span>
        </li>
      </ul>

      <div
        class="mt-1.5 flex items-center justify-between border-t border-white/[0.07] pt-1 text-[10px] text-[#7c8ea6]"
      >
        <span>国服 {{ patchVersion || "最新" }} 官方公告</span>
        <span v-if="publishedAt" class="num">{{ publishedAt }}</span>
      </div>
    </div>
  </span>
</template>
