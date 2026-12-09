"""Snapshot a tab's persistent files into an independent saved profile."""
from contextlib import contextmanager, suppress
import csv
import fcntl
import io
import json
import os
from pathlib import Path, PurePosixPath
import re
import signal
import subprocess
import sys
import tempfile
import uuid
from unicodedata import category

sys.path.insert(0, str(Path(__file__).resolve().parent))
import smb
import tab_preferences

ROOT = Path.home() / ".config/rectangle"
ID = re.compile(r"[0-9a-f]{32}")


def docker(*args, timeout=90):
    p = subprocess.run(["docker", *args], capture_output=True, text=True, timeout=timeout)
    if p.returncode:
        raise ValueError(p.stderr.strip() or "Docker could not copy this tab.")
    return p.stdout.strip()


def interrupted(_signal, _frame):
    raise InterruptedError("The clone was interrupted.")


def mount(*fields):
    output = io.StringIO()
    csv.writer(output, lineterminator="").writerow(fields)
    return output.getvalue()


def write(path, value):
    fd, temporary = tempfile.mkstemp(prefix=".clone-", dir=path.parent)
    try:
        with os.fdopen(fd, "w") as stream:
            stream.write(value)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temporary, path)
    finally:
        Path(temporary).unlink(missing_ok=True)


COPY = """
import hashlib, os, shutil, stat, sys
from pathlib import Path
def sockets(directory, names):
    return [name for name in names if stat.S_ISSOCK(os.lstat(os.path.join(directory, name)).st_mode)]
def checked(source, target):
    mode = os.lstat(source).st_mode
    if stat.S_ISFIFO(mode):
        os.mkfifo(target, stat.S_IMODE(mode))
        return target
    if not stat.S_ISREG(mode):
        raise ValueError('The workspace contains an unsupported special file.')
    shutil.copy2(source, target, follow_symlinks=False)
    with open(source, 'rb') as a, open(target, 'rb') as b:
        if hashlib.file_digest(a, 'sha256').digest() != hashlib.file_digest(b, 'sha256').digest():
            raise ValueError('The file copy did not verify.')
    return target
target = Path('/agent/home')
# Docker initializes an empty volume from the helper image's home skeleton.
shutil.rmtree(target / '.local', ignore_errors=True)
shutil.copytree('/source', target, symlinks=True, dirs_exist_ok=True,
                copy_function=checked, ignore=sockets)
if sys.argv[1] == 'browser':
    for name in ('lock', '.parentlock', 'parent.lock',
                 'brave/SingletonLock', 'brave/SingletonCookie', 'brave/SingletonSocket',
                 'brave/DevToolsActivePort'):
        (target / name).unlink(missing_ok=True)
"""


@contextmanager
def library():
    saved = ROOT / "saved"
    saved.mkdir(parents=True, exist_ok=True)
    with (ROOT / "saved.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        yield saved


def check_name(saved, encoded, current=None):
    if not re.fullmatch(r"(?:[0-9a-f]{2}){1,80}", encoded):
        raise ValueError("Enter a tab name up to 80 bytes.")
    title = bytes.fromhex(encoded).decode("utf-8")
    if not title or title != title.strip() or any(category(c) == "Cc" for c in title):
        raise ValueError("Enter a valid tab name.")
    count = 0
    for entry in saved.iterdir():
        if not ID.fullmatch(entry.name) or not entry.is_file():
            continue
        count += 1
        if entry.name == current:
            continue
        try:
            existing = bytes.fromhex(entry.read_text().split()[0]).decode("utf-8")
        except (ValueError, IndexError):
            continue
        if existing.casefold() == title.casefold():
            raise ValueError("Choose a name that is not already saved on this host.")
    if current is None and count >= 24:
        raise ValueError("Saved sessions are full. Delete one before cloning.")


def read_record(saved, profile):
    if not ID.fullmatch(profile):
        raise ValueError("Invalid saved session.")
    try:
        return (saved / profile).read_text().rstrip("\n").partition(" ")[2]
    except FileNotFoundError:
        raise ValueError("This saved session no longer exists.") from None


def record(encoded, page):
    return encoded + (f" {page}" if page else "") + "\n"


def live_mounts(info, role):
    root = PurePosixPath("/agent/home" if role == "agent" else "/profile/data")
    mounts = [item for item in info["Mounts"]
              if PurePosixPath(item["Destination"]).is_relative_to(root)]
    if not any(item["Destination"] == str(root) and item["Type"] == "volume" for item in mounts):
        raise ValueError("This older tab has no persistent profile. Save and reopen it before cloning.")
    if any(item["Type"] != "volume" for item in mounts):
        raise ValueError("This tab has an unsupported workspace mount.")
    return [(item["Name"], item["Destination"][len(str(root)):]) for item in mounts]


def running_tab(container):
    info = json.loads(docker("inspect", container))[0]
    labels = info["Config"]["Labels"] or {}
    role = labels.get("rectangle.role")
    if role not in ("agent", "browser") or not info["State"]["Running"] or info["State"]["Paused"]:
        raise ValueError("The source tab must be running and available.")
    return info, labels, role


def snapshot(saved, encoded, page, helper_image, role, mounts, source, memory, container=None):
    identity = uuid.uuid4().hex
    volume = "rectangle-profile-" + identity
    helper = "rectangle-clone-" + identity
    paused = created = copy_started = published = False
    try:
        docker("volume", "create", "--label", "rectangle.role=profile", volume)
        created = True
        args = ["run", "--rm", "--name", helper, "--pull=never", "--network", "none", "--read-only",
                "--cap-drop=ALL", "--security-opt", "no-new-privileges", "--memory", "256m",
                "--pids-limit", "32", "--user", "10001:10001", "--mount",
                mount("type=volume", f"source={volume}", "target=/agent/home")]
        for name, relative in sorted(mounts, key=lambda item: len(item[1])):
            args += ["--mount", mount("type=volume", f"source={name}",
                                     f"target=/source{relative}", "readonly", "volume-nocopy")]
        if container:
            paused = True
            docker("pause", container)
        copy_started = True
        docker(*args, "--entrypoint", "python3", helper_image, "-I", "-c", COPY, role, timeout=3600)
        copy_started = False
        if container:
            docker("unpause", container)
            paused = False
        if memory:
            (ROOT / "agent-memory").mkdir(exist_ok=True)
            write(ROOT / "agent-memory" / identity, memory)
        if ID.fullmatch(source):
            tab_preferences.copy_profile(source, identity)
        saved_record = record(encoded, page)
        write(saved / identity, saved_record)
        published = True
    finally:
        if copy_started:
            with suppress(ValueError, subprocess.SubprocessError):
                docker("rm", "-f", helper)
        try:
            if paused and docker("inspect", "-f", "{{.State.Paused}}", container) == "true":
                docker("unpause", container)
        finally:
            if not published:
                if created:
                    with suppress(ValueError, subprocess.SubprocessError):
                        docker("volume", "rm", volume)
                (ROOT / "agent-memory" / identity).unlink(missing_ok=True)
                (ROOT / "tab-preferences" / (identity + ".json")).unlink(missing_ok=True)
    print("RECTSAVED2")
    print(identity, saved_record.strip())


def clone(token, encoded, helper_image, startup=""):
    if not ID.fullmatch(token):
        raise ValueError("Invalid tab.")
    with library() as saved:
        check_name(saved, encoded)
        container = "rectangle-tab-" + token
        info, labels, role = running_tab(container)
        source = labels.get("rectangle.profile", "")
        memory = None
        if role == "agent":
            image = info["Config"]["Image"].removeprefix("rectangle-agent:")
            flavor = labels.get("rectangle.agent-flavor")
            if flavor not in {"codex", "application"}:
                flavor = "codex" if info["Config"]["Image"].startswith("rectangle-codex:") else "demo"
            page = f"agent:{image if ID.fullmatch(image) else flavor}:-"
            if labels.get("rectangle.agent-view") == "files":
                page += ":files"
            limit = info["HostConfig"]["Memory"] // 1048576
            if limit >= 256:
                memory = f"{limit}\n"
        else:
            page = startup
            if not page and ID.fullmatch(source) and (saved / source).is_file():
                page = read_record(saved, source).removeprefix("brave:")
            if labels.get("rectangle.browser") == "brave":
                page = f"brave:{page}"
        snapshot(saved, encoded, page, helper_image, role, live_mounts(info, role),
                 source, memory, container)


def clone_saved(profile, encoded, helper_image):
    if not ID.fullmatch(profile):
        raise ValueError("Invalid saved session.")
    # The launcher holds parked.lock. A nonblocking profile lock avoids waiting
    # behind a connection that may need parked.lock during its startup or exit.
    with (ROOT / f"profile-{profile}.lock").open("a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            owns_profile = True
        except BlockingIOError:
            owns_profile = False
        with library() as saved:
            page = read_record(saved, profile)
            check_name(saved, encoded)
            role = "agent" if page.startswith("agent:") else "browser"
            memory = None
            if role == "agent":
                _, flavor, ports_and_view = page.split(":", 2)
                view = ":files" if ports_and_view.endswith(":files") else ""
                page = f"agent:{flavor}:-{view}"
                with suppress(FileNotFoundError):
                    memory = (ROOT / "agent-memory" / profile).read_text()
            names = docker("ps", "--filter", f"label=rectangle.profile={profile}",
                           "--format", "{{.Names}}").splitlines()
            containers = [name for name in names if name.startswith("rectangle-tab-")
                          and ID.fullmatch(name.removeprefix("rectangle-tab-"))]
            if containers:
                if len(containers) != 1:
                    raise ValueError("More than one container is using this saved session.")
                container = containers[0]
                info, labels, live_role = running_tab(container)
                if labels.get("rectangle.profile") != profile or live_role != role:
                    raise ValueError("The running container does not match this saved session.")
                mounts = live_mounts(info, role)
            else:
                if not owns_profile:
                    raise ValueError("The session is connecting or disconnecting. Try again shortly.")
                container = None
                source = "rectangle-profile-" + profile
                docker("volume", "inspect", source)
                mounts = [(source, "")]
                if role == "agent":
                    mounts.extend((volume, "/" + smb.folder(folder))
                                  for folder, volume in smb.agent_volumes(profile))
            snapshot(saved, encoded, page, helper_image, role, mounts, profile, memory, container)


def rename_saved(profile, encoded):
    with library() as saved:
        page = read_record(saved, profile)
        check_name(saved, encoded, current=profile)
        write(saved / profile, record(encoded, page))
    print("OK")


if __name__ == "__main__":
    os.umask(0o077)
    for sig in (signal.SIGHUP, signal.SIGTERM, signal.SIGINT):
        signal.signal(sig, interrupted)
    try:
        operation = sys.argv[1]
        if operation == "clone-saved":
            clone_saved(*sys.argv[2:])
        elif operation == "rename-saved":
            rename_saved(*sys.argv[2:])
        else:
            clone(*sys.argv[1:])
    except (OSError, ValueError, KeyError, IndexError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
