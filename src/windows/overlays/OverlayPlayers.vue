<script setup lang="ts">
import { computed, watch } from "vue";
import SideHotkeyHint from "@/components/SideHotkeyHint.vue";
import { useOverlayLayout } from "@/composables/useOverlayLayout";
import { useLiveStore } from "@/stores/live";
import { useMatchesStore } from "@/stores/matches";
import { aggregateScoreColor, formatAggregateScore, tierBadge } from "@/lib/scoreTheme";
import type { LivePlayerCard } from "@/types/ipc";

const { layout, previewActive, sideHotkey } = useOverlayLayout("players");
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
    class="flex h-full w-full flex-col overflow-hidden rounded-lg border border-[#d4a853]/50 bg-[#11100e]/95 p-[6px]"
    :style="layout.opacity + 0.06 < 0.99 ? { opacity: Math.min(1, layout.opacity + 0.06) } : undefined"
  >
    <div class="flex flex-wrap items-center justify-between gap-1 border-b border-white/10 pb-1">
      <span class="shrink-0 text-[13px] font-bold leading-tight text-[#f0d9a0]">
        本局十人
      </span>
      <SideHotkeyHint :combo="sideHotkey" label="显隐侧栏" />
    </div>

    <div
      v-if="!hasPlayers"
      class="flex flex-1 items-center justify-center text-center text-[12px] text-[#94a3b8]"
    >
      进入对局后显示双方玩家
    </div>

    <div v-else class="team-grid">
      <div
        v-for="(group, gIdx) in [allRows.ours, allRows.theirs]"
        :key="gIdx"
        class="team"
      >
        <div
          v-for="(p, idx) in group.slice(0, 5)"
          :key="p.puuid || `${gIdx}-${idx}`"
          class="player-row flex min-h-0 items-center justify-between gap-1.5 rounded px-1.5 text-[13px] leading-tight"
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
              class="portrait size-[16px] shrink-0 rounded object-cover"
            />
            <span class="truncate font-medium text-white">
              {{ p.gameName || "加载中" }}
            </span>
            <span
              v-if="p.premadeGroup"
              class="party shrink-0 rounded bg-[#a855f7]/28 px-1 text-[12px] font-bold leading-tight text-[#e9d5ff]"
            >
              黑{{ p.premadeGroup }}
            </span>
            <span
              v-if="p.evaluation?.flashAudit.suspicious"
              class="shrink-0 text-[12px] font-bold text-[#fcd34d]"
              title="闪现 D/F 异位"
            >
              ⚡
            </span>
          </div>

          <div class="flex shrink-0 items-center gap-1">
            <span
              class="tier rounded border px-1 text-[12px] font-bold leading-tight"
              :class="shortTier(p).cls"
            >
              {{ shortTier(p).text }}
            </span>
            <span
              class="num min-w-[32px] text-right text-[13px] font-bold"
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

<style scoped>
.team-grid, .team {
  display: grid;
  min-height: 0;
  min-width: 0;
}
.team-grid {
  flex: 1;
  grid-template-rows: repeat(2, minmax(0, 1fr));
  gap: 5px;
  padding-top: 4px;
}
.team {
  grid-template-rows: repeat(5, minmax(0, 1fr));
  gap: 2px;
}
@media (max-height: 253px), (max-width: 300px) {
  .team-grid {
    grid-template: minmax(0, 1fr) / repeat(2, minmax(0, 1fr));
  }
  .player-row {
    padding-inline: 3px;
    gap: 2px;
    font-size: 12px;
  }
  .tier, .portrait {
    display: none;
  }
}
@media (max-width: 310px) {
  .party {
    display: none;
  }
}
</style>
