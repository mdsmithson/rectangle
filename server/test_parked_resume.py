import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import unittest

if os.name == "posix":
    import fcntl


SERVER = Path(__file__).resolve().parent
TOKEN = "a" * 32
PROFILE = "b" * 32


@unittest.skipUnless(os.name == "posix", "requires Linux descriptor locks")
class ParkedResumeTest(unittest.TestCase):
    def test_waits_for_a_claim_and_resumes_with_busybox_flock_options(self):
        with tempfile.TemporaryDirectory() as directory:
            home = Path(directory)
            config = home / ".config/rectangle"
            reservation = config / "sessions" / TOKEN
            reservation.mkdir(parents=True)
            (reservation / "runtime").write_text(f"{home}/runtime\n")
            (reservation / "parked").write_text(f"0 546162 {PROFILE} -\n")
            flock = home / "flock"
            flock.write_text("""#!/bin/sh
case $1 in
    -n|-x) ;;
    *) printf 'Unsupported flock option: %s\\n' "$1" >&2; exit 2 ;;
esac
if [ "$2" = 6 ] && ! "$REAL_FLOCK" "$@"; then
    touch "$HOME/claim-blocked"
    exit 1
fi
exec "$REAL_FLOCK" "$@"
""")
            docker = home / "docker"
            docker.write_text("""#!/bin/sh
case $1 in
    inspect) printf '%s\\n' "$TEST_PROFILE" ;;
    exec) exec cat ;;
esac
""")
            flock.chmod(0o700)
            docker.chmod(0o700)
            env = dict(os.environ, HOME=directory, PATH=f"{home}:{os.environ['PATH']}",
                       REAL_FLOCK=shutil.which("flock"), TEST_PROFILE=PROFILE)
            env.pop("RECTANGLE_RELEASE_DIR", None)
            env.pop("SSH_ORIGINAL_COMMAND", None)
            with (config / f"attach-{TOKEN}.lock").open("w") as lock:
                fcntl.flock(lock, fcntl.LOCK_EX)
                with subprocess.Popen(
                    ["sh", SERVER / "rectangle-session", "resume", TOKEN],
                    env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                ) as connection:
                    try:
                        deadline = time.monotonic() + 4
                        while not (home / "claim-blocked").exists():
                            if connection.poll() is not None:
                                self.fail(connection.stderr.read().decode())
                            self.assertLess(time.monotonic(), deadline, "No lock attempt")
                            time.sleep(0.02)
                        self.assertIsNone(connection.poll())
                        fcntl.flock(lock, fcntl.LOCK_UN)
                        output, error = connection.communicate(b"RFB fixture", timeout=5)
                        self.assertEqual(connection.returncode, 0, error.decode())
                        self.assertEqual(output, b"RFB fixture")
                        self.assertTrue((reservation / "parked").exists())
                    finally:
                        if connection.poll() is None:
                            connection.kill()
