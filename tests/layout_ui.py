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
  items: [1,2,3,4,5,6,7], augments: [1, 2, 3, 4, 5, 6], finalScore: 8.1, win: true }
const match = { gameId: 123, queueId: 2400, gameCreationMs: 1, gameDurationSec: 1200, me,
  participants: [me, { ...me, puuid: 'ally', gameName: '队友', kills: 34, assists: 12, augments: [1, 2, 3, 4, 5] }] }
window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} }
window.__TAURI_INTERNALS__ = {
  metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
  transformCallback: () => 1, unregisterCallback() {},
  async invoke(cmd, args) {
    if (cmd === 'get_overlay_layout' && window.testSideCombo) return {
      build: { enabled: true }, toggleSideHotkey: window.testSideCombo,
      hotkeyStatus: { sideBound: true, sideCombo: window.testSideCombo }
    }
    if (cmd === 'get_live_client_snapshot') return window.store('live')?.client
    if (cmd === 'get_hex_data' && window.retryCatalog) return window.retryCatalog
    if (cmd === 'correct_live_augments') {
      const live = window.store('live')
      if (args.revision !== live.client.augmentRevision) throw '本局强化已更新，请重新核对'
      if (window.holdSave) await new Promise(resolve => {window.releaseSave = resolve})
      const remaining = live.client.pendingGrants[0]?.remaining - args.grants.length
      const pending = remaining > 0 && !args.ignoredSources.includes(1243)
      live.client = {...live.client, pickedAugments: args.ids, augmentRevision: args.revision + 1,
        pendingGrants: pending ? [{sourceId: 1243, remaining}] : [],
        pendingTransmutes: pending ? [1243] : []}
      live.augmentStatus = {...live.augmentStatus, liveSequence: live.augmentStatus.liveSequence + 1,
        hasPending: pending, pendingAugmentCount: pending ? remaining : 0}
      window.correction = args
      return
    }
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
    loadout = page.locator(".match-summary .loadout")
    assert loadout.locator(".rounded-full.gear-slot").count() == 6, loadout.inner_html()[-250:]
    assert loadout.evaluate("el => el.scrollWidth <= el.clientWidth + 1")
    assert page.locator("[data-match-augments]").evaluate_all(
        "els => els.map(el => el.querySelectorAll('[title]').length)") == [6, 5]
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
      const cards = [[1,'测试强化1'],[2,'测试强化2'],[3,'测试强化3'],[4,'测试强化4'],
        [5,'第五张卡'],[1048,'珠光护手'],[3123,'珠光手镯'],[3049,'装甲冲击'],
        [1243,'质变：混沌'],[3176,'GoH_PentakillAug_Generic_BlankName']]
      matches.hexData = { ...matches.hexData, catalog: Object.fromEntries(
        cards.map(([id,name]) => [id,{ id, name, nameEn: '', level: 'kGold' }])) }
      live.client = { ...live.client, connected: true, pickedAugments: [1,2,3],
        pendingTransmutes: [1243], pendingGrants: [{sourceId:1243, remaining:2}],
        canCorrectAugments: true, augmentRevision: 7 }
      live.augmentStatus = {liveSequence:1, canCorrectAugments:false, hasPending:false}
      live.game = { ...live.game, phase: 'InProgress',
        queueId: null, queueFilter: 'all',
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
    def button(name):
        return page.get_by_role("button", name=name, exact=True)

    opener = button("校正本局强化")
    assert opener.count() == 0
    page.evaluate("""store('live').augmentStatus = {
      liveSequence:2, canCorrectAugments:true, hasPending:true, pendingAugmentCount:2}""")
    assert "待补 2 个" in opener.inner_text()
    opener.click()
    search = page.get_by_role("searchbox", name="搜索强化")
    search.wait_for()
    assert search.evaluate("el => document.activeElement === el")
    assert button("保存强化").is_disabled()
    assert not button("添加质变：混沌").count() and not button("添加GoH_PentakillAug_Generic_BlankName").count()
    search.fill("珠光")
    search.press("Enter")
    assert button("添加珠光护手").is_visible() and button("添加珠光手镯").is_visible()
    search.fill("zghs")
    button("添加珠光护手").wait_for()
    search.dispatch_event("keydown", {"key": "Enter", "isComposing": True})
    assert button("添加珠光护手").is_visible()
    search.press("Enter")
    button("移除珠光护手").wait_for()
    assert search.evaluate("el => document.activeElement === el && !el.value")
    # New OCR info invalidates the old draft. The second read must use its revision and IDs.
    page.evaluate("""() => {
      const live = store('live')
      live.client = {...live.client, pickedAugments:[1,2,3,4], augmentRevision:8}
    }""")
    button("保存强化").click()
    button("重新读取").click()
    button("移除测试强化4").wait_for()
    search.fill("法爆")
    search.press("Enter")
    button("移除珠光护手").wait_for()
    page.evaluate("window.holdSave = true")
    button("保存强化").click()
    page.wait_for_function("() => window.releaseSave")
    assert opener.is_disabled() and button("取消").is_disabled()
    page.evaluate("window.holdSave = false; window.releaseSave()")
    page.wait_for_function("() => window.correction")
    assert page.evaluate("window.correction") == {"revision": 8, "ids": [1,2,3,4,1048],
        "grants": [{"sourceId": 1243, "id": 1048}], "ignoredSources": []}
    assert "待补 1 个" in opener.inner_text()
    opener.click()
    button("移除珠光护手").wait_for()
    page.evaluate("""() => {
      const matches = store('matches')
      window.retryCatalog = matches.hexData
      matches.hexData = {...matches.hexData, catalog:{}}
    }""")
    button("重试目录").click()
    button("添加装甲冲击").wait_for()
    search.fill("zjcj")
    button("添加装甲冲击").click()
    assert button("添加第五张卡").is_disabled()
    button("保存强化").click()
    page.wait_for_function("() => window.correction?.revision === 9")
    assert page.evaluate("window.correction.ids") == [1,2,3,4,1048,3049]
    assert "待补" not in opener.inner_text()
    opener.click()
    button("移除装甲冲击").wait_for()
    assert button("保存强化").is_disabled()
    button("取消").click()

    # A map reward must not implicitly finish a pending transmute. Ignoring a
    # false positive is a separate, reversible action until the user saves.
    page.evaluate("""() => {
      const live = store('live')
      live.client = {...live.client, pickedAugments:[1,2,3], augmentRevision:11,
        pendingTransmutes:[1243], pendingGrants:[{sourceId:1243,remaining:2}]}
      live.augmentStatus = {...live.augmentStatus, liveSequence:12, hasPending:true, pendingAugmentCount:2}
    }""")
    opener.click()
    page.get_by_role("combobox", name="补录来源").select_option("other")
    button("添加第五张卡").click()
    button("保存强化").click()
    page.wait_for_function("() => window.correction?.revision === 11")
    assert page.evaluate("window.correction.grants") == []
    assert "待补 2 个" in opener.inner_text()
    opener.click()
    button("忽略质变：混沌").click()
    button("撤销忽略质变：混沌").click()
    assert button("保存强化").is_disabled()
    button("忽略质变：混沌").click()
    button("保存强化").click()
    page.wait_for_function("() => window.correction?.revision === 12")
    assert page.evaluate("window.correction.ignoredSources") == [1243]
    assert "待补" not in opener.inner_text()


BUILD = """
() => {
  const live = store('live')
  const matches = store('matches')
  matches.ddragon = { ...matches.ddragon, champions: { 1: {
    name: '弗雷尔卓德之心', iconUrl: 'data:image/svg+xml,<svg xmlns="http://www.w3.org/2000/svg"/>'
  } } }
  const row = (...itemIds) => ({ itemIds, winRate: 0.523, pickRate: 0.333 })
  live.heroBuild = {
    championId: 1, skills: [{ qwe: ['Q', 'W', 'E'], winRate: 0.53 }],
    starter: [row(1055, 2003)], boots: [row(3006), row(3009)], firstItems: [],
    core: [row(3031, 3036, 3091), row(3031, 3089, 3091)],
    situational: [row(3508, 3089, 3072, 3135, 3179, 6695)]
  }
  window.update = (count, isDead, warnings) => {
    live.client = { ...live.client, connected: true, activeChampionId: 1, currentGold: 1234, isDead,
      pickedAugments: [1, 2, 0, 3, 4, 5, 5, 6],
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
  window.lockFirst = () => {
    live.client = { ...live.client, buildAdvisories: [...live.client.buildAdvisories,
      { id: 'locked', title: '首件装备', detail: '不可售出，务必留意首件装备要求',
        itemIds: [3031, 3091, 3089], kind: 'destiny_weapon', satisfied: false }] }
  }
  update(3, false, false)
}
"""


def check_build(page):
    sizes = [(248, 306), (298, 367), (310, 383), (372, 459)]
    page.goto(ORIGIN + "index.html?surface=overlay-build")
    page.evaluate(BUILD)
    page.get_by_text("F6", exact=True).wait_for()
    failures = []
    for width, height in sizes:
        page.set_viewport_size({"width": width, "height": height})
        badges = page.locator("[data-picked-augment]:visible")
        assert badges.count() == 6, (width, badges.count())
        assert badges.evaluate_all("els => els.every(e => e.getBoundingClientRect().right <= innerWidth)")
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
    page.evaluate("() => { update(3, true, true); lockFirst() }")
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

    # A click-through HUD cannot rely on tooltips. Verify the whole header,
    # including hotkey text, with both a partial and a full set of augments.
    page.add_init_script("window.testSideCombo = sessionStorage.getItem('testSideCombo')")
    for combo in ("F6", "Ctrl+Alt+Shift+Numpad1", "Ctrl+Alt+Shift+NumpadSubtract"):
        page.evaluate("key => sessionStorage.setItem('testSideCombo', key)", combo)
        page.reload()
        page.evaluate(BUILD)
        page.get_by_text(combo, exact=True).wait_for()
        for width, height in sizes:
            page.set_viewport_size({"width": width, "height": height})
            for picked, pending, counters, locked in [
                (4, 0, 3, False), (4, 2, 3, False), (5, 1, 3, False),
                (6, None, 3, True), (6, 1, 0, True), (6, 0, 3, True)
            ]:
                result = page.evaluate("""async ([picked, pending, counters, locked]) => {
                  update(counters, true, true)
                  if (locked) lockFirst()
                  const live = store('live')
                  live.client = { ...live.client, pickedAugments: [1,2,3,4,5,6].slice(0, picked),
                    pendingTransmutes: pending === 0 ? [] : [1243], pendingAugmentCount: pending }
                  await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))
                  const hud = document.querySelector('.hex-hud-shell')
                  const header = hud.querySelector('header')
                  const bounds = header.getBoundingClientRect()
                  const clipped = [...header.querySelectorAll('*')].filter(el => {
                    const box = el.getBoundingClientRect()
                    return box.width && (box.left < bounds.left - 1 || box.right > bounds.right + 1 ||
                      (!el.classList.contains('truncate') && el.scrollWidth > el.clientWidth + 1))
                  })
                  return { text: hud.innerText, status: header.querySelector('[role=status]')?.innerText || '',
                    badges: [...header.querySelectorAll('[data-picked-augment]')].filter(el => el.offsetWidth).length,
                    clipped: clipped.map(el => el.textContent),
                    fits: hud.scrollHeight <= hud.clientHeight + 1 && hud.scrollWidth <= hud.clientWidth + 1 &&
                      hud.querySelector('.core-route').offsetHeight > 0 }
                }""", [picked, pending, counters, locked])
                required = [combo, "显隐侧栏", "无尽之刃", "阵亡复盘", "穿透不足", "属性溢出",
                            "首件必锁" if locked else "针对建议1"]
                missing = [label for label in required if label not in result["text"]]
                label = f"质变待补 {pending} 个" if pending else "质变待补"
                expected = f"{label} 本局 → 校正强化" if pending != 0 else ""
                if " ".join(result["status"].split()) != expected:
                    missing.append((expected, result["status"]))
                if missing or result["badges"] != picked or result["clipped"] or not result["fits"]:
                    failures.append((combo, width, picked, pending, missing, result["clipped"], result["fits"]))
    assert not failures, failures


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
