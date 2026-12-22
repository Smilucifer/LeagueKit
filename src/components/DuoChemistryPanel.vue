<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { safeInvoke } from "@/lib/tauri";
import { useMatchesStore } from "@/stores/matches";
import type { DuoChemistryReport, DuoPartnerChemistry, QueueFilter } from "@/types/ipc";
import { Users, RefreshCw, Sparkles } from "lucide-vue-next";

const props = defineProps<{
  puuid: string;
  queueFilter: QueueFilter;
}>();

const matchesStore = useMatchesStore();
const report = ref<DuoChemistryReport | null>(null);
const loading = ref(false);
const selectedMatePuuid = ref<string | null>(null);

let reqSeq = 0;

async function loadReport() {
  if (!props.puuid) return;
  const seq = ++reqSeq;
  loading.value = true;
  try {
    const res = await safeInvoke<DuoChemistryReport>("get_duo_chemistry_report", {
      puuid: props.puuid,
      queueFilter: props.queueFilter,
    });
    if (seq !== reqSeq) return;
    report.value = res ?? null;
    if (res && res.partners.length > 0) {
      if (!selectedMatePuuid.value || !res.partners.some((p) => p.puuid === selectedMatePuuid.value)) {
        selectedMatePuuid.value = res.partners[0].puuid;
      }
    } else {
      selectedMatePuuid.value = null;
    }
  } finally {
    if (seq === reqSeq) loading.value = false;
  }
}

watch(
  () => [props.puuid, props.queueFilter] as const,
  () => {
    void loadReport();
  },
  { immediate: true }
);

const activeMate = computed<DuoPartnerChemistry | null>(() => {
  if (!report.value || !selectedMatePuuid.value) return null;
  return report.value.partners.find((p) => p.puuid === selectedMatePuuid.value) ?? report.value.partners[0] ?? null;
});

function pct(v: number): string {
  return (v * 100).toFixed(1) + "%";
}

function wrColorCls(wr: number): string {
  if (wr >= 0.65) return "text-[#6ee7b7]";
  if (wr >= 0.55) return "text-[#5eead4]";
  if (wr <= 0.43) return "text-[#fda4af]";
  return "text-[#e2e8f0]";
}

function toneChipCls(tone: string): string {
  switch (tone) {
    case "positive":
      return "border-[#34d399]/50 bg-[#0b3d2e]/85 text-[#6ee7b7]";
    case "teal":
      return "border-[#5eead4]/45 bg-[#0d3b38]/85 text-[#5eead4]";
    case "danger":
      return "border-[#fb7185]/55 bg-[#4c1020]/85 text-[#fda4af]";
    default:
      return "border-white/12 bg-white/[0.06] text-[#cbd5e1]";
  }
}

function barColor(tone: string): string {
  switch (tone) {
    case "positive":
      return "#34d399";
    case "teal":
      return "#5eead4";
    case "danger":
      return "#fb7185";
    default:
      return "#94a3b8";
  }
}

function champName(id: number): string {
  return matchesStore.championMeta(id)?.name ?? `#${id}`;
}
</script>

<template>
  <div class="flex flex-col gap-3">
    <div v-if="loading && !report" class="mac-well flex items-center justify-center gap-2 py-14 text-[12.5px] text-white/60">
      <RefreshCw class="h-4 w-4 animate-spin text-[#5eead4]" />
      <span>正在从本地 SQLite 分析单排 / 组排与搭子化学反应...</span>
    </div>

    <template v-else-if="report">
      <!-- Solo vs Party Summary Cards -->
      <div class="grid grid-cols-4 gap-2.5">
        <div class="mac-well p-3">
          <div class="text-[11px] text-white/55">单排表现（{{ report.solo.games }} 场）</div>
          <div class="num mt-1 text-[19px] font-black text-[#7dd3fc]">
            {{ report.solo.games > 0 ? pct(report.solo.winRate) : "—" }}
          </div>
          <div class="num mt-0.5 text-[11px] text-white/55">
            <template v-if="report.solo.games > 0">
              {{ report.solo.wins }}胜 {{ report.solo.games - report.solo.wins }}负
              <template v-if="report.solo.avgScore !== null"> · 均分 {{ report.solo.avgScore.toFixed(1) }}</template>
            </template>
            <template v-else>暂无样本</template>
          </div>
        </div>

        <div class="mac-well p-3">
          <div class="text-[11px] text-white/55">双排表现（{{ report.duo.games }} 场）</div>
          <div class="num mt-1 text-[19px] font-black" :class="report.duo.games > 0 ? wrColorCls(report.duo.winRate) : 'text-white/40'">
            {{ report.duo.games > 0 ? pct(report.duo.winRate) : "—" }}
          </div>
          <div class="num mt-0.5 text-[11px] text-white/55">
            <template v-if="report.duo.games > 0">
              {{ report.duo.wins }}胜 {{ report.duo.games - report.duo.wins }}负
              <template v-if="report.duo.avgScore !== null"> · 均分 {{ report.duo.avgScore.toFixed(1) }}</template>
            </template>
            <template v-else>暂无确认双排</template>
          </div>
        </div>

        <div class="mac-well p-3">
          <div class="text-[11px] text-white/55">三排及以上（{{ report.trioPlus.games }} 场）</div>
          <div class="num mt-1 text-[19px] font-black" :class="report.trioPlus.games > 0 ? wrColorCls(report.trioPlus.winRate) : 'text-white/40'">
            {{ report.trioPlus.games > 0 ? pct(report.trioPlus.winRate) : "—" }}
          </div>
          <div class="num mt-0.5 text-[11px] text-white/55">
            <template v-if="report.trioPlus.games > 0">
              {{ report.trioPlus.wins }}胜 {{ report.trioPlus.games - report.trioPlus.wins }}负
              <template v-if="report.trioPlus.avgScore !== null"> · 均分 {{ report.trioPlus.avgScore.toFixed(1) }}</template>
            </template>
            <template v-else>暂无多排样本</template>
          </div>
        </div>

        <div class="mac-well p-3">
          <div class="flex items-center gap-1 text-[11px] text-[#fde68a]">
            <Sparkles class="h-3 w-3" />
            <span>王牌开黑公式</span>
          </div>
          <div class="mt-1.5 text-[12.5px] font-bold leading-snug text-white">
            {{ report.bestFormula || "共同组排样本积累中（需 ≥5 场同定位）" }}
          </div>
          <div class="num mt-1 text-[10.5px] text-white/45">
            已扫描本地 {{ report.scannedGames }} 场有效对局
          </div>
        </div>
      </div>

      <!-- Duo Partner Selector + Role-Pairing Matrix -->
      <div v-if="report.partners.length > 0" class="grid grid-cols-[248px_minmax(0,1fr)] gap-3">
        <div class="flex flex-col gap-1.5">
          <div class="flex items-center justify-between px-1 text-[11px] font-semibold text-white/55">
            <span class="inline-flex items-center gap-1">
              <Users class="h-3.5 w-3.5 text-[#5eead4]" />
              常玩搭子（≥4 场）
            </span>
            <span class="num">{{ report.partners.length }} 位</span>
          </div>

          <button
            v-for="mate in report.partners"
            :key="mate.puuid"
            type="button"
            class="flex w-full cursor-pointer items-center justify-between gap-2 rounded-lg border px-2.5 py-2 text-left transition-colors"
            :class="
              activeMate?.puuid === mate.puuid
                ? 'border-[#5eead4]/45 bg-[#5eead4]/10'
                : 'border-white/[0.07] bg-white/[0.025] hover:bg-white/[0.05]'
            "
            @click="selectedMatePuuid = mate.puuid"
          >
            <div class="min-w-0">
              <div class="truncate text-[12.5px] font-semibold text-white">
                {{ mate.gameName }}
                <span v-if="mate.tagLine" class="text-[10.5px] font-normal text-white/45">#{{ mate.tagLine }}</span>
              </div>
              <div class="num mt-0.5 text-[11px] text-white/55">
                {{ mate.games }} 场 · {{ mate.wins }}胜 {{ mate.losses }}负
              </div>
            </div>
            <span
              class="num shrink-0 rounded border px-1.5 py-0.5 text-[11px] font-bold"
              :class="
                mate.winRate >= 0.6
                  ? 'border-[#34d399]/45 bg-[#0b3d2e]/80 text-[#6ee7b7]'
                  : mate.winRate <= 0.45
                    ? 'border-[#fb7185]/45 bg-[#4c1020]/80 text-[#fda4af]'
                    : 'border-white/12 bg-white/[0.06] text-white/80'
              "
            >
              {{ pct(mate.winRate) }}
            </span>
          </button>
        </div>

        <div v-if="activeMate" class="mac-well flex flex-col gap-3 p-3.5">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div>
              <div class="text-[13.5px] font-bold text-white">
                与 {{ activeMate.gameName }}
                <span v-if="activeMate.tagLine" class="text-[11.5px] font-normal text-white/45">#{{ activeMate.tagLine }}</span>
                的定位搭配胜率矩阵
              </div>
              <div class="num mt-0.5 text-[11.5px] text-white/55">
                共同 {{ activeMate.games }} 场 · 胜率 {{ pct(activeMate.winRate) }}
                <template v-if="activeMate.myAvgScore !== null && activeMate.mateAvgScore !== null">
                  · 我均分 {{ activeMate.myAvgScore.toFixed(1) }} / 搭子均分 {{ activeMate.mateAvgScore.toFixed(1) }}
                </template>
              </div>
            </div>
          </div>

          <div class="rounded-lg border border-[#f5c97a]/28 bg-[#f5c97a]/[0.08] px-3 py-2 text-[12px] text-[#fef3c7]">
            {{ activeMate.verdict }}
          </div>

          <div v-if="activeMate.rolePairs.length > 0" class="flex flex-col gap-2">
            <div
              v-for="(rp, idx) in activeMate.rolePairs"
              :key="idx"
              class="grid grid-cols-[minmax(160px,1.4fr)_56px_1fr_118px] items-center gap-2.5 rounded-lg border border-white/[0.06] bg-white/[0.025] px-3 py-2"
            >
              <div class="truncate text-[12px] font-semibold text-white/90">
                我：{{ rp.myRole }} + TA：{{ rp.mateRole }}
              </div>
              <div class="num text-right text-[11.5px] text-white/55">{{ rp.games }} 场</div>
              <div class="h-1.5 overflow-hidden rounded-full bg-white/[0.08]">
                <div
                  class="h-full rounded-full"
                  :style="{ width: Math.round(rp.winRate * 100) + '%', backgroundColor: barColor(rp.tone) }"
                />
              </div>
              <div class="flex items-center justify-end gap-1.5">
                <span class="num text-[12px] font-bold" :class="wrColorCls(rp.winRate)">
                  {{ pct(rp.winRate) }}
                </span>
                <span
                  class="rounded border px-1.5 py-0.5 text-[10px] font-bold leading-none"
                  :class="toneChipCls(rp.tone)"
                >
                  {{ rp.tag }}
                </span>
              </div>
            </div>
          </div>
          <div v-else class="text-[12px] text-white/50">
            同一套定位组合尚不足 3 场，多打几盘后自动生成定位胜率矩阵。
          </div>

          <div v-if="activeMate.champPairs.length > 0" class="flex flex-wrap items-center gap-1.5 border-t border-white/[0.07] pt-2.5 text-[11.5px] text-white/60">
            <span>高频双人英雄：</span>
            <span
              v-for="(cp, i) in activeMate.champPairs"
              :key="i"
              class="num rounded border border-white/[0.1] bg-white/[0.04] px-2 py-0.5 text-white/85"
            >
              {{ champName(cp.myChampionId) }} + {{ champName(cp.mateChampionId) }}（{{ cp.games }}战{{ cp.wins }}胜）
            </span>
          </div>
        </div>
      </div>

      <div v-else class="mac-well py-12 text-center text-[12.5px] text-white/55">
        当前队列暂无共同出战 ≥4 场的固定搭子；多收集战绩或和好友组排几局后自动呈现化学反应矩阵。
      </div>
    </template>
  </div>
</template>
