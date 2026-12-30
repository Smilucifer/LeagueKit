const test = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const ts = require("typescript");
const vue = require("vue");
const { parse, compileScript } = require("vue/compiler-sfc");

const items = [
  [1048, "珠光护手", "ARAM_JeweledGauntlet"],
  [3123, "珠光手镯", "JeweledBracelet"],
  [1152, "钢化你心", "ARAM_Quest_SteelYourHeart"],
  [1336, "升级：无尽之刃", "ARAM_Upgrade_IE"],
  [1001, "无限循环往复"], [1002, "循环往复"], [1003, "循环往复加强"],
  [101, "普通强化"], [102, "地图奖励"],
  [1237, "缺失"], [1238, "missing"], [1243, ""],
  [501, "ARAM_TransmuteGold"], [502, "缺失", "ARAM_TransmuteChaos"],
  [503, "质变 ：混沌"], [504, "缺失", "Transmute: Gold"],
  [3176, "GoH_PentakillAug_Generic_BlankName"], [505, "Other_BlankName"],
  [506, ""],
].map(([id, name, nameEn = ""]) => ({ id, name, nameEn, level: "kGold" }));

// Exercise the editor's real Vue setup and computed results without a running game.
async function editor(t, snapshot = {}) {
  const scope = vue.effectScope();
  t.after(() => scope.stop());
  const mounted = [], calls = [], events = [];
  const store = vue.reactive({
    hexData: { catalog: Object.fromEntries(items.map(item => [item.id, item])) },
    augmentMeta(id) { return this.hexData.catalog[id]; },
  });
  const ipc = {
    get_live_client_snapshot: () => ({
      connected: true, augmentRevision: 9, pickedAugments: [], ...snapshot,
    }),
    correct_live_augments: args => calls.push(args),
  };
  const modules = new Map([
    ["vue", { ...vue, onMounted: fn => mounted.push(fn) }],
    ["@/stores/matches", { useMatchesStore: () => store }],
    ["@/lib/tauri", { safeInvoke: async (name, args) => ipc[name](args) }],
  ]);
  function load(id) {
    if (modules.has(id)) return modules.get(id);
    if (!id.startsWith("@/")) return require(id);
    const filename = "src/" + id.slice(2) + (id.endsWith(".vue") ? "" : ".ts");
    let source = readFileSync(filename, "utf8");
    if (id.endsWith(".vue")) source = compileScript(parse(source, { filename }).descriptor, { id }).content;
    const { outputText } = ts.transpileModule(source, {
      compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS },
    });
    const exports = {};
    modules.set(id, exports);
    new Function("exports", "require", outputText)(exports, load);
    return exports;
  }
  const ui = scope.run(() => load("@/components/LiveAugmentEditor.vue").default.setup(
    {}, { expose() {}, emit: (...args) => events.push(args) },
  ));
  await Promise.all(mounted.map(fn => fn()));
  function search(value) {
    ui.query.value = value;
    return ui.choices.value.map(item => item.id);
  }
  return { ui, search, store, ipc, events, calls };
}

test("catalog hides transmute sources and placeholders even without translated titles", async t => {
  const { search } = await editor(t, { pickedAugments: [1048] });
  assert.deepEqual(search(""), [101, 102, 1001, 1002, 1003, 1152, 1336, 3123]);
});

test("a partially empty catalog cannot delete an already confirmed ID on the next edit", async t => {
  const { ui, calls } = await editor(t, { pickedAugments: [101, 506, 507] });
  ui.add(1048);
  await ui.save();
  assert.deepEqual(calls[0].ids, [101, 506, 507, 1048]);
});

test("source IDs do not occupy any of the six slots or enter a correction payload", async t => {
  const { ui, calls } = await editor(t, { pickedAugments: [1243, 101, 501, 502, 3176, 102, 1048, 1152, 1336, 3123] });
  assert.deepEqual(ui.ids.value, [101, 102, 1048, 1152, 1336, 3123]);
  ui.remove(3123);
  await ui.save();
  assert.deepEqual(calls[0].ids, [101, 102, 1048, 1152, 1336]);
});

test("search accepts internal names, pinyin, initials, aliases, spacing and punctuation", async t => {
  const { search } = await editor(t);
  for (const query of ["珠光护手", "法爆", "珠光户手", "1048", "＃１０４８", "zghs",
    "zhu Guang hu shou", "Jeweled Gauntlet", "ARAM_JeweledGauntlet"]) {
    assert.deepEqual(search(query), [1048], query);
  }
  assert.deepEqual(search("心之钢"), [1152]);
  assert.deepEqual(search("升级 : 无尽之刃"), [1336]);
  assert.deepEqual(search("zhuguang"), [1048, 3123]);
  assert.deepEqual(search("珠光"), [1048, 3123]);
  assert.deepEqual(search("无此强化"), []);
});

test("exact names and IDs lead partial matches, then prefixes precede substrings", async t => {
  const { search, store } = await editor(t);
  assert.deepEqual(search("循环往复"), [1002, 1003, 1001]);
  assert.deepEqual(search("10").slice(0, 2), [101, 102]);
  store.hexData.catalog[41] = { id: 41, name: "101测试" };
  assert.deepEqual(search("101"), [101, 41]);
});

test("Enter adds only one unambiguous result after composition and supports consecutive input", async t => {
  const { ui, search } = await editor(t);
  assert.equal(typeof ui.onEnter, "function");
  search("珠光");
  ui.onEnter({});
  search("法爆");
  for (const event of [{ isComposing: true }, { keyCode: 229 }, { repeat: true }]) ui.onEnter(event);
  assert.deepEqual(ui.ids.value, []);
  ui.onEnter({});
  assert.deepEqual(ui.ids.value, [1048]);
  assert.equal(ui.query.value, "");
  search("心之钢");
  ui.onEnter({});
  assert.deepEqual(ui.ids.value, [1048, 1152]);
});

test("unchanged and empty-catalog drafts cannot save, retry keeps the draft and query", async t => {
  const { ui, calls, search, store } = await editor(t);
  await ui.save();
  assert.deepEqual(calls, []);
  ui.add(1048);
  const catalog = store.hexData.catalog;
  store.hexData.catalog = {};
  search("钢化");
  await ui.save();
  assert.deepEqual(calls, []);
  store.ensureHexData = async force => { assert.equal(force, true); store.hexData.catalog = catalog; };
  await ui.retryCatalog();
  assert.deepEqual(ui.ids.value, [1048]);
  assert.equal(ui.query.value, "钢化");
  assert.deepEqual(ui.choices.value.map(item => item.id), [1152]);
});

test("a partial transmute and a map reward submit separate attribution, removing a grant restores it", async t => {
  const { ui, calls } = await editor(t, {
    pickedAugments: [101], pendingGrants: [{ sourceId: 1243, remaining: 2 }, { sourceId: 1237, remaining: 1 }],
  });
  assert.equal(ui.source.value, 1243);
  ui.add(1048);
  ui.add(1152);
  assert.equal(ui.source.value, 1237);
  ui.remove(1152);
  assert.equal(ui.source.value, 1243);
  ui.source.value = "other";
  ui.add(102);
  await ui.save();
  assert.deepEqual(calls, [{ revision: 9, ids: [101, 1048, 102], grants: [{ sourceId: 1243, id: 1048 }], ignoredSources: [] }]);
});

test("old IDs do not consume pending grants, unknown sources need an explicit decision", async t => {
  const { ui, calls } = await editor(t, { pickedAugments: [101], pendingTransmutes: [503] });
  assert.equal(ui.source.value, 503);
  ui.remove(101);
  ui.add(101);
  ui.add(102);
  assert.equal(ui.source.value, 503);
  ui.toggleIgnore(503);
  await ui.save();
  assert.deepEqual(calls, [{ revision: 9, ids: [101, 102], grants: [{ sourceId: 503, id: 102 }], ignoredSources: [503] }]);
});

test("removing a previously held augment alone does not acknowledge any transmute", async t => {
  const { ui, calls } = await editor(t, { pickedAugments: [101], pendingTransmutes: [1243] });
  ui.remove(101);
  await ui.save();
  assert.deepEqual(calls, [{ revision: 9, ids: [], grants: [], ignoredSources: [] }]);
});

test("resume remaining counts and ignore a single misread without consuming other grants", async t => {
  const { ui, calls } = await editor(t, {
    pendingTransmutes: [1243, 1238],
    pendingGrants: [{ sourceId: 1243, remaining: 1 }, { sourceId: 1238, remaining: 1 }],
  });
  ui.toggleIgnore(1243);
  assert.equal(ui.source.value, 1238);
  ui.toggleIgnore(1243);
  assert.equal(ui.source.value, 1243);
  ui.add(1048);
  assert.equal(ui.source.value, 1238);
  ui.toggleIgnore(1238);
  await ui.save();
  assert.deepEqual(calls, [{ revision: 9, ids: [1048], grants: [{ sourceId: 1243, id: 1048 }], ignoredSources: [1238] }]);
});

test("saving locks edits and duplicate submits until IPC settles, failure keeps the draft visible", async t => {
  const { ui, events, ipc } = await editor(t);
  const pending = Promise.withResolvers();
  ipc.correct_live_augments = () => pending.promise;
  assert.equal(typeof ui.add, "function");
  ui.add(1048);
  const saving = ui.save();
  ui.add(1152);
  ui.remove(1048);
  void ui.save();
  assert.deepEqual(events, [["saving", true]]);
  pending.reject("本局强化已更新，请重新核对");
  await saving;
  assert.deepEqual(events, [["saving", true], ["saving", false]]);
  assert.match(ui.error.value, /重新核对/);
  assert.deepEqual(ui.ids.value, [1048]);
});
