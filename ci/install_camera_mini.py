"""Install the reviewed camera bridge from HEAD on the developer's Mac."""

import argparse
import fcntl
import json
import os
import plistlib
import shlex
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

LABEL = "com.chenagent.dimple-camera-ci"
PATH = "/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin"
ROOT = Path(__file__).resolve().parents[1]


def check_owned(path, content):
    if path.is_symlink() or (path.exists() and path.read_bytes() != content):
        raise SystemExit(f"Refusing to replace an unrecognized file: {path}")


def install(path, content, mode, *, replace=False):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete_on_close=False) as tmp:
        tmp.write(content)
        tmp.close()
        os.chmod(tmp.name, mode)
        if replace:
            os.replace(tmp.name, path)
        elif not path.exists():
            os.link(tmp.name, path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--state", type=Path, required=True)
    parser.add_argument("--mbq", type=Path, required=True)
    args = parser.parse_args()
    python = shutil.which("python3.13", path=PATH)
    if sys.platform != "darwin" or not python:
        parser.error("Use macOS with Python 3.13 installed.")
    if not args.state.is_absolute() or not args.mbq.is_absolute():
        parser.error("Supply absolute paths to a private SSD directory and mbq.")
    if not args.mbq.is_file() or not os.access(args.mbq, os.X_OK):
        parser.error("Missing executable mbq.")
    state = args.state.resolve()
    git = ["git", "-C", str(ROOT)]
    if (
        subprocess.run(
            [*git, "config", "--get", "core.hooksPath"], capture_output=True
        ).returncode
        != 1
    ):
        parser.error("Resolve the existing core.hooksPath before installing.")
    common = Path(
        subprocess.check_output(
            [*git, "rev-parse", "--path-format=absolute", "--git-common-dir"], text=True
        ).strip()
    )
    code = subprocess.check_output([*git, "show", "HEAD:ci/camera_mini.py"])
    config = json.dumps({"repo": str(common.parent), "mbq": str(args.mbq)}).encode()
    command = [python, "-I", str(state / "camera_mini.py")]
    hook = common / "hooks/pre-push"
    script = f'#!/bin/sh\nexec {shlex.join(command)} pre-push "$@"\n'.encode()
    agent = Path.home() / "Library/LaunchAgents" / f"{LABEL}.plist"
    # macOS opens these paths before launching the process and may reject
    # external volumes there. Keep build logs and all job data on the SSD.
    logs = Path.home() / "Library/Logs"
    logs.mkdir(parents=True, exist_ok=True)
    log = str(logs / f"{LABEL}.log")
    plist = plistlib.dumps(
        {
            "Label": LABEL,
            "ProgramArguments": [*command, "drain"],
            "EnvironmentVariables": {"PATH": PATH},
            "RunAtLoad": True,
            "StartInterval": 15,
            "StandardOutPath": log,
            "StandardErrorPath": log,
        }
    )
    check_owned(hook, script)
    check_owned(agent, plist)
    check_owned(state / "config.json", config)
    domain = f"gui/{os.getuid()}"
    loaded = subprocess.run(
        ["launchctl", "print", f"{domain}/{LABEL}"], capture_output=True, text=True
    )
    if loaded.returncode == 0:
        paths = {
            line.strip().removeprefix("path = ").strip('"')
            for line in loaded.stdout.splitlines()
            if line.strip().startswith("path = ")
        }
        if not agent.exists() or str(agent) not in paths:
            parser.error("An unknown LaunchAgent already owns this label.")
    elif loaded.returncode != 113:
        raise SystemExit(loaded.stderr)

    os.umask(0o077)
    state.mkdir(mode=0o700, parents=True, exist_ok=True)
    if state.stat().st_uid != os.getuid() or state.stat().st_mode & 0o077:
        parser.error("Use a private state directory owned by the current user (0700).")
    if not (state / "config.json").exists() and any(state.iterdir()):
        parser.error("Use an empty state directory for a new installation.")
    with (state / "drain.lock").open("a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            parser.error("The camera bridge is active. Retry after the run finishes.")
        pending = state / "pending"
        pending.mkdir(exist_ok=True)
        if any(pending.iterdir()):
            parser.error("Let pending camera checks finish before upgrading.")
        hook.parent.mkdir(parents=True, exist_ok=True)
        agent.parent.mkdir(parents=True, exist_ok=True)
        install(state / "config.json", config, 0o600)
        install(state / "camera_mini.py", code, 0o700, replace=True)
        install(agent, plist, 0o600)
    if loaded.returncode:
        subprocess.run(["launchctl", "bootstrap", domain, str(agent)], check=True)
    install(hook, script, 0o700)
    print(f"Installed {LABEL} for {common.parent}")


if __name__ == "__main__":
    main()
