"""Run fullscreen Brave and translate Rectangle's local navigation commands."""
import json
import os
from pathlib import Path
import select
import signal
import time
from urllib.parse import urlencode, urlsplit


BINARY = "/opt/brave.com/brave/brave"
NAVIGATION = Path("/tmp/rectangle-navigation")
PROFILE = Path("/tmp/profile/brave")
CACHE = Path("/tmp/brave-cache")
LIMIT = 8 * 1024 * 1024


class ProtocolError(Exception):
    pass


class CommandRejected(ProtocolError):
    """A DevTools command returned an error over a working connection."""


class BrowserPipe:
    def __init__(self, arguments):
        browser_read, self.write = os.pipe()
        self.read, browser_write = os.pipe()
        try:
            # Chromium's private DevTools transport uses inherited FDs 3 and 4.
            self.pid = os.posix_spawnp(
                arguments[0], arguments, os.environ,
                file_actions=[
                    (os.POSIX_SPAWN_DUP2, browser_read, 3),
                    (os.POSIX_SPAWN_DUP2, browser_write, 4),
                ],
            )
        finally:
            os.close(browser_read)
            os.close(browser_write)
        self.sequence = 0
        self.buffer = bytearray()

    def send(self, method, params=None, session=None):
        self.sequence += 1
        command = {"id": self.sequence, "method": method}
        if params is not None:
            command["params"] = params
        if session is not None:
            command["sessionId"] = session
        pending = memoryview(json.dumps(command).encode() + b"\x00")
        while pending:
            pending = pending[os.write(self.write, pending):]
        return self.sequence

    def request(self, method, params=None, session=None, *, timeout=5):
        sequence = self.send(method, params, session)
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            end = self.buffer.find(0)
            if end == -1:
                if len(self.buffer) > LIMIT:
                    raise ProtocolError("Brave returned too much navigation data.")
                if not select.select([self.read], [], [], max(0, deadline - time.monotonic()))[0]:
                    break
                if not (data := os.read(self.read, 65536)):
                    raise EOFError("Brave closed its navigation channel.")
                self.buffer.extend(data)
                continue
            message = json.loads(self.buffer[:end])
            del self.buffer[:end + 1]
            # Navigation commands can reply after a later status request.
            if message.get("id") == sequence:
                if "error" in message:
                    raise CommandRejected(message["error"]["message"])
                return message["result"]
        raise TimeoutError(f"Brave did not answer {method}.")

    def close(self, graceful):
        os.close(self.write)
        os.close(self.read)
        if not graceful:
            try:
                os.kill(self.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
        os.waitpid(self.pid, 0)


class Navigation:
    def __init__(self, browser, theme):
        self.browser = browser
        self.theme = theme
        self.sessions = {}
        self.active = None
        self.previous = None

    def detach(self, page):
        if (session := self.sessions.pop(page, None)) is not None:
            self.browser.send("Target.detachFromTarget", {"sessionId": session})

    def attach(self, page):
        try:
            window = self.browser.request("Browser.getWindowForTarget", {"targetId": page})
            if window["bounds"]["windowState"] != "fullscreen":
                self.browser.request("Browser.setWindowBounds", {
                    "windowId": window["windowId"], "bounds": {"windowState": "fullscreen"},
                })
            self.sessions[page] = self.browser.request("Target.attachToTarget", {
                "targetId": page, "flatten": True,
            })["sessionId"]
        except CommandRejected:
            # The page can disappear between listing it and attaching to it.
            return
        if self.theme:
            try:
                self.request_page(page, "Emulation.setEmulatedMedia", {
                    "features": [{"name": "prefers-color-scheme", "value": self.theme}],
                })
            except TimeoutError:
                self.detach(page)
                raise

    def request_page(self, page, method, params=None, *, timeout=5):
        try:
            return self.browser.request(method, params, self.sessions[page], timeout=timeout)
        except CommandRejected:
            # A navigation can temporarily detach a renderer while the page ID stays the same.
            # Try a fresh attachment on the next poll and leave other pages connected.
            self.detach(page)
            return None

    def page(self):
        targets = self.browser.request("Target.getTargets")["targetInfos"]
        pages = [target["targetId"] for target in targets if target["type"] == "page"
                 and not target.get("subtype") and not target["url"].startswith("devtools://")]
        for stale in self.sessions.keys() - set(pages):
            self.detach(stale)
        for page in pages:
            if page not in self.sessions:
                self.attach(page)
        if len(self.sessions) > 1:
            for page in pages:
                if page not in self.sessions:
                    continue
                try:
                    result = self.request_page(page, "Runtime.evaluate", {
                        "expression": "document.visibilityState === 'visible' && document.hasFocus()",
                        "returnByValue": True,
                    }, timeout=0.35)
                except TimeoutError:
                    continue
                if result is not None and result["result"].get("value") is True:
                    self.active = page
                    break
        if self.active not in self.sessions:
            self.active = next(iter(self.sessions), None)
        return self.active

    def tick(self, page):
        state = self.request_page(page, "Page.getNavigationHistory")
        if state is None:
            return
        session = self.sessions[page]
        index = state["currentIndex"]
        entries = state["entries"]
        url = entries[index]["url"] if 0 <= index < len(entries) else ""
        if not web_address(url) or len(url.encode()) > 4096:
            url = ""
        status = f"{int(index > 0)}{int(index + 1 < len(entries))} {url}\n"
        if status != self.previous:
            temporary = NAVIGATION / "state.tmp"
            temporary.write_text(status)
            temporary.replace(NAVIGATION / "state")
            self.previous = status
        command = NAVIGATION / "command"
        try:
            data = command.read_bytes()
        except FileNotFoundError:
            return
        command.unlink()
        request = json.loads(data)
        action = request.get("action")
        # Chrome may wait for the site's response before acknowledging navigation.
        # Keep servicing commands and display state while the browser loads the page.
        if action == "navigate" and web_address(request.get("url")):
            self.browser.send("Page.navigate", {"url": request["url"]}, session)
        elif action == "reload":
            self.browser.send("Page.reload", session=session)
        elif action in ("back", "forward"):
            position = index + (-1 if action == "back" else 1)
            if 0 <= position < len(entries):
                self.browser.send("Page.navigateToHistoryEntry", {
                    "entryId": entries[position]["id"],
                }, session)


def web_address(url):
    if not isinstance(url, str) or not url or any(ord(c) < 32 or ord(c) == 127 for c in url):
        return False
    try:
        parsed = urlsplit(url)
        return parsed.scheme in ("http", "https") and bool(parsed.hostname) and parsed.username is None
    except ValueError:
        return False


def initialize_profile():
    # The fullscreen first run should show the page without the Brave onboarding banner or sidebar.
    defaults = {
        PROFILE / "Local State": {"brave": {"p3a": {"enabled": False, "notice_acknowledged": True}}},
        PROFILE / "Default/Preferences": {"brave": {"sidebar": {"sidebar_show_option": 3}}},
    }
    for path, data in defaults.items():
        path.parent.mkdir(parents=True, exist_ok=True)
        try:
            with path.open("x") as stream:
                json.dump(data, stream)
        except FileExistsError:
            pass


def run():
    theme = os.environ.get("RECTANGLE_WEBSITE_THEME", "")
    if theme not in ("", "light", "dark"):
        raise ValueError("Invalid Rectangle website theme.")
    page = os.environ.get("RECTANGLE_STARTUP_PAGE", "")
    query = os.environ.get("RECTANGLE_SEARCH_TERMS", "")
    if query:
        page = "https://duckduckgo.com/?" + urlencode({"q": query})
    initial = "about:blank" if page else (
        "file:///opt/rectangle/demo.html#" + os.environ.get("RECTANGLE_NETWORK", "unconfigured"))
    arguments = [
        BINARY, "--remote-debugging-pipe", f"--user-data-dir={PROFILE}",
        f"--disk-cache-dir={CACHE}", "--kiosk", "--no-first-run", "--no-default-browser-check",
        "--disable-quic", "--ozone-platform=x11",
    ]
    if Path("/run/rectangle/egress.sock").is_socket():
        arguments += ["--proxy-server=http://127.0.0.1:3128", "--proxy-bypass-list=<-loopback>"]
    else:
        arguments.append("--no-proxy-server")
    initialize_profile()
    browser = BrowserPipe(arguments + [initial])
    navigation = Navigation(browser, theme)
    graceful = False
    try:
        while True:
            if (NAVIGATION / "shutdown").exists():
                try:
                    browser.request("Browser.close")
                except (BrokenPipeError, EOFError):
                    pass
                graceful = True
                break
            try:
                active = navigation.page()
                if active is not None:
                    if page:
                        if web_address(page):
                            browser.send("Page.navigate", {"url": page}, navigation.sessions[active])
                        page = ""
                    navigation.tick(active)
            except TimeoutError:
                # A slow or busy renderer can still recover without closing the display.
                pass
            time.sleep(0.12)
    finally:
        browser.close(graceful)


if __name__ == "__main__":
    try:
        run()
    except (EOFError, OSError, ProtocolError, ValueError) as error:
        reason = f"Brave session ended: {error}"
        (NAVIGATION / "failure").write_text(reason[:400] + "\n")
        raise SystemExit(reason) from None
