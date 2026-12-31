const test = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { setImmediate: tick } = require("node:timers/promises");
const ts = require("typescript");
const vue = require("vue");
const { parse, compileScript } = require("vue/compiler-sfc");
const { createPinia, disposePinia, setActivePinia } = require("pinia");

global.document = { getElementById: () => null };

// Run the real stores and Vue setup functions in Node, replacing the desktop IPC boundary.
const compiled = new Map();
function compile(path) {
  if (!compiled.has(path)) {
    let source = readFileSync(path, "utf8");
    if (path.endsWith(".vue")) {
      const { descriptor } = parse(source, { filename: path });
      source = compileScript(descriptor, { id: path }).content;
    }
    const { outputText } = ts.transpileModule(source, {
      compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS },
    });
    compiled.set(path, new Function("exports", "require", outputText));
  }
  return compiled.get(path);
}

function fixture(t, commands = {}, onListen = () => {}) {
  const pinia = createPinia();
  setActivePinia(pinia);
  const scope = vue.effectScope();
  t.after(() => {
    scope.stop();
    disposePinia(pinia);
  });
  const listeners = new Map();
  const mounted = [], beforeUnmount = [];
  const ipc = {
    isTauriRuntime: () => true,
    safeInvoke: async (name, args) => commands[name]?.(args) ?? null,
    safeListen: async (name, handler) => {
      await onListen(name);
      if (!listeners.has(name)) listeners.set(name, new Set());
      listeners.get(name).add(handler);
      return () => listeners.get(name).delete(handler);
    },
  };
  const modules = new Map([
    ["@/lib/tauri", ipc],
    ["@/styles/annualReport.css", {}],
    ["@/styles/annualReport.css?raw", { default: "" }],
    ["vue", { ...vue, onMounted: fn => mounted.push(fn), onBeforeUnmount: fn => beforeUnmount.push(fn), onUnmounted: vue.onScopeDispose }],
    ["../../package.json", { default: require("../package.json") }],
    ["@/data/changelog.json", { default: require("../src/data/changelog.json") }],
  ]);
  function load(id) {
    if (modules.has(id)) return modules.get(id);
    if (!id.startsWith("@/")) return require(id);
    const exports = {};
    modules.set(id, exports);
    compile("src/" + id.slice(2) + (id.endsWith(".vue") ? "" : ".ts"))(exports, load);
    return exports;
  }
  return {
    load,
    run: (fn) => scope.run(fn),
    setup: (id, props = {}) => scope.run(() => load(id).default.setup(props, { expose() {} })),
    mount: () => Promise.all(mounted.map(fn => fn())),
    unmount: () => beforeUnmount.forEach(fn => fn()),
    emit(name, payload) {
      for (const handler of listeners.get(name) ?? []) handler(payload);
    },
    listeners,
  };
}

const player = { puuid: "A", gameName: "Anna", tagLine: "1", summonerLevel: 30, profileIconId: 1 };
const overview = (gameId) => ({ matches: [{ gameId }], totalStoredInQueue: 1 });
const autoSynced = { puuid: "A", queueFilter: "kiwi", syncedNewMatches: 1, channelUsed: "sgp" };
const hex = (id) => ({ fetchedAtMs: id, catalog: {}, augments: [{ id }], heroes: [], highEloHeroes: [] });

test("partial hex data cannot block matches or trigger another network request", async (t) => {
  const pending = Promise.withResolvers();
  let loads = 0, reads = 0, syncs = 0;
  const { load, emit } = fixture(t, {
    get_hex_data() {
      loads++;
      emit("hexdata:ready", 1);
      return pending.promise;
    },
    read_hex_data_snapshot() { return hex(++reads); },
    sync_player_matches() { return overview(++syncs); },
  });
  const store = load("@/stores/matches").useMatchesStore();
  const syncing = store.syncPlayer("A", "kiwi", false);
  await tick();
  assert.equal(syncs, 1);
  emit("hexdata:ready", 1);
  emit("hexdata:ready", 2);
  emit("hexdata:ready", 1);
  pending.resolve(hex(1));
  await syncing;
  await tick();
  assert.deepEqual({ loads, reads }, { loads: 1, reads: 2 });
  assert.equal(store.hexData.augments[0].id, 2);
  assert.equal(store.hexLoading, false);
});

for (const deep of [false, true]) {
  test("auto-sync and ranks events during " + (deep ? "collection" : "sync") + " cause one cache read", async (t) => {
    const pending = Promise.withResolvers();
    const calls = [];
    const { load, emit } = fixture(t, {
      sync_player_matches(args) {
        calls.push(args);
        if (args.cacheOnly) return overview(2);
        if (!deep || args.startIndex) return pending.promise;
        return overview(1);
      },
    });
    const store = load("@/stores/matches").useMatchesStore();
    await store.ensureAutoSyncListener();
    store.ensureSelfTab(player);
    await tick();
    if (deep) void store.collectMoreMatches(2);
    emit("matches:auto-synced", autoSynced);
    emit("matches:auto-synced", autoSynced);
    emit("matches:ranks-ready", { puuid: "A" });
    pending.resolve(overview(1));
    await tick();
    assert.equal(store.currentOverview.matches[0].gameId, 2);
    assert.equal(calls.filter((c) => c.cacheOnly).length, 1);
    assert.equal(calls.at(-1).channelHint, "sgp");
    assert.equal(calls.at(-1).displayLimit, deep ? 280 : 200);
  });
}

test("rank hydration re-reads every open queue of that player only", async (t) => {
  const calls = [];
  const { load, emit } = fixture(t, {
    sync_player_matches(args) { calls.push(args); return overview(1); },
  });
  const store = load("@/stores/matches").useMatchesStore();
  await store.ensureAutoSyncListener();
  store.ensureSelfTab(player);
  store.setQueueFilter("ranked");
  store.openPlayerTab({ ...player, puuid: "B" });
  await tick();
  calls.length = 0;
  emit("matches:ranks-ready", { puuid: "A" });
  await tick();
  assert.deepEqual(calls.map((c) => [c.puuid, c.queueFilter, c.cacheOnly]).sort(), [
    ["A", "kiwi", true], ["A", "ranked", true],
  ]);
});

for (const syncedNewMatches of [0, 1]) {
  test(`verified KIWI sync updates shared statistics across open queues (${syncedNewMatches} new)`, async (t) => {
    const reads = [];
    const { load, emit } = fixture(t, {
      sync_player_matches({ puuid, queueFilter, cacheOnly, channelHint }) {
        if (cacheOnly) reads.push([queueFilter, channelHint]);
        return {
          ...overview(1), puuid, queueFilter, channelUsed: channelHint ?? "lcu-fallback",
          haidouMmr: { validKiwiGames: cacheOnly ? 10 : 9 },
        };
      },
    });
    const store = load("@/stores/matches").useMatchesStore();
    await store.ensureAutoSyncListener();
    store.ensureSelfTab(player);
    store.setQueueFilter("ranked");
    store.setQueueFilter("aram");
    await tick();
    emit("matches:auto-synced", { ...autoSynced, syncedNewMatches });
    await tick();
    assert.deepEqual(reads.sort(), [
      ["aram", "lcu-fallback"], ["kiwi", "sgp"], ["ranked", "lcu-fallback"],
    ]);
    for (const queue of ["aram", "ranked", "kiwi"]) {
      store.setQueueFilter(queue);
      assert.equal(store.currentOverview.haidouMmr.validKiwiGames, 10);
    }
  });
}

test("cache-only updates keep the same player's rank and skip all ancillary IPC", async (t) => {
  let catalogCalls = 0;
  const { load, emit } = fixture(t, {
    get_hex_data() { catalogCalls++; },
    get_ddragon_meta() { catalogCalls++; },
    sync_player_matches: ({ puuid, cacheOnly }) => ({
      ...overview(cacheOnly ? 2 : 1), puuid,
      rankedSummary: cacheOnly ? null : { solo: { lp: 70 } },
    }),
  });
  const store = load("@/stores/matches").useMatchesStore();
  await store.ensureAutoSyncListener();
  store.ensureSelfTab(player);
  await tick();
  catalogCalls = 0;
  emit("matches:auto-synced", autoSynced);
  await tick();
  assert.equal(store.currentOverview.matches[0].gameId, 2);
  assert.equal(store.currentOverview.rankedSummary?.solo.lp, 70);
  assert.equal(catalogCalls, 0);
});

test("a burst of rank notifications preserves source information and reads once", async (t) => {
  let reads = 0;
  const { load, emit } = fixture(t, {
    sync_player_matches({ puuid, cacheOnly, channelHint }) {
      if (cacheOnly) reads++;
      return { ...overview(1), puuid, channelUsed: cacheOnly ? channelHint : "lcu-fallback",
        channelNotice: cacheOnly ? null : "limited history" };
    },
  });
  const store = load("@/stores/matches").useMatchesStore();
  await store.ensureAutoSyncListener();
  store.ensureSelfTab(player);
  await tick();
  emit("matches:ranks-ready", { puuid: "A" });
  emit("matches:ranks-ready", { puuid: "A" });
  await tick();
  assert.equal(reads, 1);
  assert.equal(store.currentOverview.channelUsed, "lcu-fallback");
  assert.equal(store.currentOverview.channelNotice, "limited history");
});

test("closing a tab discards pending notifications and stale results on reopen", async (t) => {
  const first = Promise.withResolvers();
  let calls = 0;
  const { load, emit } = fixture(t, {
    sync_player_matches() { return ++calls === 1 ? first.promise : overview(calls); },
  });
  const store = load("@/stores/matches").useMatchesStore();
  await store.ensureAutoSyncListener();
  store.openPlayerTab(player);
  await tick();
  emit("matches:auto-synced", autoSynced);
  store.closePlayerTab("A");
  store.openPlayerTab(player);
  first.resolve(overview(1));
  await tick();
  assert.equal(calls, 2);
  assert.equal(store.currentOverview.matches[0].gameId, 2);
});

test("timeline, loading and failure are independent for equal numbers on two platforms", async (t) => {
  const first = Promise.withResolvers();
  const { load } = fixture(t, {
    get_match_timeline: (args) => args.platformMatchId === "HN1_123" ? first.promise : args,
  });
  const store = load("@/stores/matches").useMatchesStore();
  const a = store.loadMatchTimeline(123, "HN1_123");
  await store.loadMatchTimeline(123, "HN10_123");
  await store.loadMatchTimeline(123);
  assert.equal(store.timelineLoading.HN1_123, true);
  assert.equal(store.timelines.HN10_123.platformMatchId, "HN10_123");
  assert.equal(store.timelines[123].gameId, 123);
  first.reject(new Error("unavailable"));
  await a;
  assert.equal(store.timelineErrors.HN1_123, "unavailable");
  assert.equal(store.timelineErrors.HN10_123, null);
});

test("detail panel reacts to platform changes without a numeric game id change", async (t) => {
  const { load, setup } = fixture(t, { get_match_timeline: (args) => args });
  const store = load("@/stores/matches").useMatchesStore();
  const props = vue.reactive({ activePuuid: "A", match: { gameId: 1, platformMatchId: "HN1_1" } });
  store.setDetailSubTab("A", "timeline");
  const panel = setup("@/components/MatchDetailPanel.vue", props);
  await tick();
  assert.equal(panel.timeline.value.platformMatchId, "HN1_1");
  props.match.platformMatchId = "HN10_1";
  await tick();
  assert.equal(panel.timeline.value.platformMatchId, "HN10_1");
});

test("legacy matches without platforms use creation time for expansion and timeline identity", async (t) => {
  const calls = [];
  const { setup, load } = fixture(t, {
    get_match_timeline(args) {
      calls.push(args);
      return { gameId: args.gameId, source: "lcu", frames: [{ timestampMs: calls.length }] };
    },
  });
  const { matchKey, useMatchesStore } = load("@/stores/matches");
  const store = useMatchesStore();
  store.ensureSelfTab(player);
  const props = vue.reactive({
    activePuuid: "A", match: { gameId: 77, platformMatchId: "", gameCreationMs: 1000 },
  });
  store.setExpandedGame(matchKey(props.match));
  assert.equal(store.currentUiState.expandedGameId, "unknown:77:1000");
  store.setDetailSubTab("A", "timeline");
  const panel = setup("@/components/MatchDetailPanel.vue", props);
  await tick();
  assert.equal(panel.timeline.value.frames[0].timestampMs, 1);
  props.match.gameCreationMs = 2000;
  await tick();
  assert.notEqual(store.currentUiState.expandedGameId, matchKey(props.match));
  assert.equal(panel.timeline.value.frames[0].timestampMs, 2);
  assert.deepEqual(calls, [1000, 2000].map(gameCreationMs => ({
    gameId: 77, platformMatchId: null, gameCreationMs,
  })));
});

test("overlapping layout edits are serialized and cannot revert a debounced opacity edit", async (t) => {
  const writes = [];
  const { setup, load } = fixture(t, {
    save_overlay_layout({ config }) {
      const { promise, resolve } = Promise.withResolvers();
      writes.push({ config, finish: () => resolve(config) });
      return promise;
    },
  });
  const app = load("@/stores/app").useAppStore();
  const settings = setup("@/windows/main/SettingsView.vue");
  const first = settings.setBuildDock("left");
  const second = settings.toggleSurface("players");
  assert.equal(writes.length, 1);
  assert.equal(app.layout.buildDock, "left");
  assert.equal(app.layout.players.enabled, true);
  app.layout.opacity = 0.7;
  writes[0].finish();
  await first;
  assert.equal(app.layout.opacity, 0.7);
  assert.equal(writes[1].config.buildDock, "left");
  assert.equal(writes[1].config.players.enabled, true);
  writes[1].finish();
  await second;
  assert.equal(app.layout.opacity, 0.7);
  const third = app.saveLayout();
  await tick();
  writes[2].finish();
  await third;
  assert.deepEqual(JSON.parse(JSON.stringify(app.layout)), writes[2].config);
  assert.equal(writes[2].config.opacity, 0.7);
});

test("a failed final write rolls back to the last confirmed layout", async (t) => {
  let writes = 0;
  const { load } = fixture(t, {
    save_overlay_layout({ config }) {
      if (++writes === 2) throw new Error("disk full");
      return config;
    },
  });
  const app = load("@/stores/app").useAppStore();
  const first = app.saveLayout({ buildDock: "left" });
  const second = app.saveLayout({ autoDetectAugments: false });
  assert.equal(await first, true);
  assert.equal(await second, false);
  assert.equal(app.layout.buildDock, "left");
  assert.equal(app.layout.autoDetectAugments, true);
  assert.equal(app.saveNoticeKind, "error");
});

const binding = (revision, sideCombo, sideError = 0) => ({
  revision, sideCombo, sideBound: !sideError, sideError,
  ocrCombo: "", ocrBound: false, ocrError: 0, rawInputActive: true,
  selfElevated: false, riotElevated: true,
});

test("late startup queries and older status events cannot undo a main window rebind", async (t) => {
  const startup = Promise.withResolvers();
  const { load, emit } = fixture(t, {
    get_hotkey_status: () => startup.promise,
    save_overlay_layout: ({ config }) => config,
  });
  const app = load("@/stores/app").useAppStore();
  const ready = app.bootstrap();
  await tick();
  await app.saveLayout({ toggleSideHotkey: "F9" });
  emit("hotkeys:status", binding(3, "F9"));
  startup.resolve(binding(1, "F6"));
  await ready;
  assert.equal(app.hotkeyStatus.sideCombo, "F9");
  emit("hotkeys:status", binding(2, "F7"));
  assert.equal(app.hotkeyStatus.sideCombo, "F9");
  assert.equal(app.layout.toggleSideHotkey, "F9");
});

test("a stale unversioned health check returns the newest known binding", async (t) => {
  const health = Promise.withResolvers();
  let status = null;
  const { load, emit } = fixture(t, { get_hotkey_status: () => status });
  const app = load("@/stores/app").useAppStore();
  await app.bootstrap();
  status = health.promise;
  const query = app.refreshHotkeyStatus();
  emit("hotkeys:status", { sideCombo: "F9", sideBound: true });
  health.resolve({ sideCombo: "F6", sideBound: true });
  assert.equal((await query).sideCombo, "F9");
  assert.equal(app.hotkeyStatus.sideCombo, "F9");
});

test("settings and all side windows reuse a failed rebind without repeat permission scans", async (t) => {
  const requests = [];
  const before = binding(1, "F6");
  const conflict = binding(2, "F9", 1409);
  const { load, setup, run, mount, emit } = fixture(t, {
    get_overlay_layout: () => ({
      ...DEFAULT_LAYOUT, players: { ...DEFAULT_LAYOUT.players, enabled: true },
      layoutRevision: 1, hotkeyStatus: before,
    }),
    get_hotkey_status(args) { requests.push(args); return before; },
    save_overlay_layout({ config }) {
      assert.equal("hotkeyStatus" in config, false);
      assert.equal("layoutRevision" in config, false);
      const saved = { ...config, layoutRevision: 2, hotkeyStatus: conflict };
      emit("overlay:layout", saved);
      return saved;
    },
  });
  const { DEFAULT_LAYOUT, useAppStore } = load("@/stores/app");
  const app = useAppStore();
  const settings = setup("@/windows/main/SettingsView.vue");
  const sides = ["players", "draft", "build"].map(surface =>
    run(() => load("@/composables/useOverlayLayout").useOverlayLayout(surface))
  );
  await Promise.all([app.bootstrap(), mount()]);
  assert.deepEqual(sides.map(s => s.sideHotkey.value), ["F6", "F6", "F6"]);
  settings.toggleRecorder("side");
  await settings.onRecorderKeydown("side", {
    key: "F9", code: "F9", preventDefault() {}, stopPropagation() {},
  });
  assert.equal(app.hotkeyStatus.sideError, 1409);
  assert.equal(settings.sideHint.value.tone, "error");
  assert.match(settings.sideHint.value.text, /1409/);
  assert.doesNotMatch(app.saveNotice, /已绑定/);
  assert.deepEqual(sides.map(s => s.sideHotkey.value), ["", "", ""]);
  emit("hotkeys:status", binding(3, "F9"));
  emit("hotkeys:status", conflict);
  emit("overlay:layout", { ...DEFAULT_LAYOUT, layoutRevision: 1, hotkeyStatus: before });
  assert.deepEqual(sides.map(s => s.sideHotkey.value), ["F9", "F9", "F9"]);
  assert.deepEqual(requests, [{ refreshPermissions: true }]);
  await settings.runHealthCheck();
  assert.deepEqual(requests, [{ refreshPermissions: true }, { refreshPermissions: true }]);
  assert.equal(app.hotkeyStatus.sideCombo, "F9");
});

test("a saved combo that the worker has not confirmed cannot claim success", async (t) => {
  const active = binding(1, "F6");
  const { load, setup } = fixture(t, {
    get_hotkey_status: () => active,
    save_overlay_layout: ({ config }) => ({ ...config, hotkeyStatus: active }),
  });
  const app = load("@/stores/app").useAppStore();
  const settings = setup("@/windows/main/SettingsView.vue");
  await app.bootstrap();
  settings.toggleRecorder("side");
  await settings.onRecorderKeydown("side", {
    key: "F9", code: "F9", preventDefault() {}, stopPropagation() {},
  });
  assert.equal(app.hotkeyStatus.sideCombo, "F6");
  assert.equal(settings.sideHint.value.tone, "warn");
  assert.doesNotMatch(app.saveNotice, /已绑定/);
});

test("a timed-out OCR removal keeps the original key and reports the failed save", async (t) => {
  const active = { ...binding(1, "F6"), ocrCombo: "F8", ocrBound: true };
  const { load, setup } = fixture(t, {
    get_overlay_layout: () => ({ ocrHotkey: "F8", hotkeyStatus: active }),
    get_hotkey_status: () => active,
    save_overlay_layout: () => { throw new Error("timeout"); },
  });
  const app = load("@/stores/app").useAppStore();
  const settings = setup("@/windows/main/SettingsView.vue");
  await app.bootstrap();
  settings.toggleRecorder("ocr");
  await settings.onRecorderKeydown("ocr", {
    key: "Backspace", code: "Backspace", preventDefault() {}, stopPropagation() {},
  });
  assert.equal(app.layout.ocrHotkey, "F8");
  assert.equal(app.hotkeyStatus.ocrCombo, "F8");
  assert.equal(settings.ocrHint.value.tone, "error");
  assert.equal(app.saveNoticeKind, "error");
});

test("a later layout save confirming the same hotkey clears the first write error", async (t) => {
  const first = Promise.withResolvers();
  let calls = 0;
  const { load, setup } = fixture(t, {
    get_hotkey_status: () => binding(1, "F6"),
    save_overlay_layout({ config }) {
      if (++calls === 1) return first.promise;
      assert.equal(config.toggleSideHotkey, "F9");
      return { ...config, hotkeyStatus: binding(2, "F9") };
    },
  });
  const app = load("@/stores/app").useAppStore();
  const settings = setup("@/windows/main/SettingsView.vue");
  await app.bootstrap();
  settings.toggleRecorder("side");
  const changing = settings.onRecorderKeydown("side", {
    key: "F9", code: "F9", preventDefault() {}, stopPropagation() {},
  });
  const opacity = app.saveLayout({ opacity: 0.75 });
  first.reject(new Error("timeout"));
  await changing;
  assert.equal(await opacity, true);
  assert.equal(app.hotkeyStatus.sideCombo, "F9");
  assert.notEqual(settings.sideHint.value?.tone, "error");
  assert.equal(app.saveNoticeKind, "success");
});

test("a slow hotkey stays pending until its final binding arrives", async (t) => {
  const { load, setup, emit } = fixture(t, {
    get_hotkey_status: () => binding(1, "F6"),
    save_overlay_layout: ({ config }) => ({
      ...config, hotkeyStatus: { ...binding(2, "F9"), pending: true, sideBound: false },
    }),
  });
  const app = load("@/stores/app").useAppStore();
  const settings = setup("@/windows/main/SettingsView.vue");
  await app.bootstrap();
  settings.toggleRecorder("side");
  await settings.onRecorderKeydown("side", {
    key: "F9", code: "F9", preventDefault() {}, stopPropagation() {},
  });
  assert.match(settings.sideHint.value.text, /待确认|确认中/);
  assert.doesNotMatch(app.saveNotice ?? "", /已保存快捷键|已绑定/);
  emit("hotkeys:status", binding(3, "F9", 1409));
  await tick();
  assert.match(settings.sideHint.value.text, /1409/);
  emit("hotkeys:status", binding(4, "F9"));
  await tick();
  assert.notEqual(settings.sideHint.value?.tone, "error");
});

test("pending hotkeys allow independent saves and recover from a newer expired edit", async (t) => {
  const pending = { ...binding(2, "F9"), pending: true, sideBound: false };
  const { load, setup, emit } = fixture(t, {
    get_hotkey_status: () => binding(1, "F6"),
    save_overlay_layout({ config }) {
      if (config.toggleSideHotkey === "F10") throw Error("queued command expired");
      const hotkeyStatus = config.toggleSideHotkey === "F9" ? pending : binding(5, "F11");
      return { ...config, hotkeyStatus };
    },
  });
  const app = load("@/stores/app").useAppStore();
  const settings = setup("@/windows/main/SettingsView.vue");
  await app.bootstrap();
  const key = async (combo) => {
    settings.toggleRecorder("side");
    await settings.onRecorderKeydown("side", {
      key: combo, code: combo, preventDefault() {}, stopPropagation() {},
    });
  };
  await key("F9");
  assert.equal(await app.saveLayout({ opacity: 0.65 }), true);
  assert.equal(app.hotkeyStatus.pending, true);
  await key("F10");
  assert.equal(app.layout.toggleSideHotkey, "F9");
  assert.equal(app.layout.opacity, 0.65);
  assert.equal(settings.sideHint.value.tone, "error");
  emit("hotkeys:status", binding(3, "F9"));
  assert.equal(app.hotkeyStatus.sideCombo, "F9");
  assert.equal(app.hotkeyStatus.sideBound, true);
  await key("F11");
  emit("hotkeys:status", binding(3, "F9"));
  assert.equal(app.layout.toggleSideHotkey, "F11");
  assert.equal(app.hotkeyStatus.sideCombo, "F11");
  assert.equal(settings.sideHint.value.tone, "ok");
});

test("permission scans follow client and game transitions, coalescing event bursts", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let scans = 0;
  const { load, emit } = fixture(t, {
    get_hotkey_status: ({ refreshPermissions }) => {
      assert.equal(refreshPermissions, true);
      return { ...binding(++scans, "F6"), riotElevated: scans >= 2 };
    },
    get_connection_snapshot: () => ({ connected: false, phase: "Disconnected", updatedAtMs: 1 }),
  });
  const app = load("@/stores/app").useAppStore();
  await app.bootstrap();
  t.mock.timers.tick(1000);
  assert.equal(scans, 1);
  emit("lcu:state", { connected: true, port: 1234, phase: "Lobby", updatedAtMs: 2 });
  emit("lcu:state", { connected: true, port: 1234, phase: "ChampSelect", updatedAtMs: 3 });
  t.mock.timers.tick(1000);
  await tick();
  assert.equal(scans, 2);
  assert.equal(app.hotkeyStatus.riotElevated, true);
  emit("lcu:state", { connected: true, port: 1234, phase: "InProgress", updatedAtMs: 4 });
  emit("overlay:state", { gameWindowFound: true });
  t.mock.timers.tick(1000);
  await tick();
  assert.equal(scans, 3);
  emit("lcu:state", { connected: true, port: 1234, phase: "InProgress", updatedAtMs: 5 });
  emit("overlay:state", { gameWindowFound: true });
  t.mock.timers.tick(1000);
  assert.equal(scans, 3);
  emit("lcu:state", { connected: false, phase: "Disconnected", updatedAtMs: 6 });
  emit("overlay:state", { gameWindowFound: false });
  t.mock.timers.tick(1000);
  await tick();
  assert.equal(scans, 4);
});

test("an initially connected client needs only one startup permission scan", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let scans = 0;
  const { load } = fixture(t, {
    get_hotkey_status: () => binding(++scans, "F6"),
    get_connection_snapshot: () => ({
      connected: true, port: 1234, phase: "Lobby", updatedAtMs: 1,
    }),
  });
  await load("@/stores/app").useAppStore().bootstrap();
  t.mock.timers.tick(1000);
  await tick();
  assert.equal(scans, 1);
});

test("an in-flight health check coalesces process changes into one fresh scan", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const check = Promise.withResolvers();
  let scans = 0;
  const { load, emit } = fixture(t, {
    get_hotkey_status: () => ++scans === 2 ? check.promise : binding(scans, "F6"),
  });
  const app = load("@/stores/app").useAppStore();
  await app.bootstrap();
  const health = app.refreshHotkeyStatus();
  emit("lcu:state", { connected: true, phase: "InProgress", updatedAtMs: 100 });
  emit("overlay:state", { gameWindowFound: true });
  t.mock.timers.tick(1000);
  assert.equal(scans, 2);
  check.resolve(binding(2, "F6"));
  await health;
  t.mock.timers.tick(1000);
  await tick();
  assert.equal(scans, 3);
});

test("recording releases Alt+F4 to the system without saving it", async (t) => {
  const { setup } = fixture(t);
  const settings = setup("@/windows/main/SettingsView.vue");
  for (const target of ["side", "ocr"]) {
    settings.toggleRecorder(target);
    settings.onRecorderKeydown(target, {
      key: "F4", code: "F4", altKey: true,
      preventDefault() { assert.fail("intercepted Alt+F4"); },
      stopPropagation() { assert.fail("stopped Alt+F4"); },
    });
    assert.equal(settings.recordingTarget.value, null);
  }
});

test("personal audit follows the signed-in account, ignoring selected match tabs and stale replies", async (t) => {
  const requests = [];
  const { load, setup } = fixture(t, {
    get_personal_augment_audit({ puuid }) {
      const { promise, resolve } = Promise.withResolvers();
      requests.push({ puuid, finish: () => resolve({ puuid, topBest: [], topTraps: [] }) });
      return promise;
    },
  });
  const app = load("@/stores/app").useAppStore();
  app.connection.connected = true;
  app.connection.summoner = player;
  load("@/stores/matches").useMatchesStore().activePuuid = "friend";
  const view = setup("@/windows/main/HexDataView.vue");
  view.subMode.value = "personal";
  await tick();
  assert.equal(requests[0].puuid, "A");
  requests[0].finish();
  await tick();
  assert.equal(view.personalAudit.value.puuid, "A");
  app.connection.summoner = { ...player, puuid: "C" };
  assert.equal(view.personalAudit.value, null);
  app.connection.summoner = { ...player, puuid: "D" };
  requests[2].finish();
  await tick();
  requests[1].finish();
  await tick();
  assert.equal(view.personalAudit.value.puuid, "D");
  void view.loadPersonalAudit();
  app.connection.summoner = null;
  requests[3].finish();
  await tick();
  assert.equal(view.personalAudit.value, null);
  assert.equal(view.personalLoading.value, false);
  assert.deepEqual(requests.map((r) => r.puuid), ["A", "C", "D", "D"]);
});

const draft = (localChampionId, updatedAtMs) => ({
  phase: "ChampSelect", localPuuid: "A", queueId: 2400, localChampionId, updatedAtMs,
});

test("late selection, older build and out-of-game events cannot replace the active build", async (t) => {
  const { load, emit } = fixture(t);
  const live = load("@/stores/live").useLiveStore();
  await live.bootstrap("overlay-draft");
  emit("live:snapshot", draft(1, 1));
  emit("live:snapshot", draft(2, 2));
  emit("live:hero-build", { championId: 2, fetchedAtMs: 8 });
  emit("live:hero-build", { championId: 1, fetchedAtMs: 9 });
  assert.equal(live.heroBuild.championId, 2);
  emit("live:hero-build", { championId: 2, fetchedAtMs: 6 });
  emit("live:snapshot", draft(1, 1));
  assert.equal(live.heroBuild.fetchedAtMs, 8);
  emit("live:snapshot", { phase: "None", localChampionId: 0, updatedAtMs: 3 });
  emit("live:hero-build", { championId: 2, fetchedAtMs: 10 });
  assert.equal(live.heroBuild, null);
});

test("a bootstrap build reply from a previous match is ignored even for the same champion", async (t) => {
  const pending = Promise.withResolvers();
  const { load, emit } = fixture(t, {
    get_live_game_snapshot: () => draft(1, 1),
    get_hero_build_detail: () => pending.promise,
  });
  const live = load("@/stores/live").useLiveStore();
  await live.bootstrap("overlay-draft");
  emit("live:snapshot", { phase: "None", localChampionId: 0, updatedAtMs: 2 });
  emit("live:snapshot", draft(1, 3));
  pending.resolve({ championId: 1, fetchedAtMs: 2 });
  await tick();
  assert.equal(live.heroBuild, null);
});

test("a late poll or F6 replay cannot roll back a manual augmentation or a reset", async (t) => {
  const { load, emit } = fixture(t);
  const live = load("@/stores/live").useLiveStore();
  await live.bootstrap("overlay-build");
  const old = { connected: true, updatedAtMs: 1000, activeChampionId: 1,
    pickedAugments: [1,2,3,4], pendingTransmutes: [1243], augmentRevision: 7 };
  const edited = { ...old, pickedAugments: [1,2,3,4,5,6], pendingTransmutes: [], augmentRevision: 8 };
  emit("live:client", edited);
  emit("live:client", old);
  assert.equal(live.client.pickedAugments.length, 6);
  emit("live:client", { ...edited, liveSequence: 20 });
  emit("live:client", { ...old, liveSequence: 19, updatedAtMs: 1010 });
  assert.equal(live.client.augmentRevision, 8);
  emit("live:client", { connected: false, updatedAtMs: 0, liveSequence: 21 });
  emit("live:client", { ...edited, liveSequence: 20 });
  assert.equal(live.client.connected, false);
  emit("live:client", { ...old, liveSequence: 22, updatedAtMs: 900 });
  emit("live:client", { connected: false, updatedAtMs: 0, liveSequence: 21 });
  assert.equal(live.client.connected, true);
});

test("main receives a small ordered correction status even when queue metadata is missing", async (t) => {
  const pending = Promise.withResolvers();
  const { load, emit, listeners } = fixture(t, { get_live_augment_status: () => pending.promise });
  const live = load("@/stores/live").useLiveStore();
  const init = live.bootstrap("main");
  await tick();
  const status = { liveSequence: 8, canCorrectAugments: true, pendingAugmentCount: 2, hasPending: true };
  emit("live:augment-status", status);
  pending.resolve({ ...status, liveSequence: 7, canCorrectAugments: false });
  await init;
  assert.equal(live.augmentStatus.pendingAugmentCount, 2);
  assert.equal(live.augmentStatus.canCorrectAugments, true);
  assert.equal(listeners.has("live:client"), false);
  emit("live:augment-status", { liveSequence: 9, canCorrectAugments: false, hasPending: false });
  emit("live:augment-status", status);
  assert.equal(live.augmentStatus.canCorrectAugments, false);
});

test("the live game client can correct the roster champion even when its build was already cached", async (t) => {
  const { load, emit } = fixture(t, {
    get_live_game_snapshot: () => ({ ...draft(1, 1), phase: "InProgress" }),
    get_hero_build_detail: ({ championId }) => ({ championId, fetchedAtMs: 1 }),
  });
  const live = load("@/stores/live").useLiveStore();
  await live.bootstrap("overlay-build");
  await tick();
  assert.equal(live.heroBuild.championId, 1);
  emit("live:client", { connected: true, activeChampionId: 3, updatedAtMs: 3 });
  await tick();
  assert.equal(live.heroBuild?.championId, 3);
});

test("a client clear invalidates a pending bootstrap snapshot", async (t) => {
  const pending = Promise.withResolvers();
  const { load, emit } = fixture(t, {
    get_live_client_snapshot: () => pending.promise,
  });
  const live = load("@/stores/live").useLiveStore();
  const boot = live.bootstrap("overlay-death");
  await tick();
  emit("live:client", { connected: false, activeChampionId: 0, updatedAtMs: 0 });
  pending.resolve({ connected: true, activeChampionId: 3, updatedAtMs: 5 });
  await boot;
  assert.equal(live.client.connected, false);
});

test("concurrent bootstrap applies OCR immediately, retrying only failed patch notes", async (t) => {
  t.mock.method(console, "warn", () => {});
  const patch = Promise.withResolvers();
  let notes = 0, ocr = 0;
  const { load, listeners } = fixture(t, {
    get_patch_notes: () => ++notes === 1 ? patch.promise : { patchVersion: "16.1", fetchedAtMs: 1 },
    get_last_ocr_result: () => ({ timestampMs: ++ocr, slots: [] }),
  });
  const live = load("@/stores/live").useLiveStore();
  const first = live.bootstrap("overlay-augments");
  const second = live.bootstrap("overlay-augments");
  await tick();
  const firstTimestamp = live.ocrResult?.timestampMs;
  patch.reject(new Error("network unavailable"));
  await Promise.all([first, second]);
  assert.equal(firstTimestamp, 1);
  await live.bootstrap("overlay-augments");
  assert.equal(live.patchNotes.patchVersion, "16.1");
  assert.deepEqual({ notes, ocr }, { notes: 2, ocr: 1 });
  assert.equal(listeners.get("ocr:augment-result").size, 1);
  live.$dispose();
  for (const set of listeners.values()) assert.equal(set.size, 0);
});

function retryQueue(t) {
  t.mock.method(console, "warn", () => {});
  const timers = new Set();
  t.mock.method(global, "setTimeout", (fn) => { timers.add(fn); return fn; });
  t.mock.method(global, "clearTimeout", (fn) => timers.delete(fn));
  return timers;
}

test("a persistent initialization failure has at most one pending retry", async (t) => {
  const timers = retryQueue(t);
  let attempts = 0;
  const { load } = fixture(t, {
    get_patch_notes() { attempts++; throw new Error("unavailable"); },
  });
  const live = load("@/stores/live").useLiveStore();
  await live.bootstrap("overlay-draft");
  await live.bootstrap("overlay-draft");
  assert.equal(timers.size, 1);
  const [retry] = timers;
  timers.clear();
  retry();
  await tick();
  assert.equal(attempts, 3);
  assert.equal(timers.size, 0);
});

test("a recovered game snapshot initializes the build, retrying transient build errors", async (t) => {
  const timers = retryQueue(t);
  let snapshots = 0, builds = 0;
  const { load } = fixture(t, {
    get_live_game_snapshot() {
      if (++snapshots === 1) throw new Error("snapshot unavailable");
      return draft(2, 1);
    },
    get_hero_build_detail() {
      if (++builds === 1) throw new Error("guide unavailable");
      return { championId: 2, fetchedAtMs: 5 };
    },
  });
  const live = load("@/stores/live").useLiveStore();
  await live.bootstrap("overlay-draft");
  for (let attempt = 0; attempt < 2; attempt++) {
    assert.equal(timers.size, 1);
    const [retry] = timers;
    timers.clear();
    retry();
    await tick();
  }
  assert.equal(live.heroBuild?.championId, 2);
  assert.deepEqual({ snapshots, builds }, { snapshots: 2, builds: 2 });
});

test("a failed live subscription retries without duplicating successful listeners or losing snapshots", async (t) => {
  t.mock.method(console, "warn", () => {});
  let attempts = 0;
  const { load, listeners } = fixture(t, {
    get_live_game_snapshot: () => draft(2, 1),
  }, (name) => {
    if (name === "live:hero-build" && ++attempts === 1) throw new Error("subscription failed");
  });
  const live = load("@/stores/live").useLiveStore();
  await live.bootstrap("overlay-draft");
  assert.equal(live.game.localChampionId, 2);
  await live.bootstrap("overlay-draft");
  assert.equal(attempts, 2);
  assert.equal(listeners.get("live:snapshot").size, 1);
  assert.equal(listeners.get("live:hero-build").size, 1);
});

test("subscriptions that finish after store disposal are released", async (t) => {
  const ready = Promise.withResolvers();
  const { load, listeners } = fixture(t, {}, () => ready.promise);
  const live = load("@/stores/live").useLiveStore();
  const pending = live.bootstrap("overlay-augments");
  live.$dispose();
  ready.resolve();
  await pending;
  for (const set of listeners.values()) assert.equal(set.size, 0);
});

test("manual KIWI backfill updates previously loaded queues without fetching more ranks", async (t) => {
  const calls = [];
  const { load } = fixture(t, {
    sync_player_matches(args) {
      calls.push([args.queueFilter, Boolean(args.cacheOnly)]);
      return { ...overview(1), puuid: "A", syncedNewMatches: args.forceRefresh ? 2 : 0 };
    },
  });
  const store = load("@/stores/matches").useMatchesStore();
  store.ensureSelfTab(player);
  store.setQueueFilter("ranked");
  await tick();
  calls.length = 0;
  await store.syncPlayer("A", "kiwi", true);
  await tick();
  assert.deepEqual(calls, [["kiwi", false], ["ranked", true]]);
});

test("annual rank updates ignore late reads, preserve monthly form and defer during export", async (t) => {
  const pending = Promise.withResolvers();
  const calls = [];
  const { setup } = fixture(t, {
    read_annual_lobby(args) {
      calls.push(args);
      if (calls.length === 1) return pending.promise;
      return { estimatedScore: calls.length === 2 ? 2600 : 2700 };
    },
  });
  const modal = setup("@/components/AnnualReportModal.vue", { ...player, year: 2026 });
  modal.report.value = { mmr: { bestFormMonth: 5, estimatedScore: null } };
  const old = modal.updateLobby();
  await modal.updateLobby();
  pending.resolve({ estimatedScore: 1200 });
  await old;
  assert.deepEqual(modal.report.value.mmr, { bestFormMonth: 5, estimatedScore: 2600 });
  modal.exporting.value = true;
  await modal.updateLobby();
  await modal.updateLobby();
  assert.equal(calls.length, 2);
  modal.exporting.value = false;
  await tick();
  assert.equal(calls.length, 3);
  assert.deepEqual(calls[2], { puuid: "A", year: 2026 });
  assert.equal(modal.report.value.mmr.estimatedScore, 2700);
});

test("shared opponent commits refresh all open players once without rescoring their queues", async (t) => {
  const calls = [];
  const reads = [];
  const { load, emit } = fixture(t, {
    sync_player_matches({ puuid, queueFilter }) {
      calls.push([puuid, queueFilter]);
      return { ...overview(1), puuid, haidouMmr: { estimatedScore: null } };
    },
    read_player_lobby({ puuid }) {
      reads.push(puuid);
      return { estimatedScore: puuid === "A" ? 2600 : 2100 };
    },
  });
  const store = load("@/stores/matches").useMatchesStore();
  await store.ensureAutoSyncListener();
  store.ensureSelfTab(player);
  store.setQueueFilter("ranked");
  store.openPlayerTab({ ...player, puuid: "B" });
  await tick();
  calls.length = 0;
  emit("matches:ranks-ready", { puuid: "B", shared: true });
  emit("matches:ranks-ready", { puuid: "B", shared: true });
  await tick();
  assert.deepEqual(reads.sort(), ["A", "B"]);
  assert.equal(store.currentOverview.haidouMmr.estimatedScore, 2100);
  store.selectPlayerTab("A");
  for (const queue of ["kiwi", "ranked"]) {
    store.setQueueFilter(queue);
    assert.equal(store.currentOverview.haidouMmr.estimatedScore, 2600);
  }
  assert.deepEqual(calls, []);
});

test("a delayed overview cannot overwrite a shared opponent update or a newer queue", async (t) => {
  const old = Promise.withResolvers();
  const { load, emit } = fixture(t, {
    sync_player_matches({ queueFilter }) {
      return queueFilter === "kiwi" ? old.promise
        : { ...overview(1), puuid: "A", haidouMmr: { estimatedScore: 2700 } };
    },
    read_player_lobby() { return { estimatedScore: 2600 }; },
  });
  const store = load("@/stores/matches").useMatchesStore();
  await store.ensureAutoSyncListener();
  store.ensureSelfTab(player);
  emit("matches:ranks-ready", { puuid: "B", shared: true });
  await tick();
  old.resolve({ ...overview(1), puuid: "A", haidouMmr: { estimatedScore: null } });
  await tick();
  assert.equal(store.currentOverview.haidouMmr.estimatedScore, 2600);
  store.setQueueFilter("ranked");
  await tick();
  store.setQueueFilter("kiwi");
  assert.equal(store.currentOverview.haidouMmr.estimatedScore, 2700);
});

test("annual lobby follows other players' shared commits but ignores personal LP events", async (t) => {
  let reads = 0;
  const { setup } = fixture(t, {
    read_annual_lobby() { reads++; return { estimatedScore: 2500 }; },
  });
  const modal = setup("@/components/AnnualReportModal.vue", { ...player, year: 2026 });
  modal.report.value = { mmr: { bestFormMonth: 5 } };
  modal.onRanksReady({ puuid: "B", shared: false });
  await tick();
  assert.equal(reads, 0);
  modal.onRanksReady({ puuid: "B", shared: true });
  await tick();
  assert.deepEqual(modal.report.value.mmr, { bestFormMonth: 5, estimatedScore: 2500 });
});

test("a forced personal rank miss clears the previous LP on every queue", async (t) => {
  const { load, emit } = fixture(t, {
    sync_player_matches: ({ puuid, cacheOnly }) => ({
      ...overview(1), puuid, rankedSummary: cacheOnly ? null : { solo: { lp: 70 } },
    }),
  });
  const store = load("@/stores/matches").useMatchesStore();
  await store.ensureAutoSyncListener();
  store.ensureSelfTab(player);
  store.setQueueFilter("ranked");
  await tick();
  assert.equal(store.currentOverview.rankedSummary.solo.lp, 70);
  emit("matches:ranks-ready", { puuid: "A", shared: false });
  await tick();
  assert.equal(store.currentOverview.rankedSummary, null);
  store.setQueueFilter("kiwi");
  assert.equal(store.currentOverview.rankedSummary, null);
});

for (const rankFirst of [false, true]) {
  test(`loading more cannot discard a personal LP invalidation (rank first=${rankFirst})`, async (t) => {
    const rank = Promise.withResolvers(), page = Promise.withResolvers();
    let reads = 0;
    const { load, emit } = fixture(t, {
      sync_player_matches({ puuid, cacheOnly, startIndex }) {
        if (cacheOnly) { reads++; return rank.promise; }
        if (startIndex) return page.promise;
        return { ...overview(1), puuid, rankedSummary: { solo: { lp: 75 } } };
      },
    });
    const store = load("@/stores/matches").useMatchesStore();
    await store.ensureAutoSyncListener();
    store.ensureSelfTab(player);
    await tick();
    emit("matches:ranks-ready", { puuid: "A", shared: false });
    await tick();
    const collecting = store.collectMoreMatches(1);
    const finishRank = () => rank.resolve({ ...overview(1), puuid: "A", rankedSummary: null });
    const finishPage = () => page.resolve({ ...overview(2), puuid: "A", rankedSummary: null });
    if (rankFirst) finishRank();
    else finishPage();
    await tick();
    if (rankFirst) finishPage();
    else finishRank();
    await collecting;
    await tick();
    assert.equal(store.currentOverview.rankedSummary, null);
    assert.equal(store.currentOverview.matches[0].gameId, 2);
    assert.equal(reads, 1);
  });
}

test("a failed collection preserves an interrupted personal rank refresh", async (t) => {
  const rank = Promise.withResolvers();
  const reads = [];
  const { load, emit } = fixture(t, {
    sync_player_matches({ puuid, cacheOnly, startIndex }) {
      if (cacheOnly) {
        reads.push(puuid);
        return rank.promise;
      }
      if (startIndex) throw new Error("collection failed");
      return { ...overview(1), puuid, rankedSummary: { solo: { lp: 75 } } };
    },
  });
  const store = load("@/stores/matches").useMatchesStore();
  await store.ensureAutoSyncListener();
  store.ensureSelfTab(player);
  await tick();
  emit("matches:ranks-ready", { puuid: "A", shared: false });
  await tick();
  await store.collectMoreMatches(1);
  rank.resolve({ ...overview(1), puuid: "A", rankedSummary: null });
  await tick();
  assert.equal(store.currentOverview.rankedSummary, null);
  assert.equal(store.currentError, "collection failed");
  assert.deepEqual(reads, ["A", "A"]);
});

for (const first of ["page", "cache"]) {
  test(`failed pagination resumes the post-game read with its source (${first} first)`, async (t) => {
    const cache = Promise.withResolvers(), page = Promise.withResolvers(), hints = [];
    const { load, emit } = fixture(t, {
      sync_player_matches({ cacheOnly, channelHint, startIndex }) {
        if (cacheOnly) {
          hints.push(channelHint);
          return hints.length === 1 ? cache.promise : overview(5);
        }
        if (startIndex) return page.promise;
        return overview(4);
      },
    });
    const store = load("@/stores/matches").useMatchesStore();
    await store.ensureAutoSyncListener();
    store.ensureSelfTab(player);
    await tick();
    emit("matches:auto-synced", autoSynced);
    await tick();
    const collecting = store.collectMoreMatches(1);
    if (first === "cache") cache.resolve(overview(5));
    else page.reject(new Error("offline"));
    await tick();
    if (first === "cache") page.reject(new Error("offline"));
    else cache.resolve(overview(5));
    await collecting;
    await tick();
    assert.deepEqual(hints, ["sgp", "sgp"]);
    assert.equal(store.currentOverview.matches[0].gameId, 5);
    assert.equal(store.currentError, "offline");
  });
}

test("a shared match refreshes only loaded KIWI lists and replaces an empty annual report", async (t) => {
  let games = 0;
  const lists = [], snapshots = [];
  const syncMeta = { mode: "deep", cancelled: false, syncedCount: 7 };
  const mmr = () => ({ validKiwiGames: games, estimatedScore: games >= 5 ? 2600 : null });
  const { load, emit, setup } = fixture(t, {
    sync_player_matches({ puuid, queueFilter, cacheOnly }) {
      if (cacheOnly) lists.push([puuid, queueFilter]);
      return { ...overview(games), puuid, totalStoredInQueue: games, haidouMmr: mmr() };
    },
    read_player_lobby: mmr,
    read_annual_lobby: mmr,
    sync_and_build_annual_report(args) {
      if (args.cacheOnly) snapshots.push(args);
      return { mmr: mmr(), overview: { games }, syncMeta };
    },
  });
  const store = load("@/stores/matches").useMatchesStore();
  await store.ensureAutoSyncListener();
  store.ensureSelfTab(player);
  store.setQueueFilter("ranked");
  const modal = setup("@/components/AnnualReportModal.vue", { ...player, year: 2026 });
  await modal.runGenerate();
  await tick();
  for (const n of [5, 4, 0]) {
    games = n;
    lists.length = snapshots.length = 0;
    modal.exporting.value = true;
    for (let i = 0; i < 2; i++) {
      emit("matches:lobby-invalidated", ["A", "B"]);
      modal.onLobbyInvalidated(["A", "B"]);
    }
    await tick();
    assert.equal(snapshots.length, 0);
    modal.exporting.value = false;
    await tick();
    assert.deepEqual(lists, [["A", "kiwi"]]);
    assert.equal(snapshots.length, 1);
    assert.deepEqual(snapshots[0].snapshotMeta, syncMeta);
    assert.equal(modal.report.value.overview.games, games);
    assert.deepEqual(modal.report.value.mmr, mmr());
    assert.deepEqual(store.currentOverview.haidouMmr, mmr());
    store.setQueueFilter("kiwi");
    assert.equal(store.currentOverview.totalStoredInQueue, games);
  }
});

test("a normal queue load can clear missing LP across the player's loaded queues", async (t) => {
  const { load } = fixture(t, {
    sync_player_matches: ({ queueFilter }) => ({
      ...overview(4), rankedSummary: queueFilter === "kiwi" ? { solo: { lp: 75 } } : null,
    }),
  });
  const store = load("@/stores/matches").useMatchesStore();
  store.ensureSelfTab(player);
  await tick();
  store.setQueueFilter("ranked");
  await tick();
  assert.equal(store.currentOverview.rankedSummary, null);
  store.setQueueFilter("kiwi");
  assert.equal(store.currentOverview.rankedSummary, null);
});

test("closing a local annual preview never cancels a network sync", async (t) => {
  const previous = global.window;
  global.window = { addEventListener() {}, removeEventListener() {} };
  t.after(() => { global.window = previous; });
  const pending = Promise.withResolvers();
  let cancellations = 0;
  const { setup, unmount } = fixture(t, {
    sync_and_build_annual_report: () => pending.promise,
    cancel_annual_report_sync() { cancellations++; },
  });
  const modal = setup("@/components/AnnualReportModal.vue", { ...player, year: 2026 });
  const reading = modal.runGenerate({ cacheOnly: true });
  await modal.cancelSyncAndPreview();
  unmount();
  pending.resolve({ mmr: {} });
  await reading;
  assert.equal(cancellations, 0);
});

test("rank-only refresh escalates a different game count to an atomic annual snapshot", async (t) => {
  let snapshots = 0;
  const { setup } = fixture(t, {
    read_annual_lobby: () => ({ validKiwiGames: 5, estimatedScore: 2600 }),
    sync_and_build_annual_report({ cacheOnly }) {
      assert.equal(cacheOnly, true);
      snapshots++;
      return { overview: { games: 5 }, mmr: { validKiwiGames: 5, estimatedScore: 2600 } };
    },
  });
  const modal = setup("@/components/AnnualReportModal.vue", { ...player, year: 2026 });
  modal.report.value = { overview: { games: 4 }, mmr: { validKiwiGames: 4, estimatedScore: null } };
  modal.onRanksReady({ puuid: "B", shared: true });
  await tick();
  assert.equal(snapshots, 1);
  assert.equal(modal.report.value.overview.games, 5);
  assert.equal(modal.report.value.mmr.estimatedScore, 2600);
});

test("open pages expire LP and opponent ranks locally without a network event", async (t) => {
  const now = 1_795_000_000_000;
  t.mock.timers.enable({ apis: ["Date", "setTimeout"], now });
  const old = { estimatedScore: 2600, oldestRankMs: now - 7 * 86400000 + 100 };
  const fresh = { estimatedScore: null, oldestRankMs: null };
  const calls = [];
  const { load, setup } = fixture(t, {
    sync_player_matches: ({ puuid }) => ({
      ...overview(20), puuid, haidouMmr: { ...old },
      rankedSummary: { expiresAtMs: now + 80, solo: { lp: 75 } },
    }),
    read_player_lobby() { calls.push("main"); return fresh; },
    read_annual_lobby() { calls.push("annual"); return fresh; },
  });
  const store = load("@/stores/matches").useMatchesStore();
  store.ensureSelfTab(player);
  store.setQueueFilter("ranked");
  const modal = setup("@/components/AnnualReportModal.vue", { ...player, year: 2026 });
  modal.report.value = { mmr: { ...old } };
  await tick();
  t.mock.timers.tick(79);
  assert.equal(store.currentOverview.rankedSummary.solo.lp, 75);
  t.mock.timers.tick(1);
  assert.equal(store.currentOverview.rankedSummary, null);
  store.setQueueFilter("kiwi");
  assert.equal(store.currentOverview.rankedSummary, null);
  t.mock.timers.tick(20);
  await tick();
  assert.deepEqual(calls, []);
  t.mock.timers.tick(1);
  await tick();
  assert.deepEqual(calls.sort(), ["annual", "main"]);
  assert.equal(modal.report.value.mmr.estimatedScore, null);
  assert.equal(store.currentOverview.haidouMmr.estimatedScore, null);
});

test("an outdated LP invalidation cannot clear a newer refresh or a reopened tab", async (t) => {
  for (const reopen of [false, true]) {
    const old = Promise.withResolvers();
    let lp = 75;
    const { load, emit } = fixture(t, {
      sync_player_matches: ({ puuid, cacheOnly }) => cacheOnly ? old.promise
        : { ...overview(2), puuid, rankedSummary: { solo: { lp } } },
    });
    const store = load("@/stores/matches").useMatchesStore();
    await store.ensureAutoSyncListener();
    store.openPlayerTab(player);
    await tick();
    emit("matches:ranks-ready", { puuid: "A", shared: false });
    await tick();
    lp = 90;
    if (reopen) {
      store.closePlayerTab("A");
      store.openPlayerTab(player);
    } else {
      await store.refreshCurrent(true);
    }
    await tick();
    old.resolve({ ...overview(1), puuid: "A", rankedSummary: null });
    await tick();
    assert.equal(store.currentOverview.rankedSummary.solo.lp, 90);
    assert.equal(store.currentOverview.matches[0].gameId, 2);
  }
});

for (const lightFirst of [false, true]) {
  for (const syncedNewMatches of [0, 1]) {
    test(`a history write beats an overlapping shared read (light first=${lightFirst}, added=${syncedNewMatches})`, async (t) => {
      const page = Promise.withResolvers();
      const stale = Promise.withResolvers();
      let reads = 0;
      const { load, emit } = fixture(t, {
        sync_player_matches() { return page.promise; },
        read_player_lobby() { return ++reads === 1 ? stale.promise : { estimatedScore: 2650 }; },
      });
      const store = load("@/stores/matches").useMatchesStore();
      await store.ensureAutoSyncListener();
      store.ensureSelfTab(player);
      emit("matches:ranks-ready", { puuid: "B", shared: true });
      await tick();
      assert.equal(reads, 1);
      const finishLight = () => stale.resolve({ estimatedScore: 2500 });
      const finishSync = () => page.resolve({
        ...overview(1), puuid: "A", syncedNewMatches, haidouMmr: { estimatedScore: 2650 },
      });
      if (lightFirst) finishLight();
      else finishSync();
      await tick();
      if (lightFirst) finishSync();
      else {
        assert.equal(store.currentOverview.haidouMmr.estimatedScore, 2650);
        finishLight();
      }
      await tick();
      assert.equal(store.currentOverview.haidouMmr.estimatedScore, 2650);
      assert.equal(reads, 2);
    });
  }
}

test("a commit with warm ranks re-reads only affected loaded players and clears a removed participant", async (t) => {
  const calls = [], reads = [];
  const { load, emit } = fixture(t, {
    sync_player_matches({ puuid }) {
      calls.push(puuid);
      return { ...overview(1), puuid, haidouMmr: { estimatedScore: puuid === "A" ? null : 2100 } };
    },
    read_player_lobby({ puuid }) {
      reads.push(puuid);
      return puuid === "A" ? { estimatedScore: 2600 } : null;
    },
  });
  const store = load("@/stores/matches").useMatchesStore();
  await store.ensureAutoSyncListener();
  store.ensureSelfTab(player);
  await tick();
  store.setQueueFilter("ranked");
  store.openPlayerTab({ ...player, puuid: "B" });
  store.openPlayerTab({ ...player, puuid: "C" });
  await tick();
  calls.length = reads.length = 0;
  emit("matches:lobby-invalidated", ["A", "B", "absent"]);
  emit("matches:lobby-invalidated", ["A", "B"]);
  await tick();
  assert.deepEqual(reads.sort(), ["A", "B"]);
  assert.equal(store.currentOverview.haidouMmr.estimatedScore, 2100);
  store.selectPlayerTab("B");
  assert.equal(store.currentOverview.haidouMmr, null);
  store.selectPlayerTab("A");
  for (const queue of ["ranked", "kiwi"]) {
    store.setQueueFilter(queue);
    assert.equal(store.currentOverview.haidouMmr.estimatedScore, 2600);
  }
  // B only had a ranked page open. A also needs its loaded KIWI list replaced.
  assert.deepEqual(calls, ["A"]);
});

test("commits during a local read merge into one follow-up and an old tab cannot update its replacement", async (t) => {
  const first = Promise.withResolvers(), second = Promise.withResolvers();
  let reads = 0;
  const { load, emit } = fixture(t, {
    sync_player_matches() { return { ...overview(1), puuid: "A", haidouMmr: { estimatedScore: 2650 } }; },
    read_player_lobby() { return ++reads === 1 ? first.promise : second.promise; },
  });
  const store = load("@/stores/matches").useMatchesStore();
  await store.ensureAutoSyncListener();
  store.openPlayerTab(player);
  await tick();
  emit("matches:ranks-ready", { puuid: "B", shared: true });
  await tick();
  emit("matches:lobby-invalidated", ["A"]);
  await tick();
  emit("matches:lobby-invalidated", ["A"]);
  await tick();
  assert.equal(reads, 1);
  first.resolve({ estimatedScore: 2100 });
  await tick();
  assert.equal(reads, 2);
  assert.equal(store.currentOverview.haidouMmr.estimatedScore, 2650);
  store.closePlayerTab("A");
  store.openPlayerTab(player);
  second.resolve({ estimatedScore: 2300 });
  await tick();
  assert.equal(store.currentOverview.haidouMmr.estimatedScore, 2650);
});

test("an older cache-only overview cannot roll back a committed score", async (t) => {
  const pending = Promise.withResolvers();
  const { load, emit } = fixture(t, {
    sync_player_matches({ cacheOnly }) {
      return cacheOnly ? pending.promise : { ...overview(1), puuid: "A", haidouMmr: { estimatedScore: 2100 } };
    },
    read_player_lobby() { return { estimatedScore: 2650 }; },
  });
  const store = load("@/stores/matches").useMatchesStore();
  await store.ensureAutoSyncListener();
  store.ensureSelfTab(player);
  await tick();
  emit("matches:auto-synced", autoSynced);
  await tick();
  emit("matches:lobby-invalidated", ["A"]);
  await tick();
  pending.resolve({ ...overview(2), puuid: "A", haidouMmr: { estimatedScore: 2100 } });
  await tick();
  assert.equal(store.currentOverview.matches[0].gameId, 2);
  assert.equal(store.currentOverview.haidouMmr.estimatedScore, 2650);
});

test("an earlier queue load finishing last cannot replace a newer queue snapshot", async (t) => {
  const old = Promise.withResolvers();
  const { load } = fixture(t, {
    sync_player_matches({ queueFilter }) {
      return queueFilter === "kiwi" ? old.promise
        : { ...overview(2), puuid: "A", haidouMmr: { estimatedScore: 2650 } };
    },
  });
  const store = load("@/stores/matches").useMatchesStore();
  store.ensureSelfTab(player);
  store.setQueueFilter("ranked");
  await tick();
  old.resolve({ ...overview(1), puuid: "A", haidouMmr: { estimatedScore: 2500 } });
  await tick();
  for (const queue of ["ranked", "kiwi"]) {
    store.setQueueFilter(queue);
    assert.equal(store.currentOverview.haidouMmr.estimatedScore, 2650);
  }
});

test("the annual report merges affected commits during generation and protects its new snapshot", async (t) => {
  const stale = Promise.withResolvers(), report = Promise.withResolvers();
  const reads = [];
  const { setup } = fixture(t, {
    sync_and_build_annual_report({ snapshotMeta, puuid, year }) {
      if (!snapshotMeta) return report.promise;
      reads.push({ puuid, year });
      return reads.length === 1 ? stale.promise
        : { syncMeta: snapshotMeta, mmr: { bestFormMonth: 7, estimatedScore: 2650 } };
    },
  });
  const modal = setup("@/components/AnnualReportModal.vue", { ...player, year: 2026 });
  modal.report.value = { syncMeta: { mode: "deep" }, mmr: { bestFormMonth: 4 } };
  modal.onLobbyInvalidated(["B"]);
  await tick();
  assert.equal(reads.length, 0);
  modal.onLobbyInvalidated(["A", "B"]);
  await tick();
  assert.equal(reads.length, 1);
  const generating = modal.runGenerate({ cacheOnly: true });
  modal.onLobbyInvalidated(["A"]);
  modal.onRanksReady({ puuid: "B", shared: true });
  report.resolve({ syncMeta: { mode: "cache_only" }, mmr: { bestFormMonth: 7, estimatedScore: 2100 } });
  await generating;
  await tick();
  assert.deepEqual(reads, Array(2).fill({ puuid: "A", year: 2026 }));
  stale.resolve({ mmr: { bestFormMonth: 4, estimatedScore: 2300 } });
  await tick();
  assert.deepEqual(modal.report.value.mmr, { bestFormMonth: 7, estimatedScore: 2650 });
});

test("a forced response missing LP also clears other pages before the background refresh completes", async (t) => {
  const { load } = fixture(t, {
    sync_player_matches: ({ puuid, forceRefresh }) => ({
      ...overview(1), puuid, rankedSummary: forceRefresh ? null : { solo: { lp: 75 } },
    }),
  });
  const store = load("@/stores/matches").useMatchesStore();
  store.ensureSelfTab(player);
  await tick();
  store.setQueueFilter("ranked");
  await tick();
  await store.refreshCurrent(true);
  store.setQueueFilter("kiwi");
  assert.equal(store.currentOverview.rankedSummary, null);
});

test("annual report still loads when one event subscription fails and releases successful listeners", async (t) => {
  const warning = t.mock.method(console, "warn", () => {});
  const previous = global.window;
  global.window = { addEventListener() {}, removeEventListener() {} };
  t.after(() => { global.window = previous; });
  const { setup, mount, unmount, listeners, emit } = fixture(t, {
    sync_and_build_annual_report: ({ cacheOnly }) => ({
      syncMeta: { mode: "deep" }, mmr: { bestFormMonth: 3, estimatedScore: cacheOnly ? 2600 : 2000 },
    }),
  }, name => {
    if (name === "matches:ranks-ready") throw new Error("missing rank subscription");
  });
  const modal = setup("@/components/AnnualReportModal.vue", { ...player, year: 2026 });
  await mount();
  await tick();
  assert.equal(warning.mock.callCount(), 1);
  assert.equal(modal.report.value.mmr.estimatedScore, 2000);
  emit("matches:lobby-invalidated", ["A"]);
  await tick();
  assert.equal(modal.report.value.mmr.estimatedScore, 2600);
  unmount();
  for (const stops of listeners.values()) assert.equal(stops.size, 0);
});

test("overlapping player batches invalidate stale lobby replies only for players in each batch", async (t) => {
  const stale = Promise.withResolvers();
  const reads = [];
  const { load, emit } = fixture(t, {
    sync_player_matches: ({ puuid }) => ({ ...overview(1), puuid, haidouMmr: { estimatedScore: 2100 } }),
    read_player_lobby({ puuid }) {
      reads.push(puuid);
      if (puuid === "A" && reads.length === 1) return stale.promise;
      return { estimatedScore: puuid === "A" ? 2650 : 2600 };
    },
  });
  const store = load("@/stores/matches").useMatchesStore();
  await store.ensureAutoSyncListener();
  store.ensureSelfTab(player);
  store.openPlayerTab({ ...player, puuid: "B" });
  store.openPlayerTab({ ...player, puuid: "C" });
  await tick();
  emit("matches:lobby-invalidated", ["A", "B"]);
  await tick();
  emit("matches:lobby-invalidated", ["C", "A"]);
  await tick();
  assert.equal(store.currentOverview.haidouMmr.estimatedScore, 2600);
  store.selectPlayerTab("B");
  assert.equal(store.currentOverview.haidouMmr.estimatedScore, 2600);
  stale.resolve({ estimatedScore: 2200 });
  await tick();
  store.selectPlayerTab("A");
  assert.equal(store.currentOverview.haidouMmr.estimatedScore, 2650);
  assert.deepEqual(reads, ["A", "B", "C", "A"]);
});

test("side hint follows the registered key and ignores previews, failed or stale bindings", async (t) => {
  let status = { sideCombo: "F6", sideBound: true };
  const { load, run, mount, emit } = fixture(t, {
    get_overlay_layout: () => ({ toggleSideHotkey: "F6" }),
    get_hotkey_status: (args) => {
      assert.equal(args.refreshPermissions, false);
      return status;
    },
  });
  const layout = run(() => load("@/composables/useOverlayLayout").useOverlayLayout("draft"));
  await mount();
  assert.equal(layout.sideHotkey.value, "F6");
  emit("overlay:preview", true);
  assert.equal(layout.sideHotkey.value, "");
  emit("overlay:preview", false);
  status = { sideCombo: "F8", sideBound: false };
  emit("overlay:layout", { toggleSideHotkey: "F8" });
  await tick();
  assert.equal(layout.sideHotkey.value, "");
  status = { sideCombo: "F8", sideBound: true };
  emit("overlay:layout", { toggleSideHotkey: "F8" });
  await tick();
  assert.equal(layout.sideHotkey.value, "F8");
  emit("overlay:layout", { toggleSideHotkey: "F9" });
  await tick();
  assert.equal(layout.sideHotkey.value, "");
  emit("overlay:layout", { toggleSideHotkey: "" });
  await tick();
  assert.equal(layout.sideHotkey.value, "");
});

test("a late startup snapshot or status cannot replace a newer hotkey", async (t) => {
  const initial = Promise.withResolvers();
  const previous = Promise.withResolvers();
  let calls = 0;
  const { load, run, mount, emit } = fixture(t, {
    get_overlay_layout: () => initial.promise,
    get_overlay_preview_active: () => false,
    get_hotkey_status: () => ++calls === 1 ? previous.promise : { sideCombo: "Ctrl+F9", sideBound: true },
  });
  const state = run(() => load("@/composables/useOverlayLayout").useOverlayLayout("players"));
  const ready = mount();
  await tick();
  emit("overlay:layout", { players: { enabled: false }, toggleSideHotkey: "F6" });
  assert.equal(calls, 0);
  emit("overlay:layout", { players: { enabled: true }, toggleSideHotkey: "F7" });
  emit("overlay:layout", { players: { enabled: true }, toggleSideHotkey: "Ctrl+F9" });
  emit("overlay:preview", true);
  initial.resolve({ players: { enabled: false }, toggleSideHotkey: "F6" });
  await ready;
  previous.resolve({ sideCombo: "F7", sideBound: true });
  await tick();
  assert.equal(calls, 2);
  assert.equal(state.sideHotkey.value, "");
  emit("overlay:preview", false);
  assert.equal(state.sideHotkey.value, "Ctrl+F9");
  assert.equal(state.layout.value.players.enabled, true);
});

test("side hints do not request hotkey status in independent overlays", async (t) => {
  let calls = 0;
  const { load, run, mount, emit } = fixture(t, {
    get_hotkey_status: () => { calls++; },
  });
  const state = run(() => load("@/composables/useOverlayLayout").useOverlayLayout());
  await mount();
  emit("overlay:layout", { toggleSideHotkey: "F7" });
  assert.equal(calls, 0);
  assert.equal(state.sideHotkey.value, "");
});

test("match row card reserves main highlight slot for MVP/SVP and elevates pentakill in details", (t) => {
  const { setup } = fixture(t);
  const makeParticipant = (overrides = {}) => ({
    teamId: 100,
    championId: 235,
    champLevel: 18,
    win: true,
    kills: 10,
    deaths: 10,
    assists: 34,
    damageToChampions: 30400,
    damageTaken: 30400,
    damageToTurrets: 1200,
    goldEarned: 15000,
    timeCcingOthers: 68,
    shieldedOnTeammates: 18000,
    doubleKills: 0,
    tripleKills: 0,
    quadraKills: 0,
    pentaKills: 0,
    spell1Id: 4,
    spell2Id: 6,
    items: [0, 0, 0, 0, 0, 0, 0],
    augments: [101, 102, 103, 104],
    score: { finalScore: 7.2, performanceScore: 7.1, matchGrade: "B", dominantRole: "软辅功能", isMvp: false, isSvp: false },
    ...overrides,
  });

  const teammate = makeParticipant({
    championId: 145,
    kills: 14,
    damageToChampions: 42000,
    damageTaken: 21000,
    timeCcingOthers: 20,
    shieldedOnTeammates: 0,
    score: { finalScore: 8.6, performanceScore: 8.5, matchGrade: "S", dominantRole: "持续输出", isMvp: true, isSvp: false },
  });

  // 1. Non-MVP/SVP with CC + Shield + Pentakill: main slot stays empty, pentakill leads detail pills
  const mePenta = makeParticipant({ pentaKills: 1, quadraKills: 1, tripleKills: 1, doubleKills: 1 });
  const cardNonMvp = setup("@/components/MatchRowCard.vue", {
    activePuuid: "A",
    expanded: true,
    match: {
      gameId: 1,
      queueId: 2400,
      gameDurationSec: 1031,
      gameCreationMs: Date.now() - 60_000,
      isRemake: false,
      me: mePenta,
      participants: [mePenta, teammate],
    },
  });
  assert.equal(cardNonMvp.mvpPill.value, null);
  assert.equal(cardNonMvp.detailPills.value[0].key, "penta");
  assert.equal(cardNonMvp.detailPills.value[0].label, "★ 五杀");
  assert.match(cardNonMvp.detailPills.value[0].cls, /bg-gradient-to-br/);
  assert.ok(cardNonMvp.detailPills.value.some((p) => p.key === "cc"));
  assert.ok(cardNonMvp.detailPills.value.some((p) => p.key === "shield"));

  // 2. MVP with Quadrakill: MVP sits in main slot only and is excluded from detail pills
  const meMvpQuadra = makeParticipant({
    quadraKills: 1,
    tripleKills: 1,
    doubleKills: 1,
    score: { finalScore: 8.9, performanceScore: 8.8, matchGrade: "S", dominantRole: "持续输出", isMvp: true, isSvp: false },
  });
  const cardMvp = setup("@/components/MatchRowCard.vue", {
    activePuuid: "A",
    expanded: true,
    match: {
      gameId: 2,
      queueId: 2400,
      gameDurationSec: 1031,
      gameCreationMs: Date.now() - 60_000,
      isRemake: false,
      me: meMvpQuadra,
      participants: [meMvpQuadra, teammate],
    },
  });
  assert.equal(cardMvp.mvpPill.value?.key, "mvp");
  assert.equal(cardMvp.detailPills.value.some((p) => p.key === "mvp"), false);
  const quadraPill = cardMvp.detailPills.value.find((p) => p.key === "quadra");
  assert.ok(quadraPill);
  assert.notEqual(quadraPill.cls, cardNonMvp.detailPills.value[0].cls);
});
