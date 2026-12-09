"""Exercise saved session commands through the restricted SSH launcher."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

SERVER = Path(__file__).resolve().parent
AGENT = "a" * 32
BRAVE = "b" * 32
START = "https://example.com/start".encode().hex()


class SavedSessionTests(unittest.TestCase):
    def setUp(self):
        self.home = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.config = self.home / ".config/rectangle"
        self.saved = self.config / "saved"
        self.saved.mkdir(parents=True)
        for asset in ("clone-tab.py", "tab_preferences.py", "smb.py"):
            shutil.copyfile(SERVER / asset, self.config / asset)
        self.agent_record = "4167656e74 agent:application:4100,4101:files\n"
        self.brave_record = f"4272617665 brave:{START}\n"
        (self.saved / AGENT).write_text(self.agent_record)
        (self.saved / BRAVE).write_text(self.brave_record)
        docker = self.home / "docker"
        docker.write_text("""#!/bin/sh
printf '%s\\n' "$*" >> "$HOME/docker.log"
case "$1 $2" in
    'ps --filter') if [ -f "$HOME/live.json" ]; then printf 'rectangle-tab-%s\\n' 'cccccccccccccccccccccccccccccccc'; fi ;;
    'inspect rectangle-tab-cccccccccccccccccccccccccccccccc') cat "$HOME/live.json" ;;
    'pause rectangle-tab-cccccccccccccccccccccccccccccccc'|'unpause rectangle-tab-cccccccccccccccccccccccccccccccc') ;;
    'volume create'|'volume inspect'|'volume rm'|'rm -f') ;;
    'run --rm') [ "${FAIL_COPY:-0}" = 0 ] ;;
    *) exit 1 ;;
esac
""")
        docker.chmod(0o700)
        self.env = dict(os.environ, HOME=str(self.home), PATH=f"{self.home}:{os.environ['PATH']}")
        self.env.pop("RECTANGLE_RELEASE_DIR", None)

    def request(self, operation, profile, title, **env):
        command = f"exec ~/.local/bin/rectangle-session {operation} {profile} {title.encode().hex()}"
        return subprocess.run(
            ["sh", str(SERVER / "rectangle-session")], capture_output=True, text=True,
            timeout=15, env=dict(self.env, SSH_ORIGINAL_COMMAND=command, **env),
        )

    def clone(self, profile, name):
        response = self.request("clone-saved", profile, name)
        self.assertEqual(response.returncode, 0, response.stderr)
        marker, entry = response.stdout.splitlines()
        self.assertEqual(marker, "RECTSAVED2")
        identity, record = entry.split(" ", 1)
        self.assertNotEqual(identity, profile)
        self.assertEqual((self.saved / identity).read_text(), record + "\n")
        return identity, record

    def test_closed_browser_preserves_engine_startup_and_uses_a_readonly_source(self):
        clone, record = self.clone(BRAVE, "My copy")
        self.assertEqual(record, f"{'My copy'.encode().hex()} brave:{START}")
        calls = (self.home / "docker.log").read_text()
        self.assertIn(f"source=rectangle-profile-{BRAVE},target=/source,readonly,volume-nocopy", calls)
        self.assertIn(f"source=rectangle-profile-{clone},target=/agent/home", calls)
        self.assertNotIn("pause rectangle-tab", calls)
        self.assertEqual((self.saved / BRAVE).read_text(), self.brave_record)

    def test_agent_clone_keeps_preferences_and_memory_without_ports(self):
        memory = self.config / "agent-memory"
        memory.mkdir()
        (memory / AGENT).write_text("640\n")
        prefs = self.config / "tab-preferences"
        prefs.mkdir()
        (prefs / f"{AGENT}.json").write_text('{"resolution":"qhd"}')
        clone, record = self.clone(AGENT, "Copy")
        self.assertTrue(record.endswith(" agent:application:-:files"))
        self.assertEqual((memory / clone).read_text(), "640\n")
        self.assertEqual(json.loads((prefs / f"{clone}.json").read_text()), {"resolution": "qhd"})
        self.assertEqual((self.saved / AGENT).read_text(), self.agent_record)

    def test_saved_clone_can_also_snapshot_an_existing_live_session(self):
        live = {
            "State": {"Running": True, "Paused": False},
            "Config": {"Labels": {"rectangle.role": "browser", "rectangle.profile": BRAVE}},
            "Mounts": [{"Destination": "/profile/data", "Type": "volume", "Name": f"rectangle-profile-{BRAVE}"}],
        }
        (self.home / "live.json").write_text(json.dumps([live]))
        _, record = self.clone(BRAVE, "Live Copy")
        self.assertTrue(record.endswith(f" brave:{START}"))
        calls = (self.home / "docker.log").read_text()
        self.assertLess(calls.index("pause rectangle-tab-"), calls.index("run --rm"))
        self.assertLess(calls.index("run --rm"), calls.index("unpause rectangle-tab-"))

    def test_rename_preserves_record_and_checks_collisions(self):
        duplicate = self.request("rename-saved", BRAVE, "AGENT")
        self.assertNotEqual(duplicate.returncode, 0)
        self.assertIn("already saved", duplicate.stderr)
        self.assertEqual((self.saved / BRAVE).read_text(), self.brave_record)
        result = self.request("rename-saved", BRAVE, "Brave 2")
        self.assertEqual(result.stdout, "OK\n", result.stderr)
        self.assertEqual((self.saved / BRAVE).read_text(), f"{'Brave 2'.encode().hex()} brave:{START}\n")
        self.assertFalse((self.home / "docker.log").exists())

    def test_failed_copy_does_not_publish_the_clone(self):
        result = self.request("clone-saved", BRAVE, "Copy", FAIL_COPY="1")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual({path.name for path in self.saved.iterdir()}, {AGENT, BRAVE})
        self.assertIn("volume rm rectangle-profile-", (self.home / "docker.log").read_text())
