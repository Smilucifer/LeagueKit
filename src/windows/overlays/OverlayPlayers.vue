<script setup lang="ts">
import { computed, watch } from "vue";
import { useOverlayLayout } from "@/composables/useOverlayLayout";
import { useLiveStore } from "@/stores/live";
import { useMatchesStore } from "@/stores/matches";
import { aggregateScoreColor, formatAggregateScore, tierBadge } from "@/lib/scoreTheme";
import type { LivePlayerCard } from "@/types/ipc";

const { layout, previewActive } = useOverlayLayout();
const liveStore = useLiveStore();
const matchesStore = useMatchesStore();

// Stay a zero-DOM, zero-DDragon, zero-IPC dormant shell while players overlay is disabled.
// Lazily hydrate only when players overlay is explicitly enabled (Settings save or unsaved preview).
let woke = false;
watch(
  () => layout.value.players.enabled,
  (active) => {
    if (active && !woke) {
      woke = true;
      void liveStore.bootstrap("overlay-players");
      void matchesStore.ensureDDragon();
    }
  },
  { immediate: true }
);

const allRows = computed(() => ({
  ours: liveStore.myTeam,
  theirs: liveStore.enemyTeam,
}));

const hasPlayers = computed(
  () => allRows.value.ours.length > 0 || allRows.value.theirs.length > 0
);

function champIcon(id: number): string {
  return matchesStore.championMeta(id)?.iconUrl ?? "";
}

function shortTier(card: LivePlayerCard): { text: string; cls: string } {
  if (!card.evaluation || card.evaluation.sampleCount < 5) {
    return { text: card.isLoading ? "…" : "—", cls: "border-white/15 bg-white/[0.05] text-[#94a3b8]" };
  }
  const b = tierBadge(card.evaluation.mainTier, card.evaluation.confidence);
  return { text: b.label.slice(0, 1), cls: b.cls };
}
</script>

<template>
  <!-- Default TOP-LEFT compact 10-player overview card (unmounted when disabled/empty -> zero hidden DOM/img) -->
  <div
    v-if="layout.players.enabled && (previewActive || hasPlayers)"
    class="flex h-full w-full flex-col justify-between rounded-xl border border-[#38d9e8]/40 bg-[#090e17]/94 p-2"
    :style="layout.opacity + 0.06 < 0.99 ? { opacity: Math.min(1, layout.opacity + 0.06) } : undefined"
  >
    <div class="flex items-center justify-between border-b border-white/10 pb-1">
      <span class="rounded border border-[#38d9e8]/45 bg-[#38d9e8]/16 px-1.5 py-0.5 text-[11px] font-bold leading-none text-[#38d9e8]">
        本局十人速览
      </span>
      <span class="num text-[10.5px] leading-none text-[#94a3b8]">{{ layout.toggleSideHotkey }} 显隐</span>
    </div>

    <div
      v-if="!hasPlayers"
      class="flex flex-1 items-center justify-center text-center text-[12px] text-[#94a3b8]"
    >
      进局后展示 10 人五档梯队与闪现异位
    </div>

    <div v-else class="flex flex-1 flex-col justify-between gap-1 overflow-hidden pt-1">
      <div
        v-for="(group, gIdx) in [allRows.ours, allRows.theirs]"
        :key="gIdx"
        class="flex flex-col gap-[2px]"
        :class="gIdx === 1 ? 'border-t border-white/10 pt-1' : ''"
      >
        <div
          v-for="(p, idx) in group.slice(0, 5)"
          :key="p.puuid || `${gIdx}-${idx}`"
          class="flex items-center justify-between gap-1.5 rounded px-1.5 py-[2px] text-[11.5px] leading-tight"
          :class="
            p.isSelf
              ? 'bg-[#5eead4]/16 ring-1 ring-[#5eead4]/35'
              : gIdx === 0
                ? 'bg-[#38bdf8]/[0.08]'
                : 'bg-[#fb7185]/[0.08]'
          "
        >
          <div class="flex min-w-0 items-center gap-1.5">
            <img
              v-if="champIcon(p.championId)"
              :src="champIcon(p.championId)"
              alt=""
              decoding="async"
              width="16"
              height="16"
              class="h-4 w-4 shrink-0 rounded object-cover"
            />
            <span class="truncate font-medium text-white">
              {{ p.gameName || "加载中" }}
            </span>
            <span
              v-if="p.premadeGroup"
              class="shrink-0 rounded bg-[#a855f7]/28 px-1 text-[9.5px] font-bold leading-tight text-[#e9d5ff]"
            >
              黑{{ p.premadeGroup }}
            </span>
            <span
              v-if="p.evaluation?.flashAudit.suspicious"
              class="shrink-0 text-[10px] font-bold text-[#fcd34d]"
              title="闪现 D/F 异位"
            >
              ⚡
            </span>
          </div>

          <div class="flex shrink-0 items-center gap-1">
            <span
              class="rounded border px-1 text-[10px] font-bold leading-tight"
              :class="shortTier(p).cls"
            >
              {{ shortTier(p).text }}
            </span>
            <span
              class="num w-8 text-right text-[11.5px] font-bold"
              :class="aggregateScoreColor(p.evaluation?.shrunkScore)"
            >
              {{ p.evaluation && p.evaluation.sampleCount >= 5 ? formatAggregateScore(p.evaluation.shrunkScore) : "—" }}
            </span>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
