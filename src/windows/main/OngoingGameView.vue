<script setup lang="ts">
import { useAppStore } from "@/stores/app";
import { Users } from "lucide-vue-next";

const store = useAppStore();
const slots = [0, 1, 2, 3, 4];
</script>

<template>
  <div class="mx-auto flex max-w-[1280px] flex-col gap-4">
    <!-- Blue Team Row (Akari 5x2 Top Row) -->
    <section class="mac-card p-4">
      <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2 text-[13px] font-semibold text-white">
          <span class="h-2.5 w-2.5 rounded-full bg-[#38bdf8] shadow-[0_0_8px_rgba(56,189,248,0.5)]" />
          <span>我方阵营</span>
          <span class="rounded-full bg-[#38bdf8]/12 px-2 py-0.5 text-[10.5px] font-medium text-[#7dd3fc]">蓝方 · 5 人</span>
        </div>
        <div class="text-[11px] text-[#7c879b]">
          阶段：{{ store.connection.phase }} · 选人或进局后自动拉取同模式近 10 场 + 闪现异位
        </div>
      </div>

      <div class="grid grid-cols-5 gap-2.5">
        <div
          v-for="i in slots"
          :key="'b-' + i"
          class="mac-well flex min-h-[196px] flex-col items-center justify-center gap-1.5 border-dashed border-white/[0.08] p-4 text-center"
        >
          <div class="grid h-9 w-9 place-items-center rounded-full bg-white/[0.04] text-[#6d788b]">
            <Users class="h-4 w-4" />
          </div>
          <div class="mt-1 text-xs font-medium text-[#b8c2d2]">蓝方 {{ i + 1 }} 号位</div>
          <div class="text-[10.5px] text-[#6d788b]">等待对局数据</div>
        </div>
      </div>
    </section>

    <!-- Red Team Row (Akari 5x2 Bottom Row) -->
    <section class="mac-card p-4">
      <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2 text-[13px] font-semibold text-white">
          <span class="h-2.5 w-2.5 rounded-full bg-[#ff6961] shadow-[0_0_8px_rgba(255,105,97,0.5)]" />
          <span>敌方阵营</span>
          <span class="rounded-full bg-[#ff453a]/12 px-2 py-0.5 text-[10.5px] font-medium text-[#ff8a80]">红方 · 5 人</span>
        </div>
        <div class="text-[11px] text-[#7c879b]">
          进局（InProgress）后自动加载 5 名对手 · 不足 10 场仅显已有 · 样本 &lt;5 不贴标签
        </div>
      </div>

      <div class="grid grid-cols-5 gap-2.5">
        <div
          v-for="i in slots"
          :key="'r-' + i"
          class="mac-well flex min-h-[196px] flex-col items-center justify-center gap-1.5 border-dashed border-white/[0.08] p-4 text-center"
        >
          <div class="grid h-9 w-9 place-items-center rounded-full bg-white/[0.04] text-[#6d788b]">
            <Users class="h-4 w-4" />
          </div>
          <div class="mt-1 text-xs font-medium text-[#b8c2d2]">红方 {{ i + 1 }} 号位</div>
          <div class="text-[10.5px] text-[#6d788b]">等待对局数据</div>
        </div>
      </div>
    </section>

    <div class="mac-well px-4 py-3 text-[11px] leading-relaxed text-[#9aa5b8]">
      <b class="font-semibold text-[#5eead4]">NGA Score &amp; 27 项玩家人设标签口径：</b>
      海斗/大乱斗与峡谷排位评分解耦，基于近 20 场有效对局计算主梯队（上等马 ≥79 / 中等马 64–79 / 下等马 &lt;64），叠加最多 5 枚按色分级趣味标签（金色高光 / 青蓝风格 / 紫橙搞怪，基于真实 SGP/LCU 装备、技能与 101 五档强化统计，n≥8 防误判）。
    </div>
  </div>
</template>
