"""Choose the camera check for this exact PR head or main merge."""

import json
import os
import subprocess
import time
from urllib.request import Request, urlopen

CONTEXT = "Camera / Mini"
OWNER = "ichen27"


def read(path):
    repo = os.environ["GITHUB_REPOSITORY"]
    request = Request(
        f"https://api.github.com/repos/{repo}/{path}",
        headers={"Authorization": "Bearer " + os.environ["GH_TOKEN"]},
    )
    with urlopen(request, timeout=15) as response:
        return json.load(response)


def status(sha):
    # Commit statuses are returned newest first. Never reuse an earlier pass
    # when a fresh run on the same revision is pending or has failed.
    for item in read(f"commits/{sha}/statuses?per_page=100"):
        if (
            item["context"] == CONTEXT
            and (item.get("creator") or {}).get("login") == OWNER
        ):
            return item["state"]
    return None


def same_checkout(sha):
    # A pull_request workflow checks out GitHub's proposed merge. Never use
    # a passing head to skip validation of a different integration tree.
    tree = subprocess.check_output(
        ["git", "rev-parse", "HEAD^{tree}"], text=True
    ).strip()
    return read(f"git/commits/{sha}")["tree"]["sha"] == tree


def local_pass(sha, event):
    if event == "push":
        merge = read(f"git/commits/{sha}")
        if len(merge["parents"]) != 2:
            return False
        head = merge["parents"][1]["sha"]
        parent = read(f"git/commits/{head}")
        if parent["tree"]["sha"] != merge["tree"]["sha"]:
            return False
        return status(head) == "success"

    if event != "pull_request":
        return False

    deadline = time.monotonic() + 60
    pending = False
    while True:
        state = status(sha)
        if state == "success":
            return same_checkout(sha)
        if state == "pending" and not pending:
            print(
                "Camera check admitted on the Mini. Waiting for the result.", flush=True
            )
            pending = True
            deadline = time.monotonic() + 40 * 60
        if state != "pending" and (pending or state is not None):
            raise SystemExit(
                f"Camera check failed or lost its status on {sha}: {state}"
            )
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            if pending:
                raise SystemExit(f"Camera check timed out after 40 minutes on {sha}")
            return False
        time.sleep(min(remaining, 20 if pending else 5))


if __name__ == "__main__":
    passed = local_pass(os.environ["CAMERA_SHA"], os.environ["GITHUB_EVENT_NAME"])
    print("Verified Mini camera result." if passed else "Requesting hosted macOS.")
    with open(os.environ["GITHUB_OUTPUT"], "a") as output:
        print("hosted=false" if passed else "hosted=true", file=output)
