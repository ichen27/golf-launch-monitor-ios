"""Trusted, local-only push hook and queue consumer. Never fetch code from GitHub."""

import fcntl
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import time
from pathlib import Path
from urllib.parse import quote

REPO = "ichen27/physics-informed-ml-golf-sim"
ORIGIN = f"https://github.com/{REPO}.git"
STATE = Path(__file__).resolve().parent
PENDING = STATE / "pending"
CONTEXT = "Camera / Mini"
COMMAND_PATH = "/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin"
DEVELOPER = "/Applications/Xcode.app/Contents/Developer"
MAX_SECONDS = 35 * 60
# Leave room for a 25-second status request before the hosted 60-second fallback.
ADMISSION_SECONDS = 30


def output(*args, **kwargs):
    return subprocess.check_output(args, text=True, timeout=25, **kwargs).strip()


def admission(remote, url, lines, head, event):
    # Only local development commits pushed from the current checkout. Fetches,
    # tags, mirrors, branch deletions and pushes of someone else's tip stay hosted.
    if (
        remote != "origin"
        or url != ORIGIN
        or not event.startswith(("commit:", "commit ("))
    ):
        return None
    for line in lines:
        source, sha, ref, old = line.split()
        if (
            (source == "HEAD" or source.startswith("refs/heads/"))
            and re.fullmatch("[0-9a-f]{40}", sha)
            and sha == head
            and sha != old
            and ref.startswith("refs/heads/")
            and ref != "refs/heads/main"
        ):
            return sha, ref
    return None


def start_controller():
    # The push must finish before we can confirm the remote head. Drop Git's
    # worktree-specific settings and pipes so the worker cannot hold up a push.
    with (STATE / "controller.log").open("ab") as log:
        subprocess.Popen(
            [sys.executable, "-I", str(STATE / "camera_mini.py"), "drain"],
            cwd=STATE,
            env={"PATH": COMMAND_PATH, "HOME": str(Path.home()), "LANG": "en_US.UTF-8"},
            start_new_session=True,
            stdin=subprocess.DEVNULL,
            stdout=log,
            stderr=log,
        )


def submit(remote, url):
    entry = admission(
        remote,
        url,
        sys.stdin,
        output("git", "rev-parse", "HEAD"),
        output("git", "reflog", "-1", "--format=%gs", "HEAD"),
    )
    if not entry:
        return
    sha, ref = entry
    # Old development branches still run the original hosted workflow.
    if subprocess.run(
        ["git", "cat-file", "-e", sha + ":ci/camera_status.py"],
        stderr=subprocess.DEVNULL,
    ).returncode:
        return
    PENDING.mkdir(mode=0o700, exist_ok=True)
    path = PENDING / (sha + ".request")
    if path.exists():
        start_controller()
        return
    tmp = path.with_suffix(f".{os.getpid()}.tmp")
    tmp.write_text(ref)
    tmp.replace(path)
    start_controller()
    print(f"Camera validation requested for {sha[:10]} after push.", file=sys.stderr)


def remote_head(ref):
    return output(
        "gh",
        "api",
        f"repos/{REPO}/git/ref/{quote(ref.removeprefix('refs/'))}",
        "--jq",
        ".object.sha",
        stderr=subprocess.DEVNULL,
    )


def publish(sha, state, message):
    output(
        "gh",
        "api",
        "--silent",
        "-X",
        "POST",
        f"repos/{REPO}/statuses/{sha}",
        "-f",
        f"context={CONTEXT}",
        "-f",
        f"state={state}",
        "-f",
        f"description={message}",
    )
    print(sha[:10], state, message, flush=True)


def export(repo, sha, folder):
    # Only tracked inputs from the immutable, locally pushed commit.
    with subprocess.Popen(
        [
            "git",
            "--no-replace-objects",
            "-C",
            repo,
            "archive",
            sha,
            "ci",
            "iOS",
            "course/layout.json",
            "examples/pebble/index.html",
            "examples/range/range.html",
        ],
        stdout=subprocess.PIPE,
    ) as process:
        with tarfile.open(fileobj=process.stdout, mode="r|") as archive:
            for item in archive:
                if not (item.isfile() or item.isdir()):
                    raise ValueError("Unsupported archive entry")
                archive.extract(item, folder, filter="data")
        if process.wait() != 0:
            raise RuntimeError("Cannot export the camera test inputs")


def start(config, sha):
    folder = STATE / ("job-" + sha)
    folder.mkdir(mode=0o700)
    export(config["repo"], sha, folder)
    for name in ("home", "tmp"):
        (folder / name).mkdir()
    env = {
        "PATH": COMMAND_PATH,
        "DEVELOPER_DIR": DEVELOPER,
        "HOME": str(folder / "home"),
        "TMPDIR": str(folder / "tmp") + "/",
        "LANG": "en_US.UTF-8",
        "DIMPLE_CI_DEVICE_NAME": "Camera-" + sha,
    }
    with (STATE / (sha + ".log")).open("wb") as log:
        return subprocess.Popen(
            [
                config["mbq"],
                "run",
                "--project",
                "Dimple",
                "--agent",
                "Camera",
                "--label",
                "Camera " + sha[:12],
                "--",
                "/bin/bash",
                "ci/mat-scan.sh",
            ],
            cwd=folder,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=log,
            stderr=log,
        )


def result(code, log):
    if code == 130:
        return "error", "Camera check canceled"
    if code:
        return "failure", "Camera build or tests failed"
    passed = re.search(r"^Camera tests passed: (\d+)$", log, re.M)
    if not passed or int(passed[1]) < 37:
        return "error", "Missing camera test results"
    return "success", f"{passed[1]} camera tests passed on the iPhone simulator"


def cleanup(sha):
    # The shell normally deletes its own simulator. Recover only this exact
    # device after an interrupted test or a machine restart.
    name = "Camera-" + sha
    env = dict(os.environ, DEVELOPER_DIR=DEVELOPER)
    devices = json.loads(output("xcrun", "simctl", "list", "devices", "-j", env=env))
    for runtime in devices["devices"].values():
        for device in runtime:
            if device["name"] == name:
                output("xcrun", "simctl", "delete", device["udid"], env=env)
    folder = STATE / ("job-" + sha)
    if folder.exists():
        shutil.rmtree(folder)


def finish(ticket, state, message):
    # Persist before publishing so a transient network failure never reruns tests.
    tmp = ticket.with_suffix(".writing")
    tmp.write_text(json.dumps([state, message]))
    tmp.replace(ticket.with_suffix(".result"))
    publish(ticket.stem, state, message)
    ticket.unlink()
    ticket.with_suffix(".result").unlink()
    ticket.with_suffix(".running").unlink(missing_ok=True)


def tick(config, ticket, active):
    sha = ticket.stem
    if not re.fullmatch("[0-9a-f]{40}", sha):
        return
    saved = ticket.with_suffix(".result")
    marker = ticket.with_suffix(".running")
    if saved.exists():
        finish(ticket, *json.loads(saved.read_text()))
        return
    age = time.time() - ticket.stat().st_mtime
    if sha not in active:
        if marker.exists():
            # A previous invocation exited unexpectedly. Do not duplicate or
            # clean up a live runner, including a surviving child process group.
            queue = json.loads(output(config["mbq"], "status"))
            if any(
                j["label"] == "Camera " + sha[:12]
                and j["status"] in {"running", "queued", "held", "stopping"}
                for j in queue["jobs"]
            ):
                return
            cleanup(sha)
            finish(ticket, "error", "Local camera controller interrupted")
            return
        if age > ADMISSION_SECONDS:
            ticket.unlink()  # Failed push, dry run or expired admission.
            return
        if remote_head(ticket.read_text()) != sha:
            return
        if time.time() - ticket.stat().st_mtime > ADMISSION_SECONDS:
            ticket.unlink()
            return
        publish(sha, "pending", "Waiting for Mini Build Queue and simulator tests")
        marker.touch()
        active[sha] = start(config, sha)
        return

    proc = active[sha]
    if proc.poll() is None:
        if age > MAX_SECONDS or remote_head(ticket.read_text()) != sha:
            proc.terminate()  # MBQ handles the owned process group.
        return
    del active[sha]
    verdict = result(
        proc.returncode, (STATE / (sha + ".log")).read_text(errors="replace")
    )
    cleanup(sha)
    finish(ticket, *verdict)


def drain():
    active = {}
    with (STATE / "drain.lock").open("a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            # A busy controller will pick up this ticket on its next pass.
            # Retry once in case it was just exiting after an empty scan.
            time.sleep(1)
            try:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                return
        config = json.loads((STATE / "config.json").read_text())
        while tickets := sorted(
            PENDING.glob("*.request"), key=lambda p: p.stat().st_mtime
        ):
            for ticket in tickets:
                try:
                    tick(config, ticket, active)
                except (
                    OSError,
                    ValueError,
                    RuntimeError,
                    subprocess.SubprocessError,
                    tarfile.TarError,
                ) as exc:
                    print(
                        ticket.stem[:10],
                        type(exc).__name__,
                        file=sys.stderr,
                        flush=True,
                    )
            time.sleep(10)


if __name__ == "__main__":
    os.umask(0o077)
    if sys.argv[1:] == ["drain"]:
        drain()
    elif sys.argv[1:2] == ["pre-push"] and len(sys.argv) == 4:
        submit(*sys.argv[2:])
    else:
        sys.exit("Use the installed pre-push hook or drain command")
