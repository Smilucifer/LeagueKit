"""Offline Edge layout regression. Run python tests/layout_ui.py [Vite output directory].

Requires Playwright for Python and Microsoft Edge. No live data or native IPC.
"""
import sys
from pathlib import Path

from playwright.sync_api import sync_playwright

ORIGIN = "http://localhost/"


def route_local(route, dist):
    url = route.request.url.split("?", 1)[0]
    path = (dist / url.removeprefix(ORIGIN)).resolve()
    if url.startswith(ORIGIN) and dist in path.parents and path.is_file():
        types = {".js": "text/javascript", ".css": "text/css", ".html": "text/html"}
        route.fulfill(path=path, content_type=types.get(path.suffix, "application/octet-stream"))
    else:
        route.abort()


MOCK = """
const summoner = { puuid: 'self', gameName: '离线测试', tagLine: '0001', profileIconId: 0 }
const me = { ...summoner, teamId: 100, championId: 1, kills: 12, deaths: 10, assists: 34,
  damageToChampions: 40000, damageTaken: 30000, goldEarned: 15200, champLevel: 18,
  items: [], augments: [1, 2, 3, 4], finalScore: 8.1, win: true }
const match = { gameId: 123, queueId: 2400, gameCreationMs: 1, gameDurationSec: 1200, me,
  participants: [me, { ...me, puuid: 'ally', gameName: '队友', kills: 34, assists: 12 }] }
window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} }
window.__TAURI_INTERNALS__ = {
  metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
  transformCallback: () => 1, unregisterCallback() {},
  async invoke(cmd) {
    if (cmd === 'get_connection_snapshot') return {
      connected: true, phase: 'Lobby', source: 'lockfile', sgpReady: true, summoner
    }
    if (cmd === 'get_hotkey_status') return { sideBound: true, sideCombo: 'F6' }
    if (cmd === 'sync_player_matches') return {
      ...summoner, matches: [match], evaluation: { flashAudit: {}, sampleCount: 1 },
      totalStoredInQueue: 1, canLoadMore: false
    }
    return null
  }
}
window.store = name => {
  const provides = document.querySelector('#app').__vue_app__._context.provides
  return Reflect.ownKeys(provides).map(key => provides[key]).find(v => v?._s)._s.get(name)
}
"""


def check_main(page):
    page.goto(ORIGIN + "index.html?surface=main")
    page.locator(".match-summary").click()
    page.get_by_role("tablist", name="对局详情视图").wait_for()
    kda = page.get_by_role("button", name="离线测试#0001 的战绩").evaluate("""button => {
      const cell = button.parentElement.nextElementSibling
      const text = document.createRange()
      text.selectNodeContents(cell)
      const bounds = cell.getBoundingClientRect()
      const ink = text.getBoundingClientRect()
      return [cell.innerText, ink.width, bounds.width,
        ink.left >= bounds.left - 1 && ink.right <= bounds.right + 1]
    }""")
    page.evaluate("""() => {
      const matches = store('matches')
      matches.ddragon = { ...matches.ddragon, champions: { 1: { name: '弗雷尔卓德之心' } } }
      const live = store('live')
      live.game = { ...live.game, phase: 'InProgress',
        blueTeam: ['PLATINUM III', 'GRANDMASTER I'].map((cachedRankedTier, i) => ({
          championId: 1, cachedRankedTier, puuid: 'test' + i, gameName: '离线测试' + i,
          recentMatches: [], funTags: []
        })) }
      store('app').activeTab = 'ongoing-game'
    }""")
    names = page.get_by_text("弗雷尔卓德之心", exact=True)
    names.first.wait_for()
    widths = names.evaluate_all("""els => els.map(el => [
      el.clientWidth, el.scrollWidth, el.title, el.nextElementSibling.clientWidth,
      el.nextElementSibling.scrollWidth])""")
    assert kda[3] and "12/10/34" in kda[0] and "100%" in kda[0], (kda, widths)
    assert len(widths) == 2 and all(w >= text and title == "弗雷尔卓德之心" and r >= rank
                                    for w, text, title, r, rank in widths), widths


BUILD = """
() => {
  const live = store('live')
  const row = (...itemIds) => ({ itemIds, winRate: 0.523, pickRate: 0.333 })
  live.heroBuild = {
    championId: 1, skills: [{ qwe: ['Q', 'W', 'E'], winRate: 0.53 }],
    starter: [row(1055, 2003)], boots: [row(3006), row(3009)], firstItems: [],
    core: [row(3031, 3036, 3091), row(3031, 3089, 3091)],
    situational: [row(3508, 3089, 3072, 3135, 3179, 6695)]
  }
  window.update = (count, isDead, warnings) => {
    live.client = { ...live.client, connected: true, currentGold: 1234, isDead,
      nextItemGoal: { itemId: 3031, itemName: '无尽之刃', goldDeficit: 2000,
        iconUrl: 'data:image/svg+xml,<svg xmlns="http://www.w3.org/2000/svg"/>' },
      tactics: { enemySummary: '敌方阵容', enemyDamageHint: '物理为主',
        threatTags: ['叠甲', '高盾', '回复', '强控'] },
      statWarnings: warnings ? ['穿透不足', '属性溢出'].map(title => ({
        title, detail: '改变出装路线', severity: 'danger'
      })) : [],
      buildAdvisories: [1, 2, 3].slice(0, count).map(id => ({
        id, title: '针对建议' + id, detail: '尽快补充穿透', itemIds: [3036, 3135],
        kind: 'penetration', urgency: id === 1 ? 'high' : 'medium', satisfied: false,
        triggerSource: isDead ? 'death_audit' : 'enemy_items'
      }))
    }
  }
  update(3, false, false)
}
"""


def check_build(page):
    page.goto(ORIGIN + "index.html?surface=overlay-build")
    page.evaluate(BUILD)
    page.get_by_text("F6", exact=True).wait_for()
    failures = []
    for width, height in [(248, 306), (298, 367), (372, 459)]:
        page.set_viewport_size({"width": width, "height": height})
        for dead in (False, True):
            for count in range(4):
                for warnings in (False, True):
                    result = page.evaluate("""async args => {
                      update(...args)
                      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))
                      const hud = document.querySelector('.hex-hud-shell')
                      const shown = el => el.getBoundingClientRect().height > 0
                      const routes = [...hud.querySelectorAll('.core-route')].filter(shown)
                      const overflows = [...hud.querySelectorAll('*')].filter(el => shown(el) &&
                        (el.getBoundingClientRect().bottom > innerHeight + 0.5 ||
                        (el.children.length && getComputedStyle(el).overflowY === 'hidden' &&
                          el.scrollHeight > el.clientHeight + 1)))
                      return { text: hud.innerText, routes: routes.length, bottom: routes[0]?.getBoundingClientRect().bottom,
                        overflow: overflows.map(el => el.classList[0]).slice(0, 4) }
                    }""", [count, dead, warnings])
                    required = ["F6", "无尽之刃", "核心三件套"]
                    if dead:
                        required.append("阵亡复盘")
                    if warnings:
                        required += ["穿透不足", "属性溢出"]
                    if count:
                        required.append("针对建议1")
                    if width == 372 and not warnings:
                        required += ["备选装备", "加点"] + [f"针对建议{i+1}" for i in range(count)]
                    missing = [label for label in required if label not in result["text"]]
                    if missing or not result["routes"] or result["overflow"]:
                        failures.append((width, dead, count, warnings, missing, result["bottom"], result["overflow"]))
    assert not failures, failures

    # Resize the same live snapshot. A new IPC tick must not be necessary to
    # restore recommendations, and gold-only updates must not refit the rows.
    page.evaluate("update(3, true, false)")
    page.set_viewport_size({"width": 248, "height": 306})
    page.get_by_text("针对建议3", exact=True).wait_for(state="hidden")
    page.set_viewport_size({"width": 372, "height": 459})
    page.get_by_text("针对建议3", exact=True).wait_for()
    page.get_by_text("备选装备", exact=True).wait_for()
    assert page.evaluate("""async () => {
      const hud = document.querySelector('.hex-hud-shell')
      const live = store('live')
      let changes = 0
      const observer = new MutationObserver(entries => changes += entries.length)
      observer.observe(hud, { subtree: true, attributes: true, attributeFilter: ['hidden'] })
      for (let i = 1; i <= 5; ++i) {
        live.client = { ...live.client, currentGold: 1234 + i }
        await new Promise(requestAnimationFrame)
      }
      observer.disconnect()
      return changes === 0 && hud.innerText.includes('1,239')
    }""")

    # Dynamic augment recommendations compete with enemy counters. The locked
    # first purchase and warning titles must survive in the shortest HUD.
    page.set_viewport_size({"width": 248, "height": 306})
    page.evaluate("""() => {
      const live = store('live')
      update(3, true, true)
      live.client = { ...live.client, buildAdvisories: [...live.client.buildAdvisories,
        { id: 'locked', title: '首件装备', detail: '不可售出，务必留意首件装备要求',
          itemIds: [3031, 3091, 3089], kind: 'destiny_weapon', satisfied: false }] }
    }""")
    page.get_by_text("首件必锁", exact=True).wait_for()
    assert page.locator(".hex-hud-shell").evaluate("""hud =>
      hud.scrollHeight <= hud.clientHeight + 1 && hud.innerText.includes('穿透不足') &&
      hud.innerText.includes('阵亡复盘') && hud.querySelector('.core-route').offsetHeight > 0""")

    page.set_viewport_size({"width": 248, "height": 277})
    page.evaluate("""() => {
      const live = store('live')
      update(3, true, true)
      live.heroBuild = { ...live.heroBuild, core: [] }
    }""")
    page.get_by_text("加点", exact=True).wait_for()
    assert page.locator(".hex-hud-shell").evaluate("hud => hud.scrollHeight <= hud.clientHeight + 1")


if __name__ == "__main__":
    dist = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else Path(__file__).resolve().parents[1] / "dist"
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel="msedge", headless=True)
        errors = []
        for check in (check_main, check_build):
            page = browser.new_page(viewport={"width": 1100, "height": 700}, offline=True)
            page.set_default_timeout(4000)
            page.on("pageerror", lambda error: errors.append(str(error)))
            page.route("**/*", lambda route: route_local(route, dist))
            page.add_init_script(MOCK)
            try:
                check(page)
            except AssertionError as error:
                errors.append((check.__name__, str(error)))
            finally:
                page.close()
        browser.close()
        assert not errors, errors
        print("Main and build layout checks passed")
