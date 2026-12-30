"""Offline startup checks on Windows. Run after pnpm build and cargo fetch.

Requires Python 3.11+, Playwright and Edge. No client, Tauri IPC or user data.
"""
import os
import unittest
from pathlib import Path

from playwright.sync_api import sync_playwright

import window_chrome as chrome


class BootTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if "LEAGUEKIT_DIST" in os.environ:
            chrome.DIST = Path(os.environ["LEAGUEKIT_DIST"]).resolve()
        cls.pw = sync_playwright().start()
        cls.addClassCleanup(cls.pw.stop)
        cls.browser = cls.pw.chromium.launch(channel="msedge", headless=True)
        cls.addClassCleanup(cls.browser.close)

    def setUp(self):
        self.page = self.browser.new_page(viewport={"width": 1100, "height": 700}, offline=True)
        self.addCleanup(self.page.close)
        self.page.set_default_timeout(3000)
        self.page.route("**/*", chrome.route_local)
        self.page.add_init_script(chrome.MOCK + "\n" + chrome.read_drag_script())
        self.shell = self.page.locator("[data-window-boot]")
        self.errors = []
        self.page.on("pageerror", lambda error: self.errors.append(str(error)))

    def open(self, surface="main"):
        self.page.goto(chrome.ORIGIN + "index.html?surface=" + surface, wait_until="domcontentloaded")

    def assert_controls(self):
        page = self.page
        page.mouse.click(500, 23)
        page.mouse.move(400, 23)
        page.mouse.down()
        page.mouse.move(412, 23)
        page.mouse.up()
        page.mouse.dblclick(550, 23)
        self.shell.get_by_role("button", name="最小化").click()
        page.mouse.click(1077, 23)
        self.assertEqual(
            page.evaluate("commands.splice(0)"),
            ["drag", "drag_end", "toggle_maximize", "minimize", "close"],
        )

    def assert_recovered(self):
        self.page.locator(".mac-titlebar").wait_for()
        self.assertEqual(self.shell.count(), 0)
        self.assertEqual(self.page.locator('button[title="隐藏到托盘"]').count(), 1)
        self.assertEqual(self.errors, [])

    def check_failure(self, extension):
        pattern = "**/MainWindow-*." + extension
        self.page.route(pattern, lambda route: route.abort())
        self.open()
        self.shell.get_by_text("主窗口加载失败").wait_for()
        self.assert_controls()
        self.page.unroute(pattern)
        with self.page.expect_navigation(wait_until="domcontentloaded"):
            self.shell.get_by_role("button", name="重新加载").click()
        self.assert_recovered()

    def test_failed_main_script(self):
        self.check_failure("js")

    def test_failed_main_style(self):
        self.check_failure("css")

    def test_stalled_load_and_late_success(self):
        pending = []
        self.page.route("**/MainWindow-*.css", lambda route: pending.append(route))
        self.page.clock.install()
        self.open()
        self.shell.get_by_role("status").wait_for()
        self.assert_controls()
        self.page.clock.fast_forward(9000)
        self.shell.get_by_text("主窗口加载超时").wait_for()
        self.assert_controls()
        self.assertTrue(pending)
        for route in pending:
            chrome.route_local(route)
        self.assert_recovered()

    def test_stalled_script_can_be_reloaded(self):
        pending = []
        pattern = "**/MainWindow-*.js"
        self.page.route(pattern, lambda route: pending.append(route))
        self.page.clock.install()
        self.open()
        self.shell.get_by_role("status").wait_for()
        self.page.clock.fast_forward(9000)
        self.assertTrue(pending)
        self.page.unroute(pattern)
        with self.page.expect_navigation(wait_until="domcontentloaded"):
            self.shell.get_by_role("button", name="重新加载").click()
        for route in pending:
            route.abort()
        self.assert_recovered()

    def check_held_close(self, failure=None, keyboard=False, unrelated_key=False):
        pending = []
        pattern = "**/MainWindow-*." + (failure or "css")
        self.page.route(pattern, lambda route: pending.append(route))
        self.open()
        self.shell.get_by_role("status").wait_for()
        self.assertTrue(pending)
        if keyboard:
            self.shell.get_by_role("button", name="隐藏到托盘").focus()
            self.page.keyboard.down("Space")
        else:
            self.page.mouse.move(1077, 23)
            self.page.mouse.down()
        # Observe the asset failure itself. The shell may defer showing the
        # error until after the click, so waiting for its alert would deadlock.
        self.page.evaluate("""() => {
            addEventListener('vite:preloadError', () => window.mainFailed = true, {once:true})
        }""")
        for route in pending:
            if failure:
                route.abort()
            else:
                chrome.route_local(route)
        self.page.unroute(pattern)
        if failure:
            self.page.wait_for_function("window.mainFailed === true")
        else:
            self.page.wait_for_function("""() => [...document.styleSheets].some(s =>
                s.href?.includes("/MainWindow-"))""")
        if unrelated_key:
            self.page.keyboard.press("Shift")
        self.page.evaluate("() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))")
        self.assertEqual(self.page.evaluate("commands"), [])
        if keyboard:
            self.page.keyboard.up("Space")
        else:
            self.page.mouse.up()
        if failure:
            self.shell.get_by_text("主窗口加载失败").wait_for()
        else:
            self.assert_recovered()
        self.assertEqual(self.page.evaluate("commands"), ["close"])

    def test_late_success_does_not_swallow_pressed_close(self):
        self.check_held_close()

    def test_unrelated_key_release_does_not_finish_pointer_press(self):
        self.check_held_close(unrelated_key=True)

    def test_failed_import_does_not_swallow_pressed_close(self):
        for webview in (False, True):
            if webview:
                self.page.add_init_script("window.chrome.webview = {postMessage() {}}")
            for extension in ("js", "css"):
                with self.subTest(webview=webview, asset=extension):
                    self.check_held_close(extension)

    def test_held_space_activates_original_close_button_once(self):
        for failure in (None, "js"):
            with self.subTest(failure=failure):
                self.check_held_close(failure, keyboard=True, unrelated_key=True)

    def test_missing_release_cannot_hold_startup_forever(self):
        pending = []
        self.page.route("**/MainWindow-*.css", lambda route: pending.append(route))
        self.page.clock.install()
        self.open()
        self.shell.get_by_role("status").wait_for()
        self.page.mouse.move(500, 23)
        self.page.mouse.down()
        for route in pending:
            chrome.route_local(route)
        self.page.wait_for_function("""() => [...document.styleSheets].some(s =>
            s.href?.includes("/MainWindow-"))""")
        self.page.clock.fast_forward(2500)
        self.assert_recovered()
        self.page.mouse.up()

    def test_native_drag_area_excludes_controls(self):
        self.page.add_init_script("window.chrome.webview = {postMessage() {}}")
        self.page.route("**/MainWindow-*.js", lambda route: route.abort())
        self.open()
        self.shell.get_by_text("主窗口加载失败").wait_for()
        bar = self.shell.locator("header")
        self.assertEqual(bar.evaluate("e => getComputedStyle(e).appRegion"), "drag")
        self.assertEqual(
            bar.locator("button").evaluate_all("els => els.map(e => getComputedStyle(e).appRegion)"),
            ["no-drag"] * 3,
        )
        self.page.evaluate("window.failClose = true")
        self.page.mouse.click(1077, 23)
        self.assertEqual(self.page.evaluate("commands"), ["close", "minimize"])

    def test_no_boot_ui_on_overlays(self):
        self.page.clock.install()
        for name in ("draft", "players", "build", "augments", "death"):
            self.open("overlay-" + name)
            self.page.wait_for_function("() => document.querySelector('#app').__vue_app__ != null")
            self.page.clock.fast_forward(500)
            self.assertEqual(self.shell.count(), 0, name)


if __name__ == "__main__":
    unittest.main()
