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
const error = ref<string | null>(null);
const selectedMatePuuid = ref<string | null>(null);

let reqSeq = 0;

async function loadReport() {
  if (!props.puuid) {
    report.value = null;
    error.value = null;
    loading.value = false;
    selectedMatePuuid.value = null;
    return;
  }
  const seq = ++reqSeq;
  loading.value = true;
  error.value = null;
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
  } catch (err) {
    if (seq !== reqSeq) return;
    report.value = null;
    selectedMatePuuid.value = null;
    error.value = err instanceof Error ? err.message : String(err);
  } finally {
    if (seq === reqSeq) loading.value = false;
  }
}

watch(
  () => [props.puuid, props.queueFilter] as const,
  () => {
    report.value = null;
    error.value = null;
    selectedMatePuuid.value = null;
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
  if (wr >= 0.65) return "text-[#f0d9a0]";
  if (wr >= 0.55) return "text-[#7aa2f7]";
  if (wr <= 0.43) return "text-[#fda4af]";
  return "text-[#f5efe6]";
}

function toneChipCls(tone: string): string {
  switch (tone) {
    case "positive":
      return "border-[#d8b46a]/60 bg-[#241d13] text-[#f0d9a0]";
    case "teal":
      return "border-[#7aa2f7]/55 bg-[#7aa2f7]/14 text-[#93c5fd]";
    case "danger":
      return "border-[#d9778a]/55 bg-[#d9778a]/16 text-[#fda4af]";
    default:
      return "border-[#9a7b42]/35 bg-[#191613] text-[#a99e8e]";
  }
}

function barBg(tone: string): string {
  switch (tone) {
    case "positive":
      return "linear-gradient(90deg, #7aa2f7 0%, #f0d9a0 100%)";
    case "teal":
      return "#7aa2f7";
    case "danger":
      return "#d9778a";
    default:
      return "#9a7b42";
  }
}

function champName(id: number): string {
  return matchesStore.championMeta(id)?.name ?? `#${id}`;
}
</script>

<template>
  <div class="flex flex-col gap-3.5">
    <!-- Loading State -->
    <div v-if="loading && !report" class="gilded-frame chamfer-md">
      <div class="chamfer-md flex items-center justify-center gap-2 bg-[#13110f] py-14 text-[12.5px] text-[#a99e8e]">
        <RefreshCw class="h-4 w-4 animate-spin text-[#d8b46a]" />
        <span>正在从本地 SQLite 分析单排 / 组排与搭子化学反应...</span>
      </div>
    </div>

    <!-- Error State -->
    <div v-else-if="error" class="gilded-frame-defeat chamfer-md">
      <div class="chamfer-md flex flex-wrap items-center justify-between gap-3 bg-[#141111] px-4 py-3.5 text-[12.5px] text-[#fda4af]">
        <span class="min-w-0">加载车队化学反应失败：{{ error }}</span>
        <button
          type="button"
          class="chamfer-sm inline-flex shrink-0 cursor-pointer items-center gap-1.5 whitespace-nowrap border border-[#d9778a]/55 bg-[#191613] px-3 py-1 text-[11.5px] font-semibold text-[#fda4af] transition-colors hover:bg-[#d9778a]/20 disabled:opacity-50"
          :disabled="loading"
          @click="loadReport()"
        >
          <RefreshCw class="h-3.5 w-3.5" :class="loading ? 'animate-spin' : ''" />
          重试
        </button>
      </div>
    </div>

    <template v-else-if="report">
      <!-- Top 4 Summary Cards (Obsidian Gilded Chamfered) -->
      <div class="grid grid-cols-1 gap-2.5 sm:grid-cols-2 lg:grid-cols-4">
        <!-- Solo -->
        <div class="gilded-frame chamfer-md">
          <div class="chamfer-md flex h-full flex-col justify-between bg-[#13110f] p-3.5">
            <div class="flex items-center justify-between text-[11px] text-[#a99e8e]">
              <span>单排表现</span>
              <span class="font-tech whitespace-nowrap text-[#d8b46a]">{{ report.solo.games }} 场</span>
            </div>
            <div class="font-display num mt-1.5 text-[22px] leading-none font-bold text-[#7aa2f7]">
              {{ report.solo.games > 0 ? pct(report.solo.winRate) : "—" }}
            </div>
            <div class="num mt-1.5 text-[11px] text-[#a99e8e]">
              <template v-if="report.solo.games > 0">
                {{ report.solo.wins }}胜 {{ report.solo.games - report.solo.wins }}负
                <template v-if="report.solo.avgScore !== null">
                  · 均分 <strong class="text-[#f5efe6]">{{ report.solo.avgScore.toFixed(1) }}</strong>
                </template>
              </template>
              <template v-else>暂无样本</template>
            </div>
          </div>
        </div>

        <!-- Duo -->
        <div class="gilded-frame chamfer-md">
          <div class="chamfer-md flex h-full flex-col justify-between bg-[#13110f] p-3.5">
            <div class="flex items-center justify-between text-[11px] text-[#a99e8e]">
              <span>双排表现</span>
              <span class="font-tech whitespace-nowrap text-[#d8b46a]">{{ report.duo.games }} 场</span>
            </div>
            <div
              class="font-display num mt-1.5 text-[22px] leading-none font-bold"
              :class="report.duo.games > 0 ? wrColorCls(report.duo.winRate) : 'text-[#a99e8e]'"
            >
              {{ report.duo.games > 0 ? pct(report.duo.winRate) : "—" }}
            </div>
            <div class="num mt-1.5 text-[11px] text-[#a99e8e]">
              <template v-if="report.duo.games > 0">
                {{ report.duo.wins }}胜 {{ report.duo.games - report.duo.wins }}负
                <template v-if="report.duo.avgScore !== null">
                  · 均分 <strong class="text-[#f5efe6]">{{ report.duo.avgScore.toFixed(1) }}</strong>
                </template>
              </template>
              <template v-else>暂无确认双排</template>
            </div>
          </div>
        </div>

        <!-- Trio+ -->
        <div class="gilded-frame chamfer-md">
          <div class="chamfer-md flex h-full flex-col justify-between bg-[#13110f] p-3.5">
            <div class="flex items-center justify-between text-[11px] text-[#a99e8e]">
              <span>三排及以上</span>
              <span class="font-tech whitespace-nowrap text-[#d8b46a]">{{ report.trioPlus.games }} 场</span>
            </div>
            <div
              class="font-display num mt-1.5 text-[22px] leading-none font-bold"
              :class="report.trioPlus.games > 0 ? wrColorCls(report.trioPlus.winRate) : 'text-[#a99e8e]'"
            >
              {{ report.trioPlus.games > 0 ? pct(report.trioPlus.winRate) : "—" }}
            </div>
            <div class="num mt-1.5 text-[11px] text-[#a99e8e]">
              <template v-if="report.trioPlus.games > 0">
                {{ report.trioPlus.wins }}胜 {{ report.trioPlus.games - report.trioPlus.wins }}负
                <template v-if="report.trioPlus.avgScore !== null">
                  · 均分 <strong class="text-[#f5efe6]">{{ report.trioPlus.avgScore.toFixed(1) }}</strong>
                </template>
              </template>
              <template v-else>暂无多排样本</template>
            </div>
          </div>
        </div>

        <!-- Best Formula Card + Manual Refresh -->
        <div class="gilded-frame chamfer-md">
          <div class="chamfer-md flex h-full flex-col justify-between bg-[#241d13] p-3.5">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-1 text-[11px] font-semibold text-[#f0d9a0]">
                <Sparkles class="h-3.5 w-3.5 shrink-0 text-[#d8b46a]" />
                <span>王牌开黑公式</span>
              </div>
              <button
                type="button"
                title="重新统计本地车队化学反应"
                aria-label="刷新车队化学反应数据"
                class="inline-flex h-5 w-5 cursor-pointer items-center justify-center border border-[#d8b46a]/40 bg-[#191613]/80 text-[#d8b46a] transition-colors hover:border-[#f0d9a0] hover:text-[#f0d9a0] disabled:opacity-50"
                :disabled="loading"
                @click="loadReport()"
              >
                <RefreshCw class="h-3 w-3" :class="loading ? 'animate-spin' : ''" />
              </button>
            </div>
            <div class="mt-1.5 text-[12.5px] leading-snug font-bold text-[#f5efe6]">
              {{ report.bestFormula || "共同组排样本积累中（需 ≥5 场同定位）" }}
            </div>
            <div class="num mt-1.5 text-[10.5px] text-[#d8b46a]">
              已扫描本地 {{ report.scannedGames }} 场有效对局
            </div>
          </div>
        </div>
      </div>

      <!-- Duo Partner Selector + Role-Pairing Matrix -->
      <div v-if="report.partners.length > 0" class="grid grid-cols-1 items-start gap-3.5 lg:grid-cols-[260px_minmax(0,1fr)]">
        <!-- Left Partner List -->
        <div class="gilded-frame chamfer-md">
          <div class="chamfer-md flex flex-col gap-1.5 bg-[#13110f] p-3">
            <div class="mb-1 flex items-center justify-between border-b border-[#9a7b42]/30 pb-2 text-[11.5px] font-bold text-[#f0d9a0]">
              <span class="inline-flex items-center gap-1.5">
                <span class="diamond-rivet" />
                <Users class="h-3.5 w-3.5 text-[#d8b46a]" />
                <span>常玩搭子（≥4 场）</span>
              </span>
              <span class="font-tech whitespace-nowrap text-[#a99e8e]">{{ report.partners.length }} 位</span>
            </div>

            <button
              v-for="mate in report.partners"
              :key="mate.puuid"
              type="button"
              class="chamfer-sm flex w-full cursor-pointer items-center justify-between gap-2 border px-2.5 py-2 text-left transition-colors"
              :class="[
                activeMate?.puuid === mate.puuid
                  ? 'border-[#d8b46a]/65 bg-[#241d13]'
                  : 'border-[#9a7b42]/25 bg-[#191613] hover:border-[#9a7b42]/55 hover:bg-[#221e19]',
                mate.games >= 5 && mate.games <= 9 ? 'border-dashed' : '',
              ]"
              @click="selectedMatePuuid = mate.puuid"
            >
              <div class="min-w-0">
                <div
                  class="truncate text-[12.5px] font-semibold"
                  :class="activeMate?.puuid === mate.puuid ? 'text-[#f0d9a0]' : 'text-[#f5efe6]'"
                >
                  {{ mate.gameName }}
                  <span v-if="mate.tagLine" class="text-[10.5px] font-normal text-[#a99e8e]">#{{ mate.tagLine }}</span>
                </div>
                <div class="num mt-0.5 flex flex-wrap items-center gap-1.5 text-[11px] text-[#a99e8e]">
                  <span class="whitespace-nowrap">{{ mate.games }} 场 · {{ mate.wins }}胜 {{ mate.losses }}负</span>
                  <span
                    v-if="mate.games < 5"
                    class="whitespace-nowrap border border-[#9a7b42]/35 bg-[#13110f] px-1 py-0.5 text-[9.5px] leading-none text-[#a99e8e]"
                  >
                    样本不足
                  </span>
                  <span
                    v-else-if="mate.games <= 9"
                    class="whitespace-nowrap border border-dashed border-[#9a7b42]/45 bg-[#13110f] px-1 py-0.5 text-[9.5px] leading-none text-[#a99e8e]"
                  >
                    低样本
                  </span>
                </div>
              </div>
              <span
                class="font-tech shrink-0 whitespace-nowrap border px-1.5 py-0.5 text-[11px] font-bold"
                :class="
                  mate.games < 5
                    ? 'border-[#9a7b42]/35 bg-[#191613] text-[#a99e8e]'
                    : mate.winRate >= 0.6
                      ? 'border-[#d8b46a]/55 bg-[#241d13] text-[#f0d9a0]'
                      : mate.winRate <= 0.45
                        ? 'border-[#d9778a]/50 bg-[#d9778a]/15 text-[#fda4af]'
                        : 'border-[#7aa2f7]/45 bg-[#7aa2f7]/12 text-[#93c5fd]'
                "
              >
                {{ pct(mate.winRate) }}
              </span>
            </button>
          </div>
        </div>

        <!-- Right Matrix Panel -->
        <div v-if="activeMate" class="gilded-frame chamfer-md min-w-0">
          <div class="chamfer-md flex flex-col gap-3.5 bg-[#13110f] p-4">
            <div class="flex flex-wrap items-center justify-between gap-2 border-b border-[#9a7b42]/30 pb-2.5">
              <div>
                <div class="flex items-center gap-2 text-[14px] font-bold text-[#f5efe6]">
                  <span class="diamond-rivet" />
                  <span>
                    与 <span class="text-[#f0d9a0]">{{ activeMate.gameName }}</span>
                    <span v-if="activeMate.tagLine" class="ml-0.5 text-[11.5px] font-normal text-[#a99e8e]">#{{ activeMate.tagLine }}</span>
                    的定位搭配胜率矩阵
                  </span>
                </div>
                <div class="num mt-1 text-[11.5px] text-[#a99e8e]">
                  共同 <strong class="text-[#f5efe6]">{{ activeMate.games }}</strong> 场 · 胜率
                  <strong :class="wrColorCls(activeMate.winRate)">{{ pct(activeMate.winRate) }}</strong>
                  <template v-if="activeMate.myAvgScore !== null && activeMate.mateAvgScore !== null">
                    · 我均分 <strong class="text-[#f0d9a0]">{{ activeMate.myAvgScore.toFixed(1) }}</strong> / 搭子均分
                    <strong class="text-[#93c5fd]">{{ activeMate.mateAvgScore.toFixed(1) }}</strong>
                  </template>
                </div>
              </div>
            </div>

            <!-- Verdict Summary Box -->
            <div class="gilded-frame chamfer-sm">
              <div class="chamfer-sm bg-[#241d13] px-3.5 py-2.5 text-[12px] leading-relaxed font-medium text-[#f0d9a0]">
                {{ activeMate.verdict }}
              </div>
            </div>

            <!-- Role-Pairing Win Rate Matrix -->
            <div v-if="activeMate.rolePairs.length > 0" class="flex flex-col gap-2">
              <div
                v-for="(rp, idx) in activeMate.rolePairs"
                :key="idx"
                class="chamfer-sm grid grid-cols-1 items-center gap-2 border px-3 py-2 sm:grid-cols-[minmax(150px,1.4fr)_56px_1fr_auto]"
                :class="
                  rp.games >= 5 && rp.games <= 9
                    ? 'border-dashed border-[#9a7b42]/45 bg-[#191613]'
                    : 'border-[#9a7b42]/25 bg-[#191613]'
                "
              >
                <div class="truncate text-[12px] font-semibold text-[#f5efe6]">
                  我：{{ rp.myRole }} + TA：{{ rp.mateRole }}
                </div>
                <div class="font-tech whitespace-nowrap text-left text-[11.5px] text-[#a99e8e] sm:text-right">
                  {{ rp.games }} 场
                </div>
                <div class="h-1.5 overflow-hidden bg-[#221e19]">
                  <div
                    class="h-full"
                    :style="{
                      width: Math.round(rp.winRate * 100) + '%',
                      background: rp.games < 5 ? '#9a7b42' : barBg(rp.tone),
                    }"
                  />
                </div>
                <div class="flex items-center justify-end gap-1.5 whitespace-nowrap">
                  <span
                    class="font-tech whitespace-nowrap text-[12.5px] font-bold"
                    :class="rp.games < 5 ? 'text-[#a99e8e]' : wrColorCls(rp.winRate)"
                  >
                    {{ pct(rp.winRate) }}
                  </span>
                  <span
                    v-if="rp.games < 5"
                    class="whitespace-nowrap border border-[#9a7b42]/35 bg-[#13110f] px-1.5 py-0.5 text-[10px] leading-none font-semibold text-[#a99e8e]"
                    :title="rp.tag"
                  >
                    样本不足
                  </span>
                  <template v-else>
                    <span
                      v-if="rp.games <= 9"
                      class="whitespace-nowrap border border-dashed border-[#9a7b42]/45 bg-[#13110f] px-1.5 py-0.5 text-[10px] leading-none font-semibold text-[#a99e8e]"
                    >
                      低样本
                    </span>
                    <span
                      class="whitespace-nowrap border px-1.5 py-0.5 text-[10px] leading-none font-bold"
                      :class="toneChipCls(rp.tone)"
                    >
                      {{ rp.tag }}
                    </span>
                  </template>
                </div>
              </div>
            </div>
            <div v-else class="border border-dashed border-[#9a7b42]/30 bg-[#191613] px-3.5 py-4 text-center text-[12px] text-[#a99e8e]">
              同一套定位组合尚不足 3 场，多打几盘后自动生成定位胜率矩阵。
            </div>

            <!-- High-Frequency Duo Champions -->
            <div
              v-if="activeMate.champPairs.length > 0"
              class="flex flex-wrap items-center gap-1.5 border-t border-[#9a7b42]/25 pt-3 text-[11.5px] text-[#a99e8e]"
            >
              <span class="whitespace-nowrap font-medium text-[#d8b46a]">高频双人英雄：</span>
              <span
                v-for="(cp, i) in activeMate.champPairs"
                :key="i"
                class="chamfer-sm num whitespace-nowrap border border-[#9a7b42]/35 bg-[#191613] px-2.5 py-0.5 text-[#f5efe6]"
              >
                {{ champName(cp.myChampionId) }} + {{ champName(cp.mateChampionId) }}
                <span class="text-[#d8b46a]">（{{ cp.games }}战{{ cp.wins }}胜）</span>
              </span>
            </div>
          </div>
        </div>
      </div>

      <!-- Empty Partners State -->
      <div v-else class="gilded-frame chamfer-md">
        <div class="chamfer-md bg-[#13110f] px-6 py-12 text-center text-[12.5px] text-[#a99e8e]">
          当前队列暂无共同出战 ≥4 场的固定搭子；多收集战绩或和好友组排几局后自动呈现化学反应矩阵。
        </div>
      </div>
    </template>

    <!-- Fallback Empty State when report is null and not loading -->
    <div v-else class="gilded-frame chamfer-md">
      <div class="chamfer-md flex flex-col items-center justify-center gap-2 bg-[#13110f] px-6 py-12 text-center text-[12.5px] text-[#a99e8e]">
        <span>暂无可分析的车队化学反应数据</span>
        <button
          type="button"
          class="chamfer-sm inline-flex cursor-pointer items-center gap-1.5 whitespace-nowrap border border-[#d8b46a]/50 bg-[#241d13] px-3 py-1 text-[11.5px] font-semibold text-[#f0d9a0] hover:border-[#f0d9a0]"
          @click="loadReport()"
        >
          <RefreshCw class="h-3.5 w-3.5" />
          重新分析
        </button>
      </div>
    </div>
  </div>
</template>
