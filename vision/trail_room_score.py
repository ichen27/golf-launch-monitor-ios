"""Deprecated archive. Join sealed detections to independently stored Trail references."""

import argparse
from collections import Counter, defaultdict
from pathlib import Path

import numpy as np

from .indoor_study import load, save
from .transfer_detector import RADIUS, accepted
from .transfer_score import timing
from .transfer_study import digest

ORDER = ("previous", "base", "room")


def evaluate(ref, point, path):
    xy = ref["center"]
    error = None
    if ref.get("address_unknown"):
        status = "unknown"
    elif xy is None:
        status = "false" if point else "quiet"
    elif not point:
        status = "miss"
    else:
        error = float(np.linalg.norm(np.subtract(point["point"], xy)))
        status = "hit" if error <= RADIUS else "wrong"
    t = path["frame"]
    if t is not None and (point is None or len(path["path"]) < 3):
        raise ValueError("Invalid motion evidence")
    time = timing(ref, t)
    return dict(
        location=status,
        error=error,
        timing=time,
        joint=status == "hit" and time == "on_time",
    )


def summarize(rows):
    counts = {}
    for arm in ORDER:
        loc = Counter(r[arm]["location"] for r in rows)
        times = Counter(r[arm]["timing"] for r in rows)
        counts[arm] = dict(
            n=len(rows),
            visible=loc["hit"] + loc["miss"] + loc["wrong"],
            hits=loc["hit"],
            wrong=loc["wrong"],
            miss=loc["miss"],
            empty=loc["false"] + loc["quiet"],
            false=loc["false"],
            unknown=loc["unknown"],
            strikes=sum(r["status"] == "strike" for r in rows),
            controls=sum(r["status"] == "no_departure" for r in rows),
            alarms=times["alarm"],
            unscored=times["unscored"],
            on_time=times["on_time"],
            joint=sum(r[arm]["joint"] for r in rows),
        )
    for a, b in [("previous", "room"), ("base", "room")]:
        counts[f"{a}_to_{b}"] = dict(
            gain=sum(r[b]["joint"] and not r[a]["joint"] for r in rows),
            loss=sum(r[a]["joint"] and not r[b]["joint"] for r in rows),
        )
    return counts


def sealed(folder, file):
    lock = load(folder / "lock.json")
    if file not in lock or any(digest(folder / f) != sha for f, sha in lock.items()):
        raise ValueError("Unsealed predictions")
    return load(folder / file)


def run(root, keys):
    trials = sealed(root / "replay", "predictions.json")
    old = sealed(root / "old", "old.json")
    for f, sha in load(root / "replay/fit.json")["inputs"].items():
        if digest(root / f) != sha:
            raise ValueError("Input changed")
    movies = load(root / "base/movies.json")
    refs = load(keys)
    if (
        set(trials) != set(old)
        or set(refs) != set(trials)
        or {m["stem"] for m in movies} != set(trials)
    ):
        raise ValueError("Incomplete key or predictions")
    by_panel = defaultdict(list)
    scored = {}
    for m in movies:
        k = m["stem"]
        ref = refs[k]
        prior = old[k]["point"]
        row = {"status": ref["status"], "panel": m["panel"]}
        row["previous"] = evaluate(
            ref, prior if accepted(prior) else None, old[k]["motion"]
        )
        for arm in ("base", "room"):
            row[arm] = evaluate(ref, trials[k]["points"][arm], trials[k]["motion"][arm])
        scored[k] = row
        by_panel[m["panel"]].append(row)
    save(
        root / "scores.json",
        dict(
            rows=scored,
            panels={p: summarize(rows) for p, rows in by_panel.items()},
            key_hash=digest(keys),
            locks={
                name: digest(root / name / "lock.json") for name in ("old", "replay")
            },
        ),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("keys", type=Path)
    run(**vars(parser.parse_args()))
