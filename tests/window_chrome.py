"""Offline titlebar regression on Windows. Run after pnpm build and cargo fetch.
Requires Python 3.11+, Playwright for Python and Microsoft Edge. No real IPC.
"""
import os
import tomllib
from pathlib import Path

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
DIST = Path(os.environ.get("LEAGUEKIT_DIST", ROOT / "dist")).resolve()
ORIGIN = "http://localhost/"


def read_drag_script():
    # Use the Windows listener from the exact Tauri release linked into this app.
    packages = tomllib.loads((ROOT / "src-tauri/Cargo.lock").read_text("utf-8"))["package"]
    version = next(pkg["version"] for pkg in packages if pkg["name"] == "tauri")
    cargo = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    script = next(cargo.glob(f"registry/src/*/tauri-{version}/src/window/scripts/drag.js"))
    return script.read_text("utf-8").replace("__TEMPLATE_os_name__", '"windows"')


def route_local(route):
    url = route.request.url.split("?", 1)[0]
    path = (DIST / url.removeprefix(ORIGIN)).resolve()
    if url.startswith(ORIGIN) and DIST in path.parents and path.is_file():
        types = {".js": "text/javascript", ".css": "text/css", ".html": "text/html"}
        route.fulfill(path=path, content_type=types.get(path.suffix, "application/octet-stream"))
    else:
        route.abort()


MOCK = """
window.commands = []
window.dragDeltas = []
window.savedHotkeys = []
window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} }
window.__TAURI_INTERNALS__ = {
  metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
  transformCallback: () => 1, unregisterCallback() {},
  async invoke(cmd, args) {
    if (cmd === 'save_overlay_layout') savedHotkeys.push(args.config.toggleSideHotkey)
    if (cmd === 'get_hotkey_status') return {revision: 1, sideBound: true, sideCombo: 'F6'}
    if (cmd === 'lookup_summoner') {
      const [gameName, tagLine] = args.query.split('#')
      return { puuid: args.query, gameName, tagLine, profileIconId: 0, summonerLevel: 100 }
    }
    if (cmd === 'main_window_action' || cmd.startsWith('plugin:window|')) {
      const action = cmd === 'main_window_action' ? args.action : cmd.split('|')[1]
      const phase = args.delta?.phase
      commands.push(action === 'drag' && phase && phase !== 'move' ? 'drag_' + phase : action)
      if (action === 'drag') {
        dragDeltas.push(args.delta)
        if (window.delayDrag) {
          window.delayDrag = false
          await new Promise(resolve => window.completeDrag = resolve)
        }
      }
      if (action === 'close' && window.failClose) throw new Error('close unavailable')
      if (action === 'minimize' && window.failMinimize) throw new Error('minimize unavailable')
    }
    if (cmd === 'get_connection_snapshot') return {
      connected: true, phase: 'Lobby', source: 'lockfile', sgpReady: true,
      summoner: { puuid: 'self', gameName: '本地测试', tagLine: '0001', profileIconId: 0 }
    }
    return null
  }
}
"""


def open_main(page, *, webview=False):
    page.set_default_timeout(4000)
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.route("**/*", route_local)
    page.add_init_script(MOCK + "\n" + read_drag_script())
    if webview:
        # Headless Edge has the CSS engine but no actual Win32 caption hit test.
        page.add_init_script("window.chrome.webview = {postMessage() {}}")
    page.goto(ORIGIN + "index.html?surface=main")
    page.get_by_text("年度报告", exact=True).wait_for()
    page.evaluate("""() => {
      const provides = document.querySelector('#app').__vue_app__._context.provides
      const pinia = Reflect.ownKeys(provides).map(key => provides[key]).find(v => v?._s)
      window.appStore = pinia._s.get('app')
    }""")
    return errors


def test_legacy_anchor(page):
    errors = open_main(page)
    # The grip occupies only a small fraction of the titlebar. The backend
    # needs the *window* fraction and vertical offset before it restores.
    session = page.context.new_cdp_session(page)
    previous = 0
    for reload in (False, True):
        if reload:
            page.reload()
        box = page.get_by_title("拖动窗口，双击最大化或还原", exact=True).bounding_box()
        x, y = int(box["x"] + box["width"] / 2), int(box["y"] + box["height"] / 2)
        # Unlike mouse.up(), CDP can supply a distinct release coordinate
        # without dispatching an extra move first.
        for event, dx, dy in [("mousePressed", 0, 0), ("mouseMoved", -9, 4), ("mouseReleased", -37, 19)]:
            session.send("Input.dispatchMouseEvent", {
                "type": event, "x": x + dx, "y": y + dy, "button": "left",
                "buttons": int(event != "mouseReleased"), "clickCount": 1,
            })
        updates = page.evaluate("dragDeltas")
        assert updates and all((d.get("anchorX"), d.get("anchorY")) == (x / 1100, y)
                               for d in updates), ("missing press anchor", x / 1100, y, updates)
        assert [(d["x"], d["y"]) for d in updates] == [(-9, 4), (-37, 19)], updates
        assert previous < updates[0]["gesture"] == updates[1]["gesture"]
        previous = updates[0]["gesture"]
    session.detach()
    assert not errors, errors


def test_legacy_release(page):
    errors = open_main(page)
    box = page.get_by_title("拖动窗口，双击最大化或还原", exact=True).bounding_box()
    x, y = int(box["x"] + box["width"] / 2), int(box["y"] + box["height"] / 2)

    def start_slow_drag():
        page.evaluate("""() => {
            window.delayDrag = true
            addEventListener('pointerdown', e => window.dragPointerId = e.pointerId, {once:true})
        }""")
        page.mouse.move(x, y)
        page.mouse.down()
        for dx, dy in [(5, 0), (55, 0), (245, 240)]:
            page.mouse.move(x + dx, y + dy)

    def finish_old_ipc():
        page.evaluate("window.completeDrag()")
        page.evaluate("() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))")

    start_slow_drag()
    page.mouse.up()
    # A delayed IPC reply must not delay the endpoint or cause it to be sent
    # a second time while X is pressed. Coordinates are relative to the press.
    updates = page.evaluate("dragDeltas")
    assert [(d["x"], d["y"]) for d in updates] == [(5, 0), (245, 240)], updates
    first, end = updates
    assert first["phase"] == "move" and end["phase"] == "end"
    assert first["gesture"] == end["gesture"] and first["sequence"] < end["sequence"]
    page.mouse.move(1077, 23)
    page.mouse.down()
    finish_old_ipc()
    page.mouse.up()
    assert page.evaluate("dragDeltas.splice(0)") == updates
    assert page.evaluate("commands.splice(0)") == ["drag", "drag_end", "close"]

    for reason in ("escape", "switch modal", "blur", "pointercancel"):
        start_slow_drag()
        if reason == "escape":
            page.keyboard.press("Escape")
        elif reason == "switch modal":
            page.evaluate("appStore.updateModalOpen = true")
        elif reason == "blur":
            page.evaluate("window.dispatchEvent(new Event('blur'))")
        else:
            page.evaluate("window.dispatchEvent(new PointerEvent('pointercancel', {pointerId: dragPointerId}))")
        page.mouse.up()
        page.evaluate("appStore.updateModalOpen = false")
        finish_old_ipc()
        updates = page.evaluate("dragDeltas.splice(0)")
        assert [d["phase"] for d in updates] == ["move", "cancel"], (reason, updates)
        first, cancel = updates
        assert end["gesture"] < first["gesture"] == cancel["gesture"]
        assert first["sequence"] < cancel["sequence"]
        end = cancel
        page.mouse.click(1077, 23)
        assert page.evaluate("commands.splice(0)") == ["drag", "drag_cancel", "close"]
    assert not errors, errors


def test_gestures(page, native):
    errors = open_main(page, webview=native)
    page.evaluate("appStore.updateInfo = {updateAvailable:true, latestVersion:'1.10.1'}")
    grip = page.get_by_title("拖动窗口，双击最大化或还原", exact=True)
    bar = page.locator(".mac-titlebar")
    box = grip.bounding_box()
    x, y = box["x"] + box["width"] / 2, box["y"] + box["height"] / 2

    def expect(label, *wanted):
        actual = page.evaluate("commands.splice(0)")
        assert actual == list(wanted), (label, actual, wanted)

    if native:
        assert grip.evaluate("e => getComputedStyle(e).appRegion") == "drag"
        for item in [bar.get_by_title("隐藏到托盘"), bar.get_by_title("最小化"),
                     bar.get_by_title("最大化 / 还原"), bar.locator("input"),
                     bar.locator("[aria-current=true] button"), bar.get_by_title("刷新客户端状态")]:
            assert item.evaluate("e => getComputedStyle(e).appRegion") == "no-drag"
    else:
        assert grip.evaluate("e => getComputedStyle(e).appRegion") != "drag"

    for button in [page.get_by_title("查看更新日志与版本记录", exact=True).first,
                   bar.locator('button[title^="发现新版本"]')]:
        # First click opens a modal and used to expose a drag region at the
        # same coordinates. The second click must not maximize the window.
        b = button.bounding_box()
        button.dblclick()
        page.get_by_role("dialog").wait_for()
        expect("double click on a changing control")
        if native:
            assert page.evaluate("""([x, y]) => [...document.querySelectorAll('[data-window-drag], button')].some(el => {
                const r = el.getBoundingClientRect()
                return r.left <= x && x < r.right && r.top <= y && y < r.bottom &&
                       getComputedStyle(el).appRegion === 'no-drag'
            })""", [b["x"] + b["width"] / 2, b["y"] + b["height"] / 2])
        page.keyboard.press("Escape")
        page.get_by_role("dialog").wait_for(state="hidden")

    if native:
        grip.dblclick()
        page.mouse.move(x, y)
        page.mouse.down()
        page.mouse.move(x + 8, y)
        page.mouse.up()
        expect("WebView2 gestures never dispatch duplicate IPC")
    else:
        page.mouse.click(x, y)
        page.mouse.down(click_count=2)
        page.mouse.move(x + 9, y)
        page.mouse.up(click_count=2)
        expect("second press became a drag", "drag", "drag_end")
        assert [(d["phase"], d["x"], d["y"]) for d in page.evaluate("dragDeltas.splice(0)")] == [
            ("move", 9, 0), ("end", 9, 0),
        ]
        for reason in ("escape", "switch modal", "blur", "release"):
            page.mouse.move(x, y)
            page.mouse.down()
            if reason == "escape":
                page.keyboard.press("Escape")
            elif reason == "switch modal":
                page.evaluate("appStore.updateModalOpen = true")
            elif reason == "blur":
                page.evaluate("window.dispatchEvent(new Event('blur'))")
            else:
                page.mouse.up()
            page.mouse.move(x + 12, y)
            page.mouse.up()
            expect(reason + " cancels pending press")
            page.evaluate("appStore.updateModalOpen = false")
        grip.dblclick()
        expect("next double click still works", "toggle_maximize")
        page.get_by_role("button", name="设置", exact=True).first.click()
        page.locator("main").get_by_role("button", name="F6", exact=True).first.click()
        page.get_by_text("请按键 (Esc 取消)…", exact=True).wait_for()
        grip.click()
        page.get_by_text("请按键 (Esc 取消)…", exact=True).wait_for(state="hidden")
        page.locator("main").get_by_role("button", name="F6", exact=True).first.click()
        page.keyboard.press("Alt+F4")
        page.get_by_text("请按键 (Esc 取消)…", exact=True).wait_for(state="hidden")
        assert page.evaluate("savedHotkeys") == []
    page.get_by_title("隐藏到托盘", exact=True).click()
    expect("normal X after gestures", "close")
    assert not errors, errors


def test_titlebar(page):
    errors = open_main(page)

    def expect(label, *wanted):
        actual = page.evaluate("commands.splice(0)")
        assert actual == list(wanted), (label, actual, wanted)

    def drag(label, x, y):
        page.mouse.move(x, y)
        page.mouse.down()
        page.mouse.move(x + 1, y + 1)
        expect(label + " tiny movement")
        page.mouse.move(x + 9, y)
        page.mouse.up()
        expect(label, "drag", "drag_end")

    def check_chrome(label):
        # Use hit testing, not locator.click(), so a modal covering X fails the test.
        position = page.evaluate("""() => {
          let width = 0, best = 0, center = 0
          for (let x = 180; x < innerWidth - 120; x++) {
            const el = document.elementFromPoint(x, 23)
            const region = el.closest('[data-window-drag]')
            const canDrag = region && region.dataset.windowDrag !== 'false'
              && (region === el || region.dataset.windowDrag === 'deep')
              && !el.closest('button, input, form, [data-no-drag]')
            width = canDrag ? width + 1 : 0
            if (width > best) { best = width; center = x - width / 2 }
          }
          return { width: best, center, closeX: innerWidth - 18 }
        }""")
        assert position["width"] >= 64, (label, position)
        page.mouse.click(position["center"], 23)
        expect(label + " short click")
        drag(label, position["center"], 23)
        drag(label + " repeat", position["center"], 23)
        page.mouse.click(position["closeX"], 23)
        expect(label, "close")

    check_chrome("normal")
    single_tab = page.locator(".mac-titlebar [aria-current=true]")
    assert single_tab.evaluate("t => t.parentElement.clientWidth - t.clientWidth < 12"), "unused tab area"
    logo = page.get_by_text("LEAGUEKIT", exact=True).first.bounding_box()
    drag("brand", logo["x"] + 8, logo["y"] + 4)
    page.get_by_title("拖动窗口，双击最大化或还原", exact=True).dblclick()
    expect("maximize once", "toggle_maximize")
    page.locator('input[placeholder*="搜索"]').first.click()
    page.locator('button[title="收起导航"]').click()
    page.locator('button[title="展开导航"]').click()
    expect("interactive controls")
    page.locator('button[title="最小化"]').click()
    expect("minimize", "minimize")
    page.locator('button[title="最大化 / 还原"]').click()
    expect("maximize", "toggle_maximize")

    search = page.locator('input[placeholder*="搜索"]').first
    for i in (1, 2):
        name = f"长名字测试玩家{i}"
        search.fill(name + "#0001")
        search.press("Enter")
        page.locator(".mac-titlebar").get_by_text(name, exact=True).wait_for()
    page.wait_for_function("""() => {
      const active = document.querySelector('.mac-titlebar [aria-current="true"]')
      if (!active) return false
      const strip = active.parentElement.getBoundingClientRect()
      const rect = active.getBoundingClientRect()
      return active.textContent.includes('玩家2') && rect.left >= strip.left &&
        rect.right <= strip.right && active.querySelector('[title="关闭标签"]')
    }""")
    # An earlier tab can grow after a late name lookup without resizing either
    # the strip or the active tab. Its close hitbox must stay on screen.
    page.evaluate("""() => {
      const provides = document.querySelector('#app').__vue_app__._context.provides
      const pinia = Reflect.ownKeys(provides).map(key => provides[key]).find(v => v?._s)
      const tabs = pinia._s.get('matches').tabs
      tabs[0].gameName = '用户昵称在激活其他玩家后补全'
      tabs[1].gameName = '另外一个很长的玩家名字'
    }""")
    page.wait_for_function("""() => {
      const close = document.querySelector('.mac-titlebar [aria-current="true"] [title="关闭标签"]')
      const rect = close.getBoundingClientRect()
      return document.elementFromPoint(rect.x + rect.width/2, rect.y + rect.height/2)?.closest('button') === close
    }""")
    page.locator('.mac-titlebar [aria-current="true"] [title="关闭标签"]').click()
    page.locator('.mac-titlebar [aria-current="true"] [title="关闭标签"]').click()
    expect("search and close active tabs")

    page.evaluate("""() => {
      const provides = document.querySelector('#app').__vue_app__._context.provides
      const pinia = Reflect.ownKeys(provides).map(key => provides[key]).find(v => v?._s)
      const tabs = pinia._s.get('matches').tabs
      for (let i = 1; i <= 8; i++) {
        tabs.push({ ...tabs[0], gameName: '长名字测试玩家' + i, puuid: 'mock' + i, isSelf: false })
      }
    }""")
    check_chrome("crowded tabs")
    page.evaluate("""() => {
      appStore.hotkeyStatus = { riotElevated: true, selfElevated: false,
        sideBound: true, sideCombo: 'Ctrl+Alt+Shift+NumpadSubtract' }
      appStore.windowMode = { found: true, overlayCompatible: false }
      appStore.updateInfo = { updateAvailable: true, latestVersion: '1.10.1' }
    }""")
    for width in (1100, 1280, 1438, 1450, 1500):
        page.set_viewport_size({"width": width, "height": 700})
        check_chrome("all warnings at " + str(width))
        page.locator('.mac-titlebar input').focus()
        page.evaluate("() => Promise.all(document.querySelector('.mac-titlebar input').getAnimations().map(a => a.finished))")
        assert page.evaluate("""() => {
          const header = document.querySelector('.mac-titlebar')
          const tabList = header.querySelector('[data-window-drag="false"]')
          const tools = header.querySelector('[title="刷新客户端状态"]').parentElement
          const search = header.querySelector('input')
          return tabList.clientWidth >= 64 && search.getBoundingClientRect().right <=
            search.closest('form').parentElement.getBoundingClientRect().right + 1 &&
            tools.clientWidth >= tools.scrollWidth && tools.scrollHeight <= header.clientHeight
        }"""), width
    page.set_viewport_size({"width": 1100, "height": 700})
    page.locator('button[title="查看更新日志与版本记录"]').first.click()
    page.get_by_role("dialog").wait_for()
    check_chrome("update modal")
    page.evaluate("appStore.updateInstalling = true")
    page.keyboard.press("Escape")
    assert page.get_by_role("dialog").is_visible()
    check_chrome("during update")
    page.evaluate("appStore.updateInstalling = false")
    page.keyboard.press("Escape")
    # Pause the first dynamic import, cancel, then finish it late.
    pending = []
    page.route("**/AnnualReportModal-*.js", lambda route: pending.append(route))
    page.get_by_text("年度报告", exact=True).click()
    page.get_by_role("button", name="取消加载").wait_for()
    check_chrome("annual loading")
    page.keyboard.press("Escape")
    page.locator("main:not([inert])").wait_for()
    assert pending
    page.get_by_text("年度报告", exact=True).click()
    page.get_by_role("button", name="取消加载").click()
    page.locator("main:not([inert])").wait_for()
    # Retry while the same script is still pending. Let the real timeout fire.
    page.get_by_text("年度报告", exact=True).click()
    page.get_by_role("button", name="取消加载").wait_for()
    page.get_by_text("年度报告加载失败，请重试", exact=True).wait_for(timeout=16000)
    page.locator("main:not([inert])").wait_for()
    page.unroute("**/AnnualReportModal-*.js")
    for route in pending:
        route_local(route)
    page.locator('button[title="收起导航"]').click()
    page.locator('button[title="展开导航"]').click()
    assert not page.locator('[title="关闭年度报告"]').count()
    page.get_by_text("年度报告", exact=True).click()
    page.locator('[title="关闭年度报告"]').wait_for()
    check_chrome("annual modal")
    page.locator('[title="关闭年度报告"]').click()
    page.evaluate("window.failClose = true")
    page.locator('button[title="隐藏到托盘"]').click()
    page.wait_for_function("commands.includes('minimize')")
    expect("close fallback", "close", "minimize")
    page.evaluate("window.failMinimize = true")
    page.locator('button[title="隐藏到托盘"]').click()
    page.get_by_text("窗口操作失败，请重试或使用托盘菜单", exact=True).wait_for()
    expect("control error reported", "close", "minimize")
    assert not errors, errors


if __name__ == "__main__":
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel="msedge", headless=True)
        for test in (test_legacy_release, test_legacy_anchor):
            page = browser.new_page(viewport={"width": 1100, "height": 700}, offline=True)
            test(page)
            page.close()
        for native in (False, True):
            page = browser.new_page(viewport={"width": 1100, "height": 700}, offline=True)
            test_gestures(page, native)
            page.close()
        test_titlebar(browser.new_page(viewport={"width": 1100, "height": 700}, offline=True))
        browser.close()
        print("Window chrome checks passed")
