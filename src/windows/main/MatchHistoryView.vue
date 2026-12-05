<script setup lang="ts">
import { useAppStore } from "@/stores/app";
import { ShieldCheck, Sparkles, Database } from "lucide-vue-next";

const store = useAppStore();
</script>

<template>
  <div class="mx-auto grid max-w-[1320px] grid-cols-[316px_minmax(0,1fr)] gap-4">
    <!-- Left Summoner & Haidou MMR Column -->
    <div class="flex flex-col gap-3.5">
      <section class="rounded-xl border border-white/8 bg-[#12161e]/85 p-4 backdrop-blur-md">
        <div class="flex items-center gap-3">
          <div
            class="grid h-13 w-13 shrink-0 place-items-center rounded-xl border border-[#e5c07b]/40 bg-[#0d121a] text-sm font-bold text-[#e5c07b]"
          >
            {{ store.connection.summoner ? store.connection.summoner.gameName.slice(0, 2) : "未连" }}
          </div>
          <div class="min-w-0">
            <h2 class="truncate text-base font-bold text-[#f2f5f9]">
              <template v-if="store.connection.summoner">
                {{ store.connection.summoner.gameName
                }}<span class="ml-1 text-xs font-normal text-[#6c788b]"
                  >#{{ store.connection.summoner.tagLine }}</span
                >
              </template>
              <template v-else>等待登录英雄联盟客户端</template>
            </h2>
            <p class="mt-0.5 text-xs text-[#a9b5c6]">
              <template v-if="store.connection.summoner">
                Lv.{{ store.connection.summoner.summonerLevel }} · 数据源：{{
                  store.connection.source === "wegame-process"
                    ? "WeGame 进程发现"
                    : store.connection.source === "ux-log"
                      ? "LeagueClientUx 日志回退"
                      : "Lockfile"
                }}
              </template>
              <template v-else>
                自动识别 WeGame 与 Riot 官服客户端，断连不展示演示假数据
              </template>
            </p>
          </div>
        </div>

        <div class="mt-3.5 grid grid-cols-2 gap-2">
          <div class="rounded-lg border border-white/8 bg-[#090d14]/75 p-2.5">
            <div class="text-[10.5px] text-[#6c788b]">海斗近 10 场胜率</div>
            <div class="num mt-0.5 text-lg font-bold text-[#6c788b]">—</div>
            <div class="text-[10px] text-[#6c788b]">需先连接客户端</div>
          </div>
          <div class="rounded-lg border border-white/8 bg-[#090d14]/75 p-2.5">
            <div class="text-[10.5px] text-[#6c788b]">评分引擎 v2</div>
            <div class="num mt-0.5 text-lg font-bold text-[#63e2b7]">—</div>
            <div class="text-[10px] text-[#6c788b]">样本 &lt;5 显式留空</div>
          </div>
        </div>
      </section>

      <!-- Estimated Haidou Hidden MMR Card -->
      <section
        class="rounded-xl border border-[#38d9e8]/30 bg-gradient-to-br from-[#141b27]/90 to-[#0e131c]/90 p-4"
      >
        <div class="mb-2 flex items-center justify-between">
          <div class="flex items-center gap-1.5 text-[13px] font-bold">
            <Sparkles class="h-3.5 w-3.5 text-[#38d9e8]" />
            <span>预估海斗隐藏分</span>
            <span
              class="rounded-full border border-[#38d9e8]/35 bg-[#38d9e8]/12 px-2 py-0.5 text-[9.5px] font-semibold text-[#38d9e8]"
            >
              本地反推
            </span>
          </div>
          <span class="text-[10.5px] text-[#6c788b]">同局排位锚点</span>
        </div>

        <div class="my-2 flex items-baseline justify-between">
          <div class="num text-2xl font-extrabold text-[#6c788b]">—</div>
          <span class="rounded-full border border-white/10 bg-white/[0.04] px-2.5 py-0.5 text-[10.5px] text-[#a9b5c6]">
            待采集有效样本（需 ≥5 场 KIWI）
          </span>
        </div>

        <p class="mt-2 border-t border-dashed border-white/10 pt-2 text-[10.5px] leading-relaxed text-[#6c788b]">
          口径说明：Riot 未公开海斗真实 MMR，WeGame <code>teamelo</code> 已下线。M1 接入 SGP/LCU
          后将通过同局非开黑玩家排位段位锚点加权反推（SQLite 7 天缓存 + 4 req/s 限流），单局输赢不直接加减分。
        </p>
      </section>
    </div>

    <!-- Right Match History Panel -->
    <section class="flex flex-col rounded-xl border border-white/8 bg-[#12161e]/85 p-4 backdrop-blur-md">
      <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-1.5">
          <span
            class="rounded-lg border border-[#63e2b7]/40 bg-[#63e2b7]/12 px-3 py-1 text-xs font-semibold text-[#63e2b7]"
          >
            海克斯大乱斗 · KIWI (2400/3270)
          </span>
          <span class="rounded-lg border border-white/8 bg-white/[0.03] px-3 py-1 text-xs text-[#6c788b]">
            峡谷排位 (420/440)
          </span>
          <span class="rounded-lg border border-white/8 bg-white/[0.03] px-3 py-1 text-xs text-[#6c788b]">
            极地大乱斗 (450)
          </span>
        </div>
        <span class="text-[11px] text-[#6c788b]">M0 基座就绪 · M1 接入 SGP/LCU 实时战绩</span>
      </div>

      <div
        class="flex flex-1 flex-col items-center justify-center rounded-xl border border-dashed border-white/12 bg-[#090d14]/60 px-6 py-14 text-center"
      >
        <div
          class="mb-3 grid h-12 w-12 place-items-center rounded-xl border border-[#63e2b7]/30 bg-[#63e2b7]/10 text-[#63e2b7]"
        >
          <Database class="h-6 w-6" />
        </div>
        <h3 class="text-sm font-bold text-[#f2f5f9]">
          {{ store.connection.connected ? "客户端已就绪，等待 M1 战绩同步模块接入" : "未检测到英雄联盟客户端" }}
        </h3>
        <p class="mt-1.5 max-w-md text-xs leading-relaxed text-[#a9b5c6]">
          本页面遵循「宁可空态不伪造」准则。启动游戏客户端后，后台状态机将自动连接本地 LCU 并探测 SGP
          授权通道（突破 21 场限制、读取完整队友治盾与减伤字段）。
        </p>
        <div class="mt-4 flex flex-wrap justify-center gap-2 text-[11px] text-[#6c788b]">
          <span class="inline-flex items-center gap-1 rounded-md border border-white/8 bg-white/[0.03] px-2.5 py-1">
            <ShieldCheck class="h-3.5 w-3.5 text-[#63e2b7]" />
            零内存读取 · 零进程注入
          </span>
          <span class="rounded-md border border-white/8 bg-white/[0.03] px-2.5 py-1">
            评分引擎 v2（Rust 已单测通过）
          </span>
        </div>
      </div>
    </section>
  </div>
</template>
