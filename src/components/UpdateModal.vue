<script setup lang="ts">
import { computed } from "vue";
import { Download, X } from "lucide-vue-next";
import { useAppStore } from "@/stores/app";
import type { ChangelogEntry } from "@/types/ipc";

const store = useAppStore();

const displayedChangelog = computed<ChangelogEntry[]>(() => {
  const list = [...store.changelog];
  const latestVer = store.updateInfo?.latestVersion?.trim();
  if (latestVer && !list.some((item) => item.version === latestVer)) {
    const rawLines = (store.updateInfo?.releaseNotes ?? "")
      .split(/\r?\n/)
      .map((l) => l.replace(/^[-*•#\s]+/, "").trim())
      .filter((l) => l.length > 0 && !l.startsWith("Built from source") && !l.startsWith("---"))
      .slice(0, 4);
    list.unshift({
      version: latestVer,
      date: (store.updateInfo?.publishedAt ?? "").slice(0, 10) || "最新",
      highlights: rawLines.length > 0 ? rawLines : ["包含功能优化与问题修复"],
    });
  }
  return list;
});

function close() {
  if (!store.updateInstalling) {
    store.updateModalOpen = false;
  }
}
</script>

<template>
  <Teleport to="body">
    <div
      v-if="store.updateModalOpen && store.updateInfo?.updateAvailable"
      class="fixed inset-0 z-[120] flex items-center justify-center bg-[#04070e]/75 p-5 backdrop-blur-sm"
      @click.self="close"
    >
      <div
        role="dialog"
        aria-modal="true"
        class="w-full max-w-[540px] overflow-hidden rounded-2xl border border-[#38bdf8]/40 bg-gradient-to-b from-[#131c2e] to-[#0c1220] shadow-[0_28px_70px_rgba(0,0,0,0.85)]"
      >
        <!-- Header -->
        <div class="flex items-start justify-between gap-3 border-b border-white/[0.08] px-5 py-4">
          <div>
            <h3 class="text-[16px] font-extrabold text-white">发现 LeagueKit 新版本</h3>
            <div class="num mt-1 flex flex-wrap items-center gap-2 text-[12px] text-[#94a3b8]">
              <span>当前 v{{ store.updateInfo.currentVersion }}</span>
              <span>→</span>
              <span
                class="rounded-md border border-[#38bdf8]/40 bg-[#38bdf8]/15 px-2 py-0.5 text-[11.5px] font-extrabold text-[#7dd3fc]"
              >
                v{{ store.updateInfo.latestVersion }}
                <template v-if="store.updateInfo.setupSizeBytes > 0">
                  ({{ (store.updateInfo.setupSizeBytes / 1048576).toFixed(1) }} MiB · SHA-256 校验)
                </template>
              </span>
            </div>
          </div>
          <button
            type="button"
            class="grid h-7 w-7 cursor-pointer place-items-center rounded-lg border border-white/[0.1] bg-white/[0.05] text-[#9aa5b8] transition-colors hover:bg-white/[0.12] hover:text-white disabled:opacity-40"
            :disabled="store.updateInstalling"
            title="关闭"
            @click="close"
          >
            <X class="h-4 w-4" />
          </button>
        </div>

        <!-- Body: Standalone Concise Version History -->
        <div class="flex flex-col gap-3.5 px-5 py-4">
          <div class="flex items-center justify-between text-[12px] font-bold text-[#94a3b8]">
            <span>版本更新记录</span>
            <span class="text-[11px] font-normal text-[#64748b]">简要汇总</span>
          </div>

          <div class="flex max-h-[290px] flex-col gap-2.5 overflow-y-auto pr-1">
            <div
              v-for="(entry, idx) in displayedChangelog"
              :key="entry.version"
              class="rounded-[10px] border px-3.5 py-2.5"
              :class="
                idx === 0 || entry.version === store.updateInfo.latestVersion
                  ? 'border-[#38bdf8]/35 bg-[#38bdf8]/[0.08]'
                  : 'border-white/[0.08] bg-white/[0.03]'
              "
            >
              <div class="mb-1.5 flex items-center justify-between gap-2">
                <div class="num flex items-center gap-2 text-[13px] font-extrabold text-white">
                  <span>v{{ entry.version }}</span>
                  <span
                    v-if="entry.version === store.updateInfo.latestVersion"
                    class="rounded bg-[#38bdf8] px-1.5 py-[1px] text-[10px] font-extrabold text-[#071320]"
                  >
                    最新版本
                  </span>
                  <span
                    v-else-if="entry.version === store.updateInfo.currentVersion"
                    class="rounded border border-white/15 bg-white/[0.08] px-1.5 py-[1px] text-[10px] font-semibold text-[#cbd5e1]"
                  >
                    当前版本
                  </span>
                </div>
                <span class="num text-[11px] text-[#7c8ea6]">{{ entry.date }}</span>
              </div>
              <ul class="m-0 flex list-disc flex-col gap-1 pl-4 text-[12px] leading-relaxed text-[#cbd5e1]">
                <li v-for="(h, hi) in entry.highlights" :key="hi">{{ h }}</li>
              </ul>
            </div>
          </div>

          <div
            v-if="!store.updateInfo.expectedSha256"
            class="rounded-lg border border-[#f5c97a]/40 bg-[#f5c97a]/10 px-3 py-2 text-[12px] text-[#fde68a]"
          >
            {{
              store.updateInfo.error ||
              "该版本缺少 SHA256SUMS.txt 校验文件，无法自动安装，请前往 GitHub Release 手动下载。"
            }}
          </div>

          <div v-if="store.updateProgress" class="flex flex-col gap-1.5">
            <div class="flex items-center justify-between text-[11.5px] text-[#bae6fd]">
              <span>{{ store.updateProgress.message }}</span>
              <span v-if="store.updateProgress.stage === 'downloading'" class="num font-extrabold">
                {{ store.updateProgress.percent }}%
              </span>
            </div>
            <div class="h-1.5 w-full overflow-hidden rounded-full bg-white/10">
              <div
                class="h-full rounded-full transition-all duration-200"
                :class="
                  store.updateProgress.stage === 'error'
                    ? 'bg-[#fb7185]'
                    : 'bg-gradient-to-r from-[#38bdf8] to-[#34d399]'
                "
                :style="{
                  width:
                    store.updateProgress.stage === 'verifying' ||
                    store.updateProgress.stage === 'installing'
                      ? '100%'
                      : `${store.updateProgress.percent}%`,
                }"
              />
            </div>
          </div>
        </div>

        <!-- Footer -->
        <div
          class="flex items-center justify-between gap-3 border-t border-white/[0.08] bg-black/25 px-5 py-3"
        >
          <span class="text-[11px] text-[#7c8ea6]">保留战绩库、OCR 模型与全部布局配置</span>
          <div class="flex items-center gap-2">
            <button
              type="button"
              class="cursor-pointer rounded-lg border border-white/[0.12] bg-white/[0.05] px-3.5 py-1.5 text-[12.5px] font-semibold text-[#cbd5e1] transition-colors hover:bg-white/[0.1] hover:text-white disabled:opacity-40"
              :disabled="store.updateInstalling"
              @click="close"
            >
              稍后再说
            </button>
            <button
              type="button"
              class="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-[#38bdf8]/70 bg-gradient-to-r from-[#0284c7] to-[#2563eb] px-4 py-1.5 text-[12.5px] font-bold text-white shadow-[0_4px_16px_rgba(2,132,199,0.35)] transition-opacity hover:opacity-95 disabled:cursor-not-allowed disabled:opacity-50"
              :disabled="store.updateInstalling || !store.updateInfo.expectedSha256"
              @click="store.installUpdate"
            >
              <Download class="h-3.5 w-3.5" />
              {{ store.updateInstalling ? "正在更新…" : "立即更新并重启" }}
            </button>
          </div>
        </div>
      </div>
    </div>
  </Teleport>
</template>
