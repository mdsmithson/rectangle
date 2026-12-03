"""Check port suggestions against Docker allocations and a real socket."""
import json
import os
from pathlib import Path
import shlex
import shutil
import socket
import subprocess
import tempfile
import unittest

LAUNCHER = Path(__file__).with_name("rectangle-session").absolute()


@unittest.skipUnless(os.name == "posix", "requires the Linux session launcher")
class AgentPortTests(unittest.TestCase):
    def test_next_port_skips_docker_publications_and_live_listener(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        listener = self.enterContext(socket.socket())
        for port in range(4000, 4150):
            try:
                listener.bind(("127.0.0.1", port))
                listener.listen()
                break
            except OSError:
                continue
        else:
            self.skipTest("no suitable local port")
        # Reserve all the lower candidates with Docker, including one dynamic mapping.
        reserved = {f"{num}/tcp": [{"HostPort": str(num)}] for num in range(4000, port)}
        dynamic = {"80/tcp": [{"HostPort": str(port + 1)}]}
        config = root / ".config/rectangle"
        config.mkdir(parents=True)
        shutil.copyfile(LAUNCHER.with_name("agent_ports.py"), config / "agent_ports.py")
        docker = root / "docker"
        docker.write_text("#!/bin/sh\ncase $1 in ps) echo fixture ;; inspect) printf '%s\\n' "
                          + shlex.quote(json.dumps([reserved, dynamic, {}])) + " ;; *) exit 1 ;; esac\n")
        docker.chmod(0o700)
        response = subprocess.run(["sh", str(LAUNCHER)], capture_output=True, text=True, timeout=15,
                                  env=dict(os.environ, HOME=str(root), PATH=f"{root}:{os.environ['PATH']}",
                                           SSH_ORIGINAL_COMMAND="exec ~/.local/bin/rectangle-session agent-next-port"))
        self.assertEqual(response.returncode, 0, response.stderr)
        marker, suggestion = response.stdout.split()
        self.assertEqual(marker, "RECTAGENTPORT1")
        self.assertGreaterEqual(int(suggestion), port + 2)

    def test_saved_port_edits_reject_duplicates_and_preserve_the_old_record(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        config = root / ".config/rectangle"
        saved = config / "saved"
        saved.mkdir(parents=True)
        shutil.copyfile(LAUNCHER.with_name("agent_ports.py"), config / "agent_ports.py")
        profile = saved / ("a" * 32)
        other = saved / ("b" * 32)
        profile.write_text("546162 agent:codex:4321:files\n")
        other.write_text("4f74686572 agent:application:4322\n")
        docker = root / "docker"
        docker.write_text("#!/bin/sh\n[ \"$1\" = ps ]\n")
        docker.chmod(0o700)
        env = dict(os.environ, HOME=str(root), PATH=f"{root}:{os.environ['PATH']}")
        env.pop("RECTANGLE_RELEASE_DIR", None)
        env.pop("SSH_ORIGINAL_COMMAND", None)

        def edit(value):
            return subprocess.run(
                ["sh", str(LAUNCHER), "startup-ports", profile.name, value],
                env=env, capture_output=True, text=True, timeout=15,
            )

        with socket.socket() as first, socket.socket() as second:
            first.bind(("127.0.0.1", 0))
            second.bind(("127.0.0.1", 0))
            port, additional = first.getsockname()[1], second.getsockname()[1]
            for value, message in [
                ("4322", "another saved tab"),
                ("4321,4321", "only be assigned once"),
                (str(port), "already in use"),
            ]:
                with self.subTest(value=value):
                    result = edit(value)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(message, result.stderr)
                    self.assertEqual(profile.read_text(), "546162 agent:codex:4321:files\n")

        result = edit(f"{port},{additional}")
        self.assertEqual(result.stdout, "OK\n", result.stderr)
        self.assertEqual(profile.read_text(), f"546162 agent:codex:{port},{additional}:files\n")
        result = edit("-")
        self.assertEqual(result.stdout, "OK\n", result.stderr)
        self.assertEqual(profile.read_text(), "546162 agent:codex:-:files\n")
