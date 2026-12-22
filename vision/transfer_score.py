"""Deprecated archive. Join frozen predictions with separate point and event references."""

import argparse
import json
from collections import Counter, defaultdict
from pathlib import Path

import numpy as np
from scipy.stats import binomtest

from .transfer_detector import SEEDS, score
from .transfer_study import ARMS, digest


def upright(view, x, y):
    """Convert native 1920 x 1080 sensor centres to the exact half-scale raster."""
    if view == "behind":
        return [(1078.5 - y) / 2, (x - 0.5) / 2]
    if view == "trail":
        return [(x - 0.5) / 2, (y - 0.5) / 2]
    if view == "lead":
        return [x, y]  # Already on the proxy grid
    raise ValueError("Unknown orientation")


def timing(ref, at):
    status = ref["status"]
    if status == "no_departure":
        return "quiet" if at is None else "alarm"
    if status in ("ambiguous", "unavailable", "static"):
        return "unscored"
    if status != "strike":
        raise ValueError("Missing reference status")
    a, b = ref["bracket"]
    if a < 0 or b <= a:
        raise ValueError("Invalid rest / departure frames")
    if at is None:
        return "no_time"
    if at < a - 2:
        return "early"
    if at > b + 2:
        return "late"
    return "on_time"


def compare(a, b):
    if len(a) != len(b):
        raise ValueError("Unpaired")
    wins = sum(1 for i, j in zip(a, b) if j and not i)
    losses = sum(1 for i, j in zip(a, b) if i and not j)
    return dict(
        gain=wins,
        loss=losses,
        delta_pp=round(100 * (wins - losses) / len(a), 2) if len(a) else None,
        paired_p=round(float(binomtest(wins, wins + losses).pvalue), 6)
        if wins + losses
        else None,
    )


def summarize(refs, predictions, times):
    if set(refs) != set(predictions) or {
        k for k, r in refs.items() if r["status"] != "static"
    } != set(times):
        raise ValueError("Incomplete prediction or reference roster")
    panels = defaultdict(list)
    for name, row in refs.items():
        panels[row["panel"]].append(name)
    outputs = {}
    for panel, keys in panels.items():
        rows = {}
        points = {}
        events = {}
        for arm in ARMS:
            point = Counter()
            event = Counter()
            errors = []
            points[arm] = []
            events[arm] = []
            seeds = {seed: 0 for seed in SEEDS}
            for k in keys:
                r = refs[k]
                pred = predictions[k]
                if r.get("address_unknown"):
                    point["unscored"] += 1
                else:
                    center = r["center"]
                    if center is not None and (
                        len(center) != 2 or not np.isfinite(center).all()
                    ):
                        raise ValueError("Invalid reference centre")
                    result, error = score(pred[arm], center)
                    point[result] += 1
                    if center is not None:
                        points[arm].append(result == "hit")
                        if error is not None:
                            errors.append(error)
                        for seed in SEEDS:
                            seeds[seed] += int(
                                score(pred[f"{arm}-{seed}"], center)[0] == "hit"
                            )
                if r["status"] != "static":
                    label = timing(r, times[k][arm])
                    event[label] += 1
                    if r["status"] == "strike":
                        events[arm].append(label == "on_time")
            rows[arm] = dict(
                frames=len(keys),
                present=len(points[arm]),
                strikes=len(events[arm]),
                address=dict(point),
                timing=dict(event),
                by_seed=seeds,
                median_returned_px=round(float(np.median(errors)), 3)
                if errors
                else None,
                vs_phone=compare(points["phone"], points[arm]),
                timing_vs_phone=compare(events["phone"], events[arm]),
            )
            if arm == "finished":
                rows[arm]["vs_raw"] = compare(points["raw"], points[arm])
                rows[arm]["timing_vs_raw"] = compare(events["raw"], events[arm])
        outputs[panel] = rows
    return outputs


def run(study, key, output):
    def load(path):
        return json.loads(path.read_text())

    frozen = load(study / "departure/lock.json")
    required = {
        "models/blind-predictions.json",
        "departure/timed.json",
        "departure/sensitivity.json",
    }
    if not required.issubset(frozen) or any(
        digest(study / k) != v for k, v in frozen.items()
    ):
        raise ValueError("Incomplete or changed frozen predictions")
    refs = load(key)
    predictions = load(study / "models/blind-predictions.json")
    results = summarize(refs, predictions, load(study / "departure/timed.json"))
    sub = {
        k: dict(r, panel="trail_60_strikes", status="static")
        for k, r in refs.items()
        if r["panel"] == "trail" and r["status"] == "strike"
    }
    alt = load(study / "departure/sensitivity.json")
    if set(alt) != {k for k, r in refs.items() if r["panel"] == "trail"}:
        raise ValueError("Incomplete alternate frame set")
    for panel, data in [("trail_60_strikes", predictions), ("trail_200_strikes", alt)]:
        results.update(
            summarize(
                {k: dict(r, panel=panel) for k, r in sub.items()},
                {k: data[k] for k in sub},
                {},
            )
        )
    with output.open("x") as f:
        json.dump(results, f, allow_nan=False, indent=2)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("study", "key", "output"):
        parser.add_argument(arg, type=Path)
    run(**vars(parser.parse_args()))
