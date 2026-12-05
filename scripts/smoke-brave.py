"""Exercise Brave in Rectangle's normal Browser container restrictions."""
from pathlib import Path
import subprocess
import time
import uuid


SERVER = Path(__file__).resolve().parents[1] / "server"
CONTAINER = f"rectangle-brave-smoke-{uuid.uuid4().hex[:12]}"
FIXTURE = """
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import time

class Page(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path != '/favicon.ico':
            with open('/tmp/brave-smoke-requests', 'a') as stream:
                stream.write(self.path + '\\n')
        if self.path == '/slow':
            time.sleep(8)
        self.send_response(200)
        self.send_header('Content-Type', 'text/html')
        self.end_headers()
        self.wfile.write(b\"""<!doctype html><style>html { background: #2374b0 }</style><script>
            const dark = matchMedia('(prefers-color-scheme: dark)');
            function updateTitle() {
              document.title = 'Rectangle ' + innerWidth + 'x' + innerHeight + ' ' +
                (dark.matches ? 'dark' : 'light') + ' ' + location.pathname;
            }
            dark.addEventListener('change', updateTitle);
            updateTitle();
        </script>\""")
        if self.path == '/links':
            self.wfile.write(b'<a style="position:fixed;top:25px;left:25px;color:white" href="/wishlist">Wishlist</a>'
                             b'<a style="position:fixed;top:65px;left:25px;color:white" href="/wishlist" target="_blank">Open wishlist in a new page</a>')
        elif self.path == '/wishlist':
            self.wfile.write(b'<button style="position:fixed;top:25px;left:25px" onclick="window.close()">Close wishlist</button>')


ThreadingHTTPServer(('127.0.0.1', 8199), Page).serve_forever()
"""


PIXELS = """
from ctypes import CDLL, c_char_p, c_int, c_uint, c_ulong, c_void_p
x11 = CDLL('libX11.so.6')
x11.XOpenDisplay.argtypes = [c_char_p]
x11.XOpenDisplay.restype = c_void_p
x11.XDefaultRootWindow.argtypes = [c_void_p]
x11.XDefaultRootWindow.restype = c_ulong
x11.XGetImage.argtypes = [c_void_p, c_ulong, c_int, c_int, c_uint, c_uint, c_ulong, c_int]
x11.XGetImage.restype = c_void_p
x11.XGetPixel.argtypes = [c_void_p, c_int, c_int]
x11.XGetPixel.restype = c_ulong
x11.XDestroyImage.argtypes = [c_void_p]
display = x11.XOpenDisplay(None)
root = x11.XDefaultRootWindow(display)
colors = []
for x, y in ((3, 3), (1020, 3), (512, 320), (3, 636), (1020, 636)):
    image = x11.XGetImage(display, root, x, y, 1, 1, 0xffffff, 2)
    colors.append(x11.XGetPixel(image, 0, 0))
    x11.XDestroyImage(image)
print('fullscreen' if colors == [0x2374b0] * len(colors) else colors)
"""


def docker(*args, check=True, **kwargs):
    return subprocess.run(["docker", *args], check=check, text=True, **kwargs)


def read(*args):
    return docker("exec", CONTAINER, *args, check=False, capture_output=True).stdout.strip()


def wait_for(read_value, expected, timeout=25):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        value = read_value()
        if expected(value):
            return
        time.sleep(0.2)
    raise AssertionError(f"Unexpected browser state: {value!r}")


def smoke():
    docker("run", "--detach", "--init", "--name", CONTAINER, "--network", "none",
           "--read-only", "--cap-drop", "ALL", "--security-opt", "no-new-privileges",
           "--security-opt", f"seccomp={SERVER / 'session-seccomp.json'}",
           "--memory", "3072m", "--pids-limit", "512", "--shm-size", "256m",
           "--tmpfs", "/tmp:rw,nosuid,nodev,size=512m,mode=1777",
           "-e", "RECTANGLE_WIDTH=1024", "-e", "RECTANGLE_HEIGHT=640",
           "-e", "RECTANGLE_WEBSITE_THEME=dark", "rectangle-brave:smoke",
           stdout=subprocess.DEVNULL)
    docker("exec", "-d", CONTAINER, "python3", "-u", "-c", FIXTURE)
    state = lambda: read("cat", "/tmp/rectangle-navigation/state")
    wait_for(state, lambda value: value == "00")
    with subprocess.Popen(
        ["docker", "exec", "-i", CONTAINER, "python3", "-I", "/opt/rectangle/navigation-stream.py"],
        stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, text=True,
    ) as navigation:
        def send(command):
            navigation.stdin.write(command + "\n")
            navigation.stdin.flush()

        home = "http://127.0.0.1:8199"
        send(f"navigate {home}/slow")
        wait_for(state, lambda value: value.endswith("/slow"))
        wait_for(lambda: read("xdotool", "getactivewindow", "getwindowname"),
                 lambda value: "Rectangle " in value and " dark" in value)
        wait_for(lambda: read("python3", "-I", "-c", PIXELS), lambda value: value == "fullscreen")
        send(f"navigate {home}/two")
        wait_for(state, lambda value: value == f"10 {home}/two")
        send("back")
        wait_for(state, lambda value: value == f"11 {home}/slow")
        send("forward")
        wait_for(state, lambda value: value == f"10 {home}/two")
        previous = read("cat", "/tmp/brave-smoke-requests").splitlines().count("/two")
        send("reload")
        wait_for(lambda: read("cat", "/tmp/brave-smoke-requests").splitlines().count("/two"),
                 lambda count: count > previous)
        def click(x, y):
            docker("exec", CONTAINER, "xdotool", "mousemove", str(x), str(y), "click", "1")

        def shown(path):
            wait_for(state, lambda value: value.endswith(path))
            wait_for(lambda: read("xdotool", "getactivewindow", "getwindowname"),
                     lambda value: f" dark {path}" in value)

        send(f"navigate {home}/links")
        shown("/links")
        click(45, 32)
        shown("/wishlist")
        send("back")
        shown("/links")
        click(45, 72)
        shown("/wishlist")
        click(45, 32)
        shown("/links")
        navigation.stdin.close()
    docker("exec", CONTAINER, "touch", "/tmp/rectangle-navigation/shutdown")
    wait_for(lambda: read("sh", "-c", 'test ! -e /proc/"$(cat /tmp/rectangle-browser-pid)"/stat && echo closed'),
             lambda value: value == "closed")


if __name__ == "__main__":
    try:
        smoke()
    except BaseException:
        docker("logs", CONTAINER, check=False)
        raise
    finally:
        docker("rm", "-f", CONTAINER, check=False, stdout=subprocess.DEVNULL)
