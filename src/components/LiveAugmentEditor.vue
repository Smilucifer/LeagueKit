<script setup lang="ts">
import { computed, nextTick, onMounted, ref, shallowRef } from "vue";
import { Search, X } from "lucide-vue-next";
import { safeInvoke } from "@/lib/tauri";
import { MAX_AUGMENTS, ownedAugments, pendingAugmentGrants, transmuteCount } from "@/lib/augmentLoadout";
import { indexAugments, isHeldAugment, isTransmuteQuery, searchAugments, searchKey } from "@/lib/augmentSearch";
import { useMatchesStore } from "@/stores/matches";
import type { AugmentCatalogItem, LiveClientSnapshot } from "@/types/ipc";

const emit = defineEmits<{ close: []; saved: []; saving: [value: boolean] }>();
const matches = useMatchesStore();
const revision = ref<number>();
const original = ref<number[]>([]);
const ids = ref<number[]>([]);
const pending = ref<ReturnType<typeof pendingAugmentGrants>>([]);
const grants = ref<{ sourceId: number; id: number }[]>([]);
const ignoredSources = ref<number[]>([]);
const source = ref<number | "other">("other");
const query = ref("");
const input = ref<HTMLInputElement>();
const reading = ref(false);
const saving = ref(false);
const retrying = ref(false);
const error = ref("");
const busy = computed(() => reading.value || saving.value);
const full = computed(() => ids.value.length >= MAX_AUGMENTS);

const pinyin = shallowRef<typeof import("pinyin-pro").pinyin>();
const pinyinFailed = ref(false);
const catalog = computed(() => indexAugments(Object.values(matches.hexData.catalog), pinyin.value));
const loadingCatalog = computed(() => retrying.value || matches.hexLoading);
const key = computed(() => searchKey(query.value));
const choices = computed(() => searchAugments(catalog.value, key.value, ids.value));
const canEnter = computed(() => !!key.value && !full.value && !busy.value && choices.value.length === 1
  && (!!pinyin.value || pinyinFailed.value || !/[a-z]/.test(key.value)));
const changed = computed(() => ignoredSources.value.length > 0 || original.value.length !== ids.value.length
  || ids.value.some(id => !original.value.includes(id)));
const stale = computed(() => ids.value.some(id => !original.value.includes(id)
  && !catalog.value.some(entry => entry.item.id === id)));
const canSave = computed(() => !busy.value && revision.value != null && changed.value
  && catalog.value.length > 0 && !stale.value);

const progress = computed(() => pending.value.map(({ sourceId, remaining }) => {
  const added = grants.value.filter(grant => grant.sourceId === sourceId).map(grant => grant.id);
  const left = remaining == null ? null : remaining - added.length;
  const total = remaining == null ? null : (transmuteCount(sourceId) ?? remaining);
  return { sourceId, added, left, total, ignored: ignoredSources.value.includes(sourceId) };
}));
const remainingSources = computed(() => progress.value.filter(row => !row.ignored && row.left !== 0));

const sourceNames: Record<number, string> = { 1237: "质变：黄金阶", 1238: "质变：棱彩阶", 1243: "质变：混沌" };
const name = (id: number) => sourceNames[id] || matches.augmentMeta(id)?.name?.trim() || `强化 #${id}`;
const levels: Record<string, string> = { Prismatic: "棱彩", Gold: "黄金", Silver: "白银" };
function level(item: AugmentCatalogItem) {
  return item.levelZh?.trim() || levels[item.level?.replace(/^k/, "")] || "";
}

function focusSearch() {
  void nextTick(() => input.value?.focus());
}

function selectNextSource() {
  source.value = remainingSources.value[0]?.sourceId ?? "other";
}

function add(id: number) {
  if (busy.value || full.value || !choices.value.some(item => item.id === id)) return;
  ids.value.push(id);
  // Re-adding an original ID is an undo, never a new transmute result.
  if (source.value !== "other" && !original.value.includes(id)) {
    grants.value.push({ sourceId: source.value, id });
    if (!remainingSources.value.some(row => row.sourceId === source.value)) selectNextSource();
  }
  query.value = "";
  focusSearch();
}

function onEnter(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229 || event.repeat || !canEnter.value) return;
  add(choices.value[0].id);
}

function remove(id: number) {
  if (busy.value) return;
  ids.value = ids.value.filter(item => item !== id);
  if (grants.value.some(grant => grant.id === id)) {
    grants.value = grants.value.filter(grant => grant.id !== id);
    selectNextSource();
  }
  focusSearch();
}

function toggleIgnore(sourceId: number) {
  if (busy.value) return;
  ignoredSources.value = ignoredSources.value.includes(sourceId)
    ? ignoredSources.value.filter(id => id !== sourceId)
    : [...ignoredSources.value, sourceId];
  selectNextSource();
  focusSearch();
}

// Main does not subscribe to the game HUD's high-frequency client updates.
async function read() {
  if (busy.value) return;
  reading.value = true;
  error.value = "";
  revision.value = undefined;
  try {
    const snap = await safeInvoke<LiveClientSnapshot>("get_live_client_snapshot");
    if (!snap?.connected || snap.augmentRevision == null) {
      error.value = "尚未连接到对局，请进入游戏后重试。";
      return;
    }
    if (snap.canCorrectAugments === false) {
      error.value = "当前对局不支持校正强化。";
      return;
    }
    original.value = ownedAugments(snap.pickedAugments.filter(id => isHeldAugment(id, matches.augmentMeta(id))));
    ids.value = [...original.value];
    pending.value = pendingAugmentGrants(snap);
    grants.value = [];
    ignoredSources.value = [];
    selectNextSource();
    revision.value = snap.augmentRevision;
    query.value = "";
  } catch {
    error.value = "读取本局强化失败，请重试。";
  } finally {
    reading.value = false;
    focusSearch();
  }
}

async function retryCatalog() {
  if (busy.value || loadingCatalog.value) return;
  retrying.value = true;
  try {
    await matches.ensureHexData(true);
  } finally {
    retrying.value = false;
    focusSearch();
  }
}

onMounted(read);
onMounted(async () => {
  try {
    pinyin.value = (await import("pinyin-pro")).pinyin;
  } catch {
    pinyinFailed.value = true;
  }
});

async function save() {
  if (!canSave.value) return;
  saving.value = true;
  emit("saving", true);
  error.value = "";
  try {
    await safeInvoke("correct_live_augments", {
      revision: revision.value, ids: [...ids.value],
      grants: grants.value.map(grant => ({ ...grant })), ignoredSources: [...ignoredSources.value],
    });
    emit("saved");
    emit("close");
  } catch (e) {
    error.value = typeof e === "string" ? e : "保存失败，请重新读取本局强化。";
  } finally {
    saving.value = false;
    emit("saving", false);
  }
}
</script>

<template>
  <section aria-label="本局强化" class="chamfer-md border border-[#9a7b42]/45 bg-[#13110f] px-4 py-3 text-[13px] text-[#f5efe6]">
    <div class="flex flex-wrap items-center gap-2">
      <strong class="text-[#f5d393]">已持有 {{ ids.length }}/{{ MAX_AUGMENTS }}</strong>
      <button v-for="id in ids" :key="id" type="button" :disabled="busy" :aria-label="'移除' + name(id)"
        class="flex cursor-pointer items-center gap-1 rounded border border-[#c084fc]/50 bg-[#261a34] px-2 py-1 text-[#e9d5ff] hover:border-[#fda4af]"
        @click="remove(id)">
        {{ name(id) }} <X class="size-3" />
      </button>
      <div class="ml-auto flex items-center gap-3">
        <button type="button" :disabled="saving" class="cursor-pointer text-[#c2b7a7] hover:text-white disabled:opacity-50"
          @click="emit('close')">取消</button>
        <button type="button" :disabled="!canSave"
          class="chamfer-sm cursor-pointer bg-[#e9c27d] px-3 py-1 font-bold text-[#191613] hover:bg-[#f5d393] disabled:opacity-50"
          @click="save">{{ saving ? "保存中…" : "保存强化" }}</button>
      </div>
    </div>
    <div v-if="error" role="alert" class="mt-2 text-[#fda4af]">
      {{ error }} <button type="button" :disabled="busy" class="cursor-pointer underline" @click="read">重新读取</button>
    </div>
    <p v-if="reading" role="status" class="mt-2 text-[#c2b7a7]">正在读取本局强化…</p>
    <template v-else-if="revision != null">
      <div v-if="progress.length" class="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1.5 text-[12px]">
        <label v-if="remainingSources.length" class="flex items-center gap-1 text-[#c2b7a7]">
          补录来源
          <select v-model="source" aria-label="补录来源" :disabled="busy"
            class="max-w-52 rounded border border-[#9a7b42]/50 bg-[#211d18] px-1 py-1 text-[#f5efe6]">
            <option v-for="row in remainingSources" :key="row.sourceId" :value="row.sourceId">
              {{ name(row.sourceId) }}
            </option>
            <option value="other">其他 / 地图奖励</option>
          </select>
        </label>
        <div v-for="row in progress" :key="row.sourceId" class="flex flex-wrap items-center gap-1.5">
          <strong class="text-[#e9d5ff]">{{ name(row.sourceId) }}</strong>
          <span v-if="row.added.length" class="text-[#c2b7a7]">→ {{ row.added.map(name).join("、") }}</span>
          <span v-if="row.ignored" class="text-[#c2b7a7]">{{ row.total == null ? "已标记完成" : "已忽略剩余" }}</span>
          <span v-else-if="row.left == null" class="text-[#f5d393]">结果待补，补完后请标记完成</span>
          <span v-else-if="row.left === 0" class="text-[#52e0a8]">已补齐</span>
          <span v-else-if="row.total != null" class="text-[#f5d393]">
            已补 {{ row.total - row.left }}/{{ row.total }} · 待补 {{ row.left }} 个
          </span>
          <button v-if="row.left !== 0" type="button" :disabled="busy"
            :aria-label="(row.ignored ? '撤销忽略' : row.total == null ? '标记完成' : '忽略') + name(row.sourceId)"
            class="cursor-pointer text-[#c2b7a7] underline underline-offset-2 hover:text-white"
            @click="toggleIgnore(row.sourceId)">
            {{ row.ignored ? "撤销" : row.total == null ? "标记完成" : "忽略剩余" }}
          </button>
        </div>
      </div>
      <p class="my-2 text-[12px] text-[#c2b7a7]">
        只补录实际获得的强化。<span v-if="remainingSources.length">未补齐的结果可稍后继续补录。</span>保存后更新本局推荐，赛后战绩以客户端为准。
      </p>
      <label class="mb-2 flex items-center gap-2 rounded border border-[#9a7b42]/40 bg-[#0e0d0b] px-2 py-1.5 focus-within:border-[#e9c27d]">
        <Search class="size-3.5 text-[#a99e8e]" />
        <input ref="input" v-model="query" type="search" aria-label="搜索强化" :disabled="busy"
          placeholder="搜索名称、编号、拼音、首字母或别名" autocomplete="off"
          class="min-w-0 flex-1 bg-transparent outline-none" @keydown.enter="onEnter" />
        <span v-if="canEnter" class="text-[12px] text-[#f5d393]">回车添加</span>
      </label>
      <div role="status" class="text-[12px] text-[#c2b7a7]">
        <p v-if="!catalog.length && loadingCatalog">正在读取强化目录…</p>
        <p v-else-if="!catalog.length || stale" class="text-[#fda4af]">
          {{ stale && catalog.length ? "目录已更新，请移除失效的强化或重试。" : "强化目录暂不可用，请重试。" }}
          <button type="button" :disabled="busy || loadingCatalog" class="ml-1 cursor-pointer underline"
            @click="retryCatalog">重试目录</button>
        </p>
        <p v-else-if="isTransmuteQuery(key)">质变是来源，请搜索实际获得的强化。</p>
        <p v-else-if="full">已选满 {{ MAX_AUGMENTS }} 个强化，可先移除再添加。</p>
        <p v-else-if="!choices.length">{{ key ? "没有匹配的可添加强化，请换个关键词。" : "目录中的强化均已持有。" }}</p>
        <p v-if="pinyinFailed">拼音搜索暂不可用，请用名称或编号搜索。</p>
      </div>
      <div class="grid max-h-40 grid-cols-[repeat(auto-fill,minmax(178px,1fr))] gap-1 overflow-y-auto">
        <button v-for="item in choices" :key="item.id" type="button" :aria-label="'添加' + item.name"
          :disabled="busy || full" :title="item.name + ' · ' + level(item) + ' #' + item.id"
          class="flex cursor-pointer items-center gap-2 rounded bg-[#211d18] px-2 py-1.5 text-left hover:bg-[#3b2f20] disabled:cursor-not-allowed disabled:opacity-45"
          @click="add(item.id)">
          <img v-if="item.smallIconUrl || item.iconUrl" :src="item.smallIconUrl || item.iconUrl"
            alt="" loading="lazy" decoding="async" class="size-5 shrink-0 rounded"
            @error="($event.target as HTMLImageElement).hidden = true" />
          <span class="truncate">{{ item.name }}</span>
          <span class="ml-auto shrink-0 text-[11px]"
            :class="item.level === 'kPrismatic' ? 'text-[#e9d5ff]' : item.level === 'kGold' ? 'text-[#f5d393]' : 'text-[#c2b7a7]'">
            {{ level(item) }}
          </span>
        </button>
      </div>
    </template>
  </section>
</template>
