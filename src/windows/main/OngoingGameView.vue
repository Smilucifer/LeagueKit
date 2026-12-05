<script setup lang="ts">
import { useAppStore } from "@/stores/app";
import { Users } from "lucide-vue-next";

const store = useAppStore();
const slots = [0, 1, 2, 3, 4];
</script>

<template>
  <div class="flex flex-col gap-3.5">
    <!-- Blue Team Row (Akari 5x2 Top Row) -->
    <section class="flex flex-col gap-2">
      <div
        class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-white/8 border-l-[3px] border-l-[#60a5fa] bg-[#0e131b]/80 px-3 py-2"
      >
        <div class="flex items-center gap-2 text-[13px] font-bold">
          <span class="h-2.5 w-2.5 rounded-full bg-[#60a5fa]" />
          <span>我方阵营（蓝方 · 5 人）</span>
        </div>
        <div class="text-[11px] text-[#6c788b]">
          当前阶段：{{ store.connection.phase }} · 选人或进局后自动拉取同模式近 10 场 + 闪现异位
        </div>
      </div>

      <div class="grid min-w-[1120px] grid-cols-5 gap-2 overflow-x-auto">
        <div
          v-for="i in slots"
          :key="'b-' + i"
          class="flex min-h-[210px] flex-col items-center justify-center gap-1.5 rounded-xl border border-dashed border-white/10 bg-[#0f141d]/70 p-4 text-center"
        >
          <Users class="h-5 w-5 text-[#6c788b]/60" />
          <div class="text-xs font-semibold text-[#a9b5c6]">蓝方 {{ i + 1 }} 号位</div>
          <div class="text-[10.5px] text-[#6c788b]">等待对局数据</div>
        </div>
      </div>
    </section>

    <!-- Red Team Row (Akari 5x2 Bottom Row) -->
    <section class="flex flex-col gap-2">
      <div
        class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-white/8 border-l-[3px] border-l-[#fb7185] bg-[#0e131b]/80 px-3 py-2"
      >
        <div class="flex items-center gap-2 text-[13px] font-bold">
          <span class="h-2.5 w-2.5 rounded-full bg-[#fb7185]" />
          <span>敌方阵营（红方 · 5 人）</span>
        </div>
        <div class="text-[11px] text-[#6c788b]">
          进局（InProgress）后自动加载 5 名对手 · 不足 10 场仅显已有 · 样本 &lt;5 不贴马/混子
        </div>
      </div>

      <div class="grid min-w-[1120px] grid-cols-5 gap-2 overflow-x-auto">
        <div
          v-for="i in slots"
          :key="'r-' + i"
          class="flex min-h-[210px] flex-col items-center justify-center gap-1.5 rounded-xl border border-dashed border-white/10 bg-[#0f141d]/70 p-4 text-center"
        >
          <Users class="h-5 w-5 text-[#6c788b]/60" />
          <div class="text-xs font-semibold text-[#a9b5c6]">红方 {{ i + 1 }} 号位</div>
          <div class="text-[10.5px] text-[#6c788b]">等待对局数据</div>
        </div>
      </div>
    </section>

    <div
      class="rounded-lg border border-white/8 bg-[#0c1018]/80 px-3.5 py-2.5 text-[11px] leading-relaxed text-[#a9b5c6]"
    >
      <b class="text-[#63e2b7]">评分引擎 v2 &amp; 标签口径：</b>
      采用 5 定位软混合权重（输出 / 坦控 / 开团辅 / 软辅 / 战士，无 <code>max()</code> 膨胀）+ 全场截尾均值
      <code>TrimMean_G</code> + 贝叶斯收缩；主梯队零死区（上等马 ≥79 / 中等马 64–79 / 下等马 &lt;64），叠加「👑 车队大哥」「🐟
      隐身混子（n≥8）」「⚡ 闪现异位（少数位≥2次且≥15%）」。
    </div>
  </div>
</template>
