<script setup lang="ts">
import { computed, ref } from "vue";
import { useAppStore } from "@/stores/app";
import { ShieldCheck, Sparkles, Database } from "lucide-vue-next";

const store = useAppStore();
const selectedQueue = ref<"kiwi" | "ranked" | "aram">("kiwi");

const sourceLabel = computed(() => {
  switch (store.connection.source) {
    case "wegame-process":
      return "WeGame 进程发现";
    case "ux-log":
      return "LeagueClientUx 日志";
    case "lockfile":
      return "Lockfile";
    default:
      return "未连接";
  }
});
</script>

<template>
  <div class="mx-auto grid max-w-[1280px] grid-cols-[318px_minmax(0,1fr)] gap-5">
    <!-- Left Column: Summoner Profile + Estimated Haidou MMR -->
    <div class="flex flex-col gap-4">
      <section class="mac-card p-4">
        <div class="flex items-center gap-3.5">
          <div
            class="grid h-13 w-13 shrink-0 place-items-center rounded-2xl border border-white/12 bg-gradient-to-b from-[#2b3242] to-[#1a1f2b] text-[15px] font-semibold text-[#f5c97a] shadow-[inset_0_1px_0_rgba(255,255,255,0.14)]"
          >
            {{ store.connection.summoner ? store.connection.summoner.gameName.slice(0, 2) : "未连" }}
          </div>
          <div class="min-w-0">
            <h2 class="truncate text-[16px] font-semibold tracking-tight text-white">
              <template v-if="store.connection.summoner">
                {{ store.connection.summoner.gameName
                }}<span class="ml-1 text-xs font-normal text-[#7c879b]">
                  #{{ store.connection.summoner.tagLine }}
                </span>
              </template>
              <template v-else>等待英雄联盟客户端</template>
            </h2>
            <p class="mt-0.5 text-[11.5px] text-[#9aa5b8]">
              <template v-if="store.connection.summoner">
                Lv.{{ store.connection.summoner.summonerLevel }} · {{ sourceLabel }}
                <span v-if="store.connection.sgpRegion" class="text-[#707b8f]">
                  · {{ store.connection.sgpRegion }}
                </span>
              </template>
              <template v-else>
                自动识别 WeGame 与 Riot 客户端，断连不展示假数据
              </template>
            </p>
          </div>
        </div>

        <div class="mt-4 grid grid-cols-2 gap-2.5">
          <div class="mac-well p-3">
            <div class="text-[10.5px] font-medium text-[#7c879b]">海斗近 10 场胜率</div>
            <div class="num mt-1 text-xl font-semibold text-[#707b8f]">—</div>
            <div class="mt-0.5 text-[10px] text-[#6d788b]">
              {{ store.connection.connected ? "M1 战绩库接入后展示" : "需先连接客户端" }}
            </div>
          </div>
          <div class="mac-well p-3">
            <div class="text-[10.5px] font-medium text-[#7c879b]">评分引擎 v2</div>
            <div class="num mt-1 text-xl font-semibold text-[#5eead4]">—</div>
            <div class="mt-0.5 text-[10px] text-[#6d788b]">样本 &lt;5 显式留空</div>
          </div>
        </div>
      </section>

      <!-- Estimated Haidou Hidden MMR Card -->
      <section class="mac-card p-4">
        <div class="flex items-center justify-between">
          <div class="flex items-center gap-1.5 text-[13px] font-semibold text-white">
            <Sparkles class="h-3.5 w-3.5 text-[#38bdf8]" />
            <span>预估海斗隐藏分</span>
          </div>
          <span
            class="rounded-full border border-[#38bdf8]/25 bg-[#38bdf8]/10 px-2 py-0.5 text-[10px] font-medium text-[#7dd3fc]"
          >
            本地反推
          </span>
        </div>

        <div class="my-3 flex items-baseline justify-between">
          <div class="num text-[26px] font-semibold tracking-tight text-[#707b8f]">—</div>
          <span class="rounded-full border border-white/[0.08] bg-white/[0.04] px-2.5 py-0.5 text-[10.5px] text-[#a8b2c3]">
            需 ≥5 场 KIWI 样本
          </span>
        </div>

        <p class="border-t border-white/[0.06] pt-2.5 text-[11px] leading-relaxed text-[#7c879b]">
          口径说明：Riot 未公开海斗真实 MMR，WeGame <code class="text-[#a8b2c3]">teamelo</code> 已下线。M1 接入 SGP/LCU
          后将按同局非开黑排位锚点加权反推（SQLite 7 天缓存 + 4 req/s 限流），单局输赢不直接加减分。
        </p>
      </section>
    </div>

    <!-- Right Column: Match History Panel -->
    <section class="mac-card flex flex-col p-5">
      <div class="mb-4 flex flex-wrap items-center justify-between gap-3">
        <!-- macOS Segmented Queue Filter -->
        <div class="mac-segmented">
          <button
            type="button"
            class="mac-seg-btn"
            :class="{ active: selectedQueue === 'kiwi' }"
            @click="selectedQueue = 'kiwi'"
          >
            海克斯大乱斗 · KIWI
          </button>
          <button
            type="button"
            class="mac-seg-btn"
            :class="{ active: selectedQueue === 'ranked' }"
            @click="selectedQueue = 'ranked'"
          >
            峡谷排位
          </button>
          <button
            type="button"
            class="mac-seg-btn"
            :class="{ active: selectedQueue === 'aram' }"
            @click="selectedQueue = 'aram'"
          >
            极地大乱斗
          </button>
        </div>

        <span class="text-[11px] text-[#7c879b]">
          {{ store.connection.connected ? "LCU 通道已就绪 · M1 接入实时战绩" : "M0 基座就绪 · 等待客户端" }}
        </span>
      </div>

      <div
        class="mac-well flex flex-1 flex-col items-center justify-center border-dashed border-white/[0.09] px-6 py-16 text-center"
      >
        <div
          class="mb-3.5 grid h-12 w-12 place-items-center rounded-2xl border border-white/10 bg-white/[0.05] text-[#5eead4] shadow-[inset_0_1px_0_rgba(255,255,255,0.1)]"
        >
          <Database class="h-5 w-5" />
        </div>
        <h3 class="text-[14.5px] font-semibold text-white">
          {{
            store.connection.connected
              ? "客户端已连接，等待 M1 战绩同步模块接入"
              : "未检测到英雄联盟客户端"
          }}
        </h3>
        <p class="mt-2 max-w-md text-[12px] leading-relaxed text-[#9aa5b8]">
          本页面遵循「宁可空态不伪造」准则。启动游戏客户端后，后台状态机自动建立本地 LCU WebSocket 连接并探测 SGP
          授权通道（突破 21 场限制、读取完整队友治盾与减伤字段）。
        </p>
        <div class="mt-5 flex flex-wrap justify-center gap-2 text-[11px] text-[#8d98ab]">
          <span class="inline-flex items-center gap-1.5 rounded-full border border-white/[0.08] bg-white/[0.04] px-3 py-1">
            <ShieldCheck class="h-3.5 w-3.5 text-[#5eead4]" />
            零内存读取 · 零进程注入
          </span>
          <span class="rounded-full border border-white/[0.08] bg-white/[0.04] px-3 py-1">
            评分引擎 v2（Rust 单测全绿）
          </span>
        </div>
      </div>
    </section>
  </div>
</template>
