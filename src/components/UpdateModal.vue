<script setup lang="ts">
import { computed, onMounted, onUnmounted } from "vue";
import { Download, RefreshCw, ScrollText, X } from "lucide-vue-next";
import { useAppStore } from "@/stores/app";
import type { ChangelogEntry } from "@/types/ipc";

const store = useAppStore();

const hasUpdate = computed(() => Boolean(store.updateInfo?.updateAvailable));
const currentVersion = computed(() => store.updateInfo?.currentVersion || store.appVersion);

const displayedChangelog = computed<ChangelogEntry[]>(() => {
  const list = [...store.changelog];
  const latestVer = store.updateInfo?.latestVersion?.trim();
  if (hasUpdate.value && latestVer && !list.some((item) => item.version === latestVer)) {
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

function onGlobalKeydown(e: KeyboardEvent) {
  if (e.key === "Escape" && store.updateModalOpen) {
    close();
  }
}

onMounted(() => {
  window.addEventListener("keydown", onGlobalKeydown);
});

onUnmounted(() => {
  window.removeEventListener("keydown", onGlobalKeydown);
});
</script>

<template>
  <Teleport to="body">
    <div
      v-if="store.updateModalOpen"
      class="fixed inset-x-0 bottom-0 top-[46px] z-[120] flex items-center justify-center bg-[#0b0a09]/85 p-5"
      @click.self="close"
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="update-modal-title"
        class="chamfer-lg w-full max-w-[540px]"
        :class="hasUpdate ? 'gilded-frame-gold' : 'gilded-frame'"
      >
        <div class="chamfer-lg relative overflow-hidden bg-[#13110f]">
          <!-- Four Corner Diamond Rivets -->
          <span class="diamond-rivet pointer-events-none absolute left-2.5 top-2.5 z-10" />
          <span class="diamond-rivet pointer-events-none absolute right-2.5 top-2.5 z-10" />
          <span class="diamond-rivet pointer-events-none absolute bottom-2.5 left-2.5 z-10" />
          <span class="diamond-rivet pointer-events-none absolute bottom-2.5 right-2.5 z-10" />

          <!-- Header -->
          <div class="flex items-start justify-between gap-3 border-b border-[#9a7b42]/30 bg-[#0e0c0a] px-6 py-4">
            <div>
              <h3
                id="update-modal-title"
                class="font-display flex items-center gap-2 text-[16px] font-bold tracking-wide text-[#f5efe6]"
              >
                <ScrollText v-if="!hasUpdate" class="h-4 w-4 text-[#d8b46a]" />
                <span>{{ hasUpdate ? "发现 LeagueKit 新版本" : "LeagueKit 更新日志" }}</span>
              </h3>

              <!-- Update Available Subtitle -->
              <div
                v-if="hasUpdate && store.updateInfo"
                class="font-tech mt-1.5 flex flex-wrap items-center gap-2 text-[12px] text-[#a99e8e]"
              >
                <span>当前 v{{ currentVersion }}</span>
                <span class="text-[#d8b46a]">→</span>
                <span
                  class="chamfer-sm border border-[#d8b46a]/60 bg-[#241d13] px-2 py-0.5 text-[11.5px] font-bold text-[#f0d9a0]"
                >
                  v{{ store.updateInfo.latestVersion }}
                  <template v-if="store.updateInfo.setupSizeBytes > 0">
                    ({{ (store.updateInfo.setupSizeBytes / 1048576).toFixed(1) }} MiB · SHA-256 校验)
                  </template>
                </span>
              </div>

              <!-- Changelog History Subtitle -->
              <div v-else class="font-tech mt-1.5 flex flex-wrap items-center gap-2 text-[12px] text-[#a99e8e]">
                <span>当前 v{{ currentVersion }}</span>
                <span
                  v-if="store.updateChecking"
                  class="chamfer-sm border border-[#7aa2f7]/40 bg-[#7aa2f7]/12 px-2 py-0.5 text-[11px] font-semibold text-[#93c5fd]"
                >
                  正在检查更新…
                </span>
                <span
                  v-else-if="store.updateInfo && !store.updateInfo.error"
                  class="chamfer-sm border border-[#52e0a8]/40 bg-[#52e0a8]/12 px-2 py-0.5 text-[11px] font-semibold text-[#52e0a8]"
                >
                  已是最新版本
                </span>
                <span
                  v-else-if="store.updateInfo?.error"
                  class="chamfer-sm border border-[#fdba74]/45 bg-[#fdba74]/12 px-2 py-0.5 text-[11px] font-semibold text-[#fdba74]"
                  :title="store.updateInfo.error"
                >
                  检查更新失败
                </span>
                <span
                  v-else
                  class="chamfer-sm border border-[#9a7b42]/35 bg-[#191613] px-2 py-0.5 text-[11px] text-[#d8b46a]"
                >
                  历史版本记录
                </span>
              </div>
            </div>

            <button
              type="button"
              class="chamfer-sm grid h-7 w-7 cursor-pointer place-items-center border border-[#9a7b42]/35 bg-[#191613] text-[#a99e8e] transition-colors hover:border-[#d8b46a]/65 hover:bg-[#241d13] hover:text-[#f0d9a0] disabled:opacity-40"
              :disabled="store.updateInstalling"
              title="关闭"
              aria-label="关闭更新日志弹窗"
              @click="close"
            >
              <X class="h-4 w-4" />
            </button>
          </div>

          <!-- Body: Standalone Concise Version History -->
          <div class="flex flex-col gap-3.5 px-6 py-4">
            <div class="flex items-center justify-between text-[12px] font-bold text-[#a99e8e]">
              <span>版本更新记录</span>
              <span class="font-tech text-[11px] font-semibold text-[#a99e8e]">
                共 {{ displayedChangelog.length }} 个版本
              </span>
            </div>

            <div class="flex max-h-[320px] flex-col gap-2.5 overflow-y-auto pr-1">
              <div
                v-for="(entry, idx) in displayedChangelog"
                :key="entry.version"
                class="chamfer-sm border px-3.5 py-2.5"
                :class="
                  hasUpdate
                    ? idx === 0 || entry.version === store.updateInfo?.latestVersion
                      ? 'border-[#d8b46a]/60 bg-[#241d13]'
                      : 'border-[#9a7b42]/25 bg-[#191613]'
                    : entry.version === currentVersion
                      ? 'border-[#d8b46a]/55 bg-[#241d13]'
                      : 'border-[#9a7b42]/25 bg-[#191613]'
                "
              >
                <div class="mb-1.5 flex items-center justify-between gap-2">
                  <div class="font-tech flex items-center gap-2 text-[13.5px] font-bold text-[#f5efe6]">
                    <span>v{{ entry.version }}</span>
                    <span
                      v-if="hasUpdate && entry.version === store.updateInfo?.latestVersion"
                      class="chamfer-sm bg-[#d8b46a] px-1.5 py-[1px] text-[10px] font-extrabold text-[#0b0a09]"
                    >
                      最新版本
                    </span>
                    <span
                      v-else-if="entry.version === currentVersion"
                      class="chamfer-sm border px-1.5 py-[1px] text-[10px] font-semibold"
                      :class="
                        hasUpdate
                          ? 'border-[#9a7b42]/35 bg-[#191613] text-[#a99e8e]'
                          : 'border-[#d8b46a]/55 bg-[#241d13] text-[#f0d9a0]'
                      "
                    >
                      当前版本
                    </span>
                  </div>
                  <span class="font-tech text-[11px] text-[#a99e8e]">{{ entry.date }}</span>
                </div>
                <ul class="m-0 flex list-disc flex-col gap-1 pl-4 text-[12px] leading-relaxed text-[#f5efe6]/85 marker:text-[#d8b46a]">
                  <li v-for="(h, hi) in entry.highlights" :key="hi">{{ h }}</li>
                </ul>
              </div>
            </div>

            <div
              v-if="hasUpdate && store.updateInfo && !store.updateInfo.expectedSha256"
              class="chamfer-sm border border-[#fdba74]/45 bg-[#fdba74]/10 px-3 py-2 text-[12px] text-[#fdba74]"
            >
              {{
                store.updateInfo.error ||
                "该版本缺少 SHA256SUMS.txt 校验文件，无法自动安装，请前往 GitHub Release 手动下载。"
              }}
            </div>

            <div v-if="hasUpdate && store.updateProgress" class="flex flex-col gap-1.5">
              <div class="flex items-center justify-between text-[11.5px] text-[#f0d9a0]">
                <span>{{ store.updateProgress.message }}</span>
                <span v-if="store.updateProgress.stage === 'downloading'" class="font-tech font-bold">
                  {{ store.updateProgress.percent }}%
                </span>
              </div>
              <div class="h-1.5 w-full overflow-hidden border border-[#9a7b42]/25 bg-[#221e19]">
                <div
                  class="h-full transition-all duration-200"
                  :class="
                    store.updateProgress.stage === 'error'
                      ? 'bg-[#d9778a]'
                      : 'bg-gradient-to-r from-[#d8b46a] to-[#f0d9a0]'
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
            class="flex items-center justify-between gap-3 border-t border-[#9a7b42]/30 bg-[#0e0c0a] px-6 py-3.5"
          >
            <span class="text-[11px] text-[#a99e8e]">
              {{ hasUpdate ? "保留战绩库、OCR 模型与全部布局配置" : "支持应用内静默更新与 SHA-256 校验" }}
            </span>
            <div class="flex items-center gap-2">
              <template v-if="hasUpdate && store.updateInfo">
                <button
                  type="button"
                  class="chamfer-sm cursor-pointer whitespace-nowrap border border-[#9a7b42]/40 bg-[#191613] px-3.5 py-1.5 text-[12.5px] font-semibold text-[#a99e8e] transition-colors hover:border-[#d8b46a]/60 hover:bg-[#241d13] hover:text-[#f5efe6] disabled:opacity-40"
                  :disabled="store.updateInstalling"
                  @click="close"
                >
                  稍后再说
                </button>
                <button
                  type="button"
                  class="gilded-frame-gold chamfer-sm inline-flex cursor-pointer whitespace-nowrap transition-opacity hover:opacity-95 disabled:cursor-not-allowed disabled:opacity-50"
                  :disabled="store.updateInstalling || !store.updateInfo.expectedSha256"
                  @click="store.installUpdate"
                >
                  <span
                    class="cta-gold-surface chamfer-sm flex items-center gap-1.5 whitespace-nowrap px-4 py-1.5 text-[12.5px] font-bold text-[#f0d9a0]"
                  >
                    <Download class="h-3.5 w-3.5 text-[#d8b46a]" />
                    {{ store.updateInstalling ? "正在更新…" : "立即更新并重启" }}
                  </span>
                </button>
              </template>

              <template v-else>
                <button
                  v-if="store.inTauri"
                  type="button"
                  class="chamfer-sm inline-flex cursor-pointer items-center gap-1.5 whitespace-nowrap border border-[#9a7b42]/40 bg-[#191613] px-3 py-1.5 text-[12px] font-medium text-[#f5efe6] transition-colors hover:border-[#d8b46a]/65 hover:bg-[#241d13] hover:text-[#f0d9a0] disabled:opacity-50"
                  :disabled="store.updateChecking"
                  @click="store.checkForUpdates(false)"
                >
                  <RefreshCw class="h-3.5 w-3.5 text-[#d8b46a]" :class="store.updateChecking ? 'animate-spin' : ''" />
                  {{ store.updateChecking ? "检查中…" : "检查更新" }}
                </button>
                <button
                  type="button"
                  class="chamfer-sm cursor-pointer whitespace-nowrap border border-[#d8b46a]/55 bg-[#241d13] px-3.5 py-1.5 text-[12.5px] font-semibold text-[#f0d9a0] transition-colors hover:border-[#f0d9a0] hover:bg-[#2a2112]"
                  @click="close"
                >
                  关闭
                </button>
              </template>
            </div>
          </div>
        </div>
      </div>
    </div>
  </Teleport>
</template>
