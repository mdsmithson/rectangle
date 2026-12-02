"""Keep a display relay tied to the lifetime of its connection to Rectangle."""
from pathlib import Path
import subprocess
import sys
import time
import uuid


def relay(mode, reservation, command):
    owner = reservation / "owner"
    handoff = reservation / "handoff"
    if mode == "main":
        (reservation / "managed").touch()
        identity = uuid.uuid4().hex
        temporary = reservation / "owner.next"
        temporary.write_text(identity)
        temporary.replace(owner)
    else:
        try:
            identity = owner.read_text()
        except FileNotFoundError:
            if (reservation / "managed").exists():
                return 1
            return subprocess.call(command)

    try:
        with subprocess.Popen(command) as process:
            while True:
                status = process.poll()
                if status is not None:
                    return status
                try:
                    current = owner.read_text()
                except FileNotFoundError:
                    current = None
                taking_over = handoff.exists()
                if current != identity or taking_over:
                    message = ("Another computer opened this tab." if taking_over
                               else "The owning tab disconnected.")
                    print(message, file=sys.stderr, flush=True)
                    process.terminate()
                    try:
                        process.wait(timeout=2)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait()
                    return 1
                time.sleep(0.05)
    finally:
        if mode == "main":
            owner.unlink(missing_ok=True)


if __name__ == "__main__":
    sys.exit(relay(sys.argv[1], Path(sys.argv[2]), sys.argv[3:]))
