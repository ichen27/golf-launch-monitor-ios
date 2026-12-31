"""Replay one clip once across frozen arms. Nothing in this step reads a key."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from pathlib import Path

import numpy as np

from .indoor_flight import track
from .indoor_study import load, save
from .indoor_target import ARMS
from .transfer_departure import ANCHOR, frames, onset
from .transfer_detector import accepted
from .transfer_study import digest

LOCKED = (
    "fits/inputs.json",
    "fits/points.json",
    "fits/freeze.json",
    "motion.json",
    "RUN.md",
    "movies.json",
)


def replay(stream, view, locations):
    """Also time loss alone for the identical selected indoor point."""
    points = {
        a: locations[a]["point"] if accepted(locations[a]) else None for a in ARMS
    }
    core, ground = [], []
    y, x = np.mgrid[-20:21, -20:21]
    r2 = x * x + y * y
    inside = r2 <= 9
    outside = (r2 >= 225) & (r2 <= 400)

    def observed():
        for frame in stream:
            if points["indoor"] is not None:
                u, v = map(round, points["indoor"])
                if min(u, v, frame.shape[1] - 1 - u, frame.shape[0] - 1 - v) < 20:
                    a = np.pad(frame, 20, mode="reflect")[v : v + 41, u : u + 41]
                else:
                    a = frame[v - 20 : v + 21, u - 20 : u + 21]
                core.append(float(np.median(a[inside])))
                if len(ground) < 40:
                    ground.append(float(np.median(a[outside])))
            yield frame

    results = track(observed(), view, points)
    results["loss_only"] = dict(frame=onset(core, ground), path=[], reason="loss_only")
    for r in results.values():
        if r["frame"] is not None:
            r["frame"] += ANCHOR[view]
            for p in r["path"]:
                p[0] += ANCHOR[view]
    return results


def verify(root):
    hashes = load(root / "fits/freeze.json")
    if not {"inputs.json", "points.json"} <= hashes.keys() or any(
        digest(root / "fits" / f) != v for f, v in hashes.items()
    ):
        raise ValueError("Changed detector inputs or predictions")
    info = load(root / "fits/inputs.json")
    if any(digest(root / f) != v for f, v in info["inputs"].items()):
        raise ValueError("Roster or study plan changed")
    return info["frames"]


def run(root):
    mapping = verify(root)
    predictions = load(root / "fits/points.json")
    motion = {}
    for m in load(root / "movies.json"):
        if set(m) != {"sequence", "view", "date", "path"}:
            raise ValueError("Expected only blind movie metadata")
        v = m["view"]
        stem = f"{v}-{m['sequence']:03d}"
        path = Path(m["path"])
        if (
            stem in motion
            or not path.is_file()
            or digest(path) != mapping[stem]["source"]
        ):
            raise ValueError("Repeated or mismatched input")
        motion[stem] = replay(frames(path, v), v, predictions[stem])
        if len(motion) % 10 == 0:
            print("Replayed", len(motion), flush=True)
    save(root / "motion.json", motion)
    save(root / "locked.json", {f: digest(root / f) for f in LOCKED})
    print("Frozen", len(motion), "clips", flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    run(p.parse_args().root)
