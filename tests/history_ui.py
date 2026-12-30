"""Offline history regressions. Run python tests/history_ui.py after pnpm build.

Requires the same Edge / Playwright environment as window_chrome.py.
Set LEAGUEKIT_DIST to test a separate Vite output directory.
"""
import os
import re
import unittest
from pathlib import Path

from playwright.sync_api import sync_playwright

import window_chrome as chrome


MOCK = chrome.MOCK + """
const invoke = window.__TAURI_INTERNALS__.invoke
window.calls = []
window.writes = []
window.notes = { mate: 'teammate' }
const teammate = { puuid: 'mate', gameName: '队友', tagLine: '02', games: 2, wins: 1, losses: 1 }
const me = { teamId: 100, championId: 1, champLevel: 12, kills: 3, deaths: 4, assists: 5,
  win: true, spell1Id: 4, spell2Id: 6, items: [1], augments: [1] }
const match = { gameId: 1, queueId: 2400, gameCreationMs: Date.now(), gameDurationSec: 720,
  me, participants: [me] }
window.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
  if (cmd === 'get_connection_snapshot') {
    const connection = await invoke(cmd)
    connection.summoner.profileIconId = 1
    return connection
  }
  if (cmd === 'lookup_summoner') {
    if (window.holdLookup) await new Promise(resolve => window.releaseLookup = resolve)
    return teammate
  }
  if (cmd === 'sync_player_matches') {
    calls.push(args)
    const { puuid, queueFilter } = args
    const empty = queueFilter === 'aram' && !args.startIndex
    const overview = { puuid, queueFilter, matches: empty ? [] : [match],
      evaluation: { sampleCount: 0, confidence: 'low', flashAudit: { suspicious: false } },
      channelUsed: 'lcu-fallback', profileStats: { wins: 0, losses: 0, topChampions: [],
        recentTeammates: puuid === 'self' ? [teammate] : [] },
      playerNote: notes[puuid] ?? null, canLoadMore: empty, totalStoredInQueue: empty ? 0 : 1 }
    if (window.cappedHistory) {
      overview.totalStoredInQueue = 1001
      overview.matches = Array.from({ length: 1000 }, (_, i) => ({ ...match, gameId: i + 1 }))
    }
    if (window.holdRead) await new Promise(resolve => window.releaseRead = resolve)
    return overview
  }
  if (cmd === 'save_player_note') {
    if (window.failFast) throw Error('write failed')
    await new Promise((resolve, reject) => writes.push({ ...args, resolve, reject }))
    notes[args.puuid] = args.note
  }
  return invoke(cmd, args)
}
"""


class HistoryTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if "LEAGUEKIT_DIST" in os.environ:
            chrome.DIST = Path(os.environ["LEAGUEKIT_DIST"]).resolve()
        cls.pw = sync_playwright().start()
        cls.addClassCleanup(cls.pw.stop)
        cls.browser = cls.pw.chromium.launch(channel="msedge", headless=True)
        cls.addClassCleanup(cls.browser.close)

    def setUp(self):
        page = self.page = self.browser.new_page(viewport={"width": 1100, "height": 700}, offline=True)
        self.addCleanup(page.close)
        self.errors = []
        page.on("pageerror", lambda error: self.errors.append(str(error)))
        page.set_default_timeout(3000)
        page.route("**/*", chrome.route_local)
        page.add_init_script(MOCK)
        page.goto(chrome.ORIGIN + "index.html?surface=main")
        page.locator(".match-summary").wait_for()
        self.note = page.get_by_label("玩家备注", exact=True)
        self.error = page.get_by_text("备注保存失败，请重试", exact=True)
        self.sync = page.get_by_role("button", name="同步战绩")

    def tearDown(self):
        self.assertEqual(self.errors, [])
        self.assertFalse(self.page.get_by_text("当前视图渲染异常").is_visible())

    def test_empty_history_collects_older_games_without_parallel_sync(self):
        page = self.page
        page.get_by_role("tab", name="极地大乱斗").click()
        page.get_by_text("该模式下暂无已同步战绩").wait_for()
        collect = page.get_by_role("button", name="继续收集")
        self.assertTrue(collect.is_visible())
        page.evaluate("window.holdRead = true")
        collect.click()
        self.assertEqual(page.evaluate("calls.at(-1).startIndex"), 1)
        self.assertTrue(self.sync.is_disabled())
        self.assertTrue(page.get_by_role("button", name="正在分页收集").is_disabled())
        page.evaluate("releaseRead()")
        page.locator(".match-summary").wait_for()
        self.assertFalse(collect.is_visible())
        self.assertTrue(self.sync.is_enabled())

    def test_no_collection_when_local_display_limit_is_reached(self):
        self.page.evaluate("window.cappedHistory = true")
        self.sync.click()
        self.page.get_by_text("第 1 / 50 页").wait_for()
        self.assertFalse(self.page.get_by_role("button", name="继续收集").is_visible())
        self.assertTrue(self.page.get_by_text("已显示最近 1000 场").is_visible())

    def test_quick_failure_during_collapse_keeps_error_and_input(self):
        self.page.get_by_text("添加备注").click()
        self.note.fill("draft")
        self.page.evaluate("window.failFast = true")
        self.page.get_by_text("收起备注").click(delay=150)
        self.assertTrue(self.error.is_visible())
        self.assertEqual(self.note.input_value(), "draft")
        self.page.evaluate("window.failFast = false")
        self.page.get_by_role("button", name="重试保存").click()
        self.page.evaluate("writes[0].resolve()")
        self.page.get_by_text("已保存", exact=True).wait_for()

    def test_late_failure_after_leaving_history(self):
        page = self.page
        page.get_by_text("添加备注").click()
        self.note.fill("leaving")
        page.locator(".mac-sidebar").get_by_text("本局", exact=True).click()
        self.assertFalse(self.note.is_visible())
        page.evaluate("writes[0].reject(Error('write failed'))")
        page.locator(".mac-sidebar").get_by_text("战绩", exact=True).click()
        self.assertTrue(self.error.is_visible())
        self.assertEqual(self.note.input_value(), "leaving")

    def test_failure_follows_player_and_allows_retry(self):
        page = self.page
        page.get_by_text("添加备注").click()
        self.note.fill("private")
        page.get_by_text("收起备注").click()
        page.get_by_role("tab", name="分析").click()
        page.get_by_title("点击查看战绩").click()
        page.evaluate("writes[0].reject(Error('write failed'))")
        page.get_by_text("查看备注").click()
        self.assertFalse(self.error.is_visible())
        self.assertEqual(self.note.input_value(), "teammate")
        page.locator(".mac-titlebar").get_by_text("本地测试", exact=True).click()
        self.assertTrue(self.error.is_visible())
        self.assertEqual(self.note.input_value(), "private")
        self.note.press("Enter")
        page.evaluate("writes[1].resolve()")
        page.get_by_text("已保存", exact=True).wait_for()
        self.assertFalse(self.error.is_visible())

    def test_old_save_cannot_confirm_new_input(self):
        page = self.page
        page.get_by_text("添加备注").click()
        self.note.fill("first")
        self.note.press("Enter")
        self.note.fill("second")
        page.evaluate("writes[0].resolve()")
        self.assertEqual(self.note.input_value(), "second")
        self.assertFalse(page.get_by_text("已保存", exact=True).is_visible())

    def test_delayed_search_saves_the_focused_players_draft_once(self):
        page = self.page
        page.evaluate("window.holdLookup = true")
        search = page.get_by_placeholder("搜索玩家名#编号")
        search.fill("队友#02")
        search.press("Enter")
        page.get_by_text("添加备注").click()
        self.note.fill("owner only")
        page.evaluate("window.holdLookup = false; releaseLookup()")
        page.locator(".player-summary h1", has_text="队友").wait_for()
        self.assertEqual(page.evaluate("writes.map(w => [w.puuid, w.note])"), [["self", "owner only"]])
        page.get_by_text("查看备注").click()
        self.assertEqual(self.note.input_value(), "teammate")
        page.evaluate("writes[0].resolve()")
        page.locator(".mac-titlebar").get_by_text("本地测试", exact=True).click()
        page.get_by_text("查看备注").click()
        self.assertEqual(self.note.input_value(), "owner only")
        self.assertEqual(page.evaluate("writes.length"), 1)

    def test_retyped_value_is_a_new_edit(self):
        self.page.get_by_text("添加备注").click()
        self.note.fill("first")
        self.note.press("Enter")
        self.note.fill("second")
        self.note.fill("first")
        self.page.evaluate("writes[0].resolve()")
        self.assertFalse(self.page.get_by_text("已保存", exact=True).is_visible())

    def test_saves_are_ordered_per_player_including_revert(self):
        page = self.page
        page.get_by_text("添加备注").click()
        for value in ("first", "second", ""):
            self.note.fill(value)
            self.note.press("Enter")
        self.assertEqual(page.evaluate("writes.map(w => w.note)"), ["first"])
        page.get_by_role("tab", name="分析").click()
        page.get_by_title("点击查看战绩").click()
        page.get_by_text("查看备注").click()
        self.note.fill("other")
        self.note.press("Enter")
        self.assertEqual(page.evaluate("writes[1].puuid"), "mate")
        page.evaluate("writes[0].resolve()")
        self.assertEqual(page.evaluate("writes[2].note"), "second")
        page.evaluate("writes[2].reject(Error('write failed'))")
        self.assertEqual(page.evaluate("writes[3].note"), "")
        page.evaluate("writes[3].resolve()")
        self.assertEqual(self.note.input_value(), "other")
        self.assertFalse(self.error.is_visible())
        page.evaluate("writes[1].resolve()")
        page.locator(".mac-titlebar").get_by_text("本地测试", exact=True).click()
        self.assertFalse(self.error.is_visible())
        page.get_by_text("添加备注").click()
        self.assertEqual(self.note.input_value(), "")

    def test_stale_history_cannot_replace_saved_note(self):
        page = self.page
        page.evaluate("window.holdRead = true")
        self.sync.click()
        page.get_by_text("添加备注").click()
        self.note.fill("new")
        self.note.press("Enter")
        page.evaluate("writes[0].resolve()")
        page.get_by_text("已保存", exact=True).wait_for()
        page.evaluate("releaseRead()")
        self.sync.wait_for()
        self.assertEqual(self.note.input_value(), "new")

    def test_icons_recover_after_url_change_for_same_id(self):
        page = self.page
        page.route(re.compile(r"v2(?:/|%2F)"), lambda route: route.fulfill(
            content_type="image/svg+xml", body='<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"/>'))
        page.evaluate("""() => {
          const provides = document.querySelector('#app').__vue_app__._context.provides
          const pinia = Reflect.ownKeys(provides).map(k => provides[k]).find(v => v?._s)
          const store = pinia._s.get('matches')
          window.reloadIcons = version => {
            const meta = { name: '测试', iconUrl: '/' + version + '/icon' }
            store.ddragon = { version, champions: { 1: meta }, items: { 1: meta } }
            store.hexData = { catalog: { 1: meta } }
          }
          reloadIcons('v1')
        }""")
        images = page.locator(".player-summary img, .match-summary img")
        page.wait_for_function("""() => document.querySelectorAll(
          '.player-summary img[hidden], .match-summary img[hidden]').length === 6""")
        page.evaluate("reloadIcons('v2')")
        page.wait_for_function("""() => [...document.querySelectorAll('.player-summary img, .match-summary img')]
          .every(img => img.naturalWidth > 0)""")
        self.assertEqual(images.count(), 6)
        self.assertTrue(images.evaluate_all("imgs => imgs.every(img => !img.hidden && img.offsetWidth > 0)"))

    def test_recent_teammate_opens_match_list(self):
        self.page.get_by_role("tab", name="分析").click()
        self.page.get_by_title("点击查看战绩").click()
        self.page.locator(".player-summary h1", has_text="队友").wait_for()
        self.assertEqual(self.page.get_by_role("tab", name="对局").get_attribute("aria-selected"), "true")
        self.page.locator(".match-summary").wait_for()


if __name__ == "__main__":
    unittest.main()
