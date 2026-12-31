"""Deprecated archive. Score frozen ball locations, optical timing, joint outcomes and controls."""

import argparse
from collections import Counter, defaultdict
from pathlib import Path

import numpy as np

from .indoor_replay import LOCKED, verify
from .indoor_study import load, save
from .indoor_target import ARMS
from .transfer_detector import score
from .transfer_score import compare, timing
from .transfer_study import digest


def summarize(refs, points, motion):
    expected = {k for k, r in refs.items() if r["status"] != "static"}
    if set(refs) != set(points) or expected != set(motion):
        raise ValueError("Incomplete point or movie roster")
    panels = defaultdict(list)
    for k, ref in refs.items():
        panels[ref["panel"]].append(k)
    report = {}
    for panel, ids in panels.items():
        arms = ARMS + ("loss_only",) if expected.intersection(ids) else ARMS
        report[panel] = {}
        pairs = {}
        for arm in arms:
            location = Counter()
            departure = Counter()
            hits, joined, alarms = [], [], []
            errs = []
            for k in ids:
                ref = refs[k]
                point = points[k]["indoor" if arm == "loss_only" else arm]
                if ref.get("address_unknown"):
                    outcome = "unknown"
                else:
                    center = ref["center"]
                    if center is not None and (
                        np.shape(center) != (2,) or not np.isfinite(center).all()
                    ):
                        raise ValueError("Invalid reference point")
                    outcome, error = score(point, center)
                    if center is not None:
                        hits.append(outcome == "hit")
                    if error is not None:
                        errs.append(error)
                location[outcome] += 1
                if k not in expected:
                    continue
                row = motion[k][arm]
                if (
                    row["frame"] is not None
                    and arm != "loss_only"
                    and len(row["path"]) < 3
                ):
                    raise ValueError("Unsupported departure")
                label = timing(ref, row["frame"])
                departure[label] += 1
                if ref["status"] == "strike":
                    joined.append(outcome == "hit" and label == "on_time")
                elif ref["status"] == "no_departure":
                    alarms.append(label == "alarm")
            pairs[arm] = (hits, joined, alarms)
            report[panel][arm] = dict(
                n=len(ids),
                present=len(hits),
                address=dict(location),
                median_returned_px=round(float(np.median(errs)), 3) if errs else None,
                strikes=len(joined),
                controls=len(alarms),
                joint=sum(joined),
                timing=dict(departure),
            )
        comparisons = {}
        for base in arms:
            if base == "indoor":
                continue
            comparisons[base] = {
                name: compare(a, b)
                for name, a, b in zip(
                    ("address", "joint", "alarms"),
                    pairs[base],
                    pairs["indoor"],
                    strict=True,
                )
            }
        report[panel]["change_to_indoor"] = comparisons
    return report


def run(root, key):
    lock = load(root / "locked.json")
    if set(lock) != set(LOCKED) or any(
        digest(root / p) != sha for p, sha in lock.items()
    ):
        raise ValueError("Incomplete or altered submission")
    verify(root)
    refs = load(key)
    panels = {
        r["stem"]: r["panel"]
        for r in load(root / "blind-phone.json") + load(root / "bays/blind.json")
    }
    if panels != {k: r["panel"] for k, r in refs.items()}:
        raise ValueError("Reference grouping differs from frozen roster")
    result = summarize(
        refs, load(root / "fits/points.json"), load(root / "motion.json")
    )
    save(
        root / "scores.json",
        dict(lock=digest(root / "locked.json"), references=digest(key), panels=result),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("key", type=Path)
    run(**vars(parser.parse_args()))
