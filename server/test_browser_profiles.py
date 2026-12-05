"""Browser profile metadata remains readable by older Firefox installations."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


LAUNCHER = Path(__file__).with_name("rectangle-session")


class BrowserProfileTest(unittest.TestCase):
    def test_editing_a_saved_startup_page_preserves_brave_selection(self):
        page = "https://example.com/".encode().hex()
        with tempfile.TemporaryDirectory() as home:
            saved = Path(home) / ".config/rectangle/saved"
            saved.mkdir(parents=True)
            env = dict(os.environ, HOME=home)
            env.pop("RECTANGLE_RELEASE_DIR", None)
            env.pop("SSH_ORIGINAL_COMMAND", None)
            for identity, previous, expected in (
                ("a" * 32, "brave:", f"brave:{page}"),
                ("b" * 32, "", page),
            ):
                with self.subTest(identity=identity):
                    record = saved / identity
                    record.write_text(f"546162 {previous}\n")
                    subprocess.run(["sh", LAUNCHER, "startup-page", f"{identity} {page}"],
                                   env=env, check=True, capture_output=True)
                    self.assertEqual(record.read_text(), f"546162 {expected}\n")
                    subprocess.run(["sh", LAUNCHER, "startup-page", f"{identity} -"],
                                   env=env, check=True, capture_output=True)
                    suffix = " brave:" if previous else ""
                    self.assertEqual(record.read_text(), f"546162{suffix}\n")
