"""Exercise an Application tab against a real amd64 Docker engine."""
import os
from pathlib import Path
import select
import socket
import struct
import subprocess
import tempfile
import time

SERVER = Path(__file__).resolve().parents[1] / "server"
IMAGE = "rectangle-application:smoke"
TOKEN = "a" * 32
REOPENED = "b" * 32
TITLE = "Application".encode().hex()


def docker(*args, timeout=60):
    return subprocess.check_output(("docker", *args), text=True, timeout=timeout)


def handshake(connection):
    def read(length):
        data = bytearray()
        while len(data) < length:
            assert select.select([connection.stdout], [], [], 30)[0], "RFB handshake timed out"
            chunk = os.read(connection.stdout.fileno(), length - len(data))
            assert chunk, "RFB disconnected during handshake"
            data.extend(chunk)
        return data

    assert read(12) == b"RFB 003.008\n"
    connection.stdin.write(b"RFB 003.008\n")
    connection.stdin.flush()
    assert 1 in read(read(1)[0]), "RFB did not offer the local security type"
    connection.stdin.write(b"\x01")
    connection.stdin.flush()
    assert read(4) == b"\x00" * 4, "RFB rejected the security type"
    connection.stdin.write(b"\x01")
    connection.stdin.flush()
    header = read(24)
    assert struct.unpack(">HH", header[:4]) == (1280, 800)
    read(struct.unpack(">I", header[20:])[0])


def main():
    with tempfile.TemporaryDirectory() as tmp:
        home = Path(tmp)
        (home / "images.sh").write_text(
            f"rectangle_application_image={IMAGE}\nrectangle_agent_image={IMAGE}\n"
        )
        for filename in ("session-seccomp.json", "session_attachment.py", "agent_ports.py"):
            (home / filename).symlink_to(SERVER / filename)
        env = dict(os.environ, HOME=tmp, RECTANGLE_RELEASE_DIR=tmp)

        def launch(*args, **kwargs):
            return subprocess.Popen(
                ("sh", SERVER / "rectangle-session", *args), env=env, **kwargs
            )

        def request(*args):
            with launch(*args, stdout=subprocess.PIPE) as process:
                output, _ = process.communicate(timeout=60)
                assert process.returncode == 0, args
                return output.decode()

        def check_desktop(token, *options, check):
            container = f"rectangle-tab-{token}"
            with launch(*options, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as connection:
                try:
                    handshake(connection)
                    deadline = time.monotonic() + 30
                    while True:
                        try:
                            if docker("exec", container, "xdotool", "getdisplaygeometry",
                                      timeout=5).strip() == "1280 800":
                                manager = docker("exec", container, "xprop", "-root",
                                                 "_NET_SUPPORTING_WM_CHECK", timeout=5)
                                if "window id" in manager:
                                    break
                        except subprocess.CalledProcessError:
                            if time.monotonic() >= deadline:
                                raise
                        assert time.monotonic() < deadline, "Desktop did not start"
                        time.sleep(0.5)
                    check(container, connection)
                finally:
                    connection.stdin.close()
                    try:
                        connection.wait(timeout=20)
                    except subprocess.TimeoutExpired:
                        subprocess.run(("docker", "rm", "-f", container), check=False)
                        connection.wait(timeout=20)

        try:
            with socket.socket() as first, socket.socket() as second:
                first.bind(("127.0.0.1", 0))
                second.bind(("127.0.0.1", 0))
                ports = (first.getsockname()[1], second.getsockname()[1])
            assigned = ",".join(map(str, ports))

            def install(container, first):
                assert not docker("port", container).strip()
                docker("exec", container, "sh", "-ec", '[ -z "${PORT:-}" ]')
                docker("exec", container, "sh", "-ec",
                       "for tool in python3 node ruby elixir erl cargo rustc cc c++ winetricks; "
                       'do command -v "$tool"; done; pactl info')
                wine_env = ("-e", "WINEDLLOVERRIDES=mscoree,mshtml=")
                docker("exec", *wine_env, container, "wineboot", "-u", timeout=180)
                for cmd in (r"C:\windows\system32\cmd.exe", r"C:\windows\syswow64\cmd.exe"):
                    output = docker("exec", *wine_env, container, "wine", cmd, "/c",
                                    "echo Application", timeout=180)
                    assert "Application" in output
                assert request("save", TOKEN, TOKEN, TITLE) == "OK\n"
                assert "agent:application:-" in request("list-v2")
                assert request("startup-ports", TOKEN, assigned) == "OK\n"
                assert not docker("port", container).strip()
                assert " none application" in request("profile-session", TOKEN)
                assert request("parked-list") == "RECTPARK1\n"
                original = docker("inspect", "-f", "{{.Id}}", container)

                def second_view(current, second):
                    assert first.wait(timeout=8) == 1

                    def third_view(latest, _):
                        assert second.wait(timeout=8) == 1
                        assert docker("inspect", "-f", "{{.Id}}", latest) == original
                        docker("exec", latest, "test", "-f", "/agent/home/.wine/system.reg")
                        assert request("save", TOKEN, TOKEN, TITLE) == "OK\n"
                        assert f"agent:application:{assigned}" in request("list-v2")

                    check_desktop(TOKEN, "resume", TOKEN, "takeover", check=third_view)

                check_desktop(TOKEN, "resume", TOKEN, "takeover", check=second_view)

            def reopened(container, _):
                docker("exec", container, "test", "-f", "/agent/home/.wine/system.reg")
                assert f"agent:application:{assigned}" in request("list-v2")
                for port in ports:
                    assert docker("port", container, f"{port}/tcp").strip() == f"127.0.0.1:{port}"
                assert docker("exec", container, "printenv", "PORT").strip() == str(ports[0])
                assert docker("exec", container, "printenv", "RECTANGLE_PORTS").strip() == assigned

            check_desktop(TOKEN, "1280x800", TOKEN, "agent:application:-", check=install)
            check_desktop(REOPENED, "1280x800", REOPENED, TOKEN, check=reopened)
        finally:
            for token in (TOKEN, REOPENED):
                subprocess.run(("docker", "rm", "-f", f"rectangle-tab-{token}"),
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            subprocess.run(("docker", "volume", "rm", f"rectangle-profile-{TOKEN}"),
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


if __name__ == "__main__":
    main()
