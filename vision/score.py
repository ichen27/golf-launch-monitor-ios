"""Evaluate on entire held-out swings. Never pass labels to the inference path."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import numpy as np

from vision.curriculum import with_panel
from vision.dataset import read
from vision.detect import detect, load
from vision.track import corrected, measure


def summarize(rows):
    hits = [r for r in rows if not r["miss"]]
    measured = [r for r in hits if r["estimate"] is not None]
    errors = np.array([r["error"] for r in measured])
    within = sum(np.all(e[:3] <= [3, 1.5, 1.5]) for e in errors)
    baseline = np.array([np.abs(np.subtract(r["base"], r["actual"])) for r in measured])
    return {
        "base_median_abs": np.median(baseline, axis=0).tolist()
        if len(baseline)
        else None,
        "swings": len(rows),
        "hits": len(hits),
        "read": len(measured),
        "false_triggers": sum(r["miss"] and r["estimate"] is not None for r in rows),
        "within_all": int(within),
        "visible_flight_frames": sum(r["visible"] for r in hits),
        "localized_frames": sum(r["correct"] for r in hits),
        "median_abs": np.median(errors, axis=0).tolist() if len(errors) else None,
        "p90_abs": np.quantile(errors, 0.9, axis=0).tolist() if len(errors) else None,
    }


def score(folder, weights, output, correction=None, *, coverage):
    net = load(weights)
    model = dict(np.load(correction, allow_pickle=False)) if correction else None
    rows = []
    for path in with_panel(folder, coverage, "test"):
        frames, cam, truth, info = read(path)
        tracks, estimate = measure(cam, detect(net, frames))
        base = estimate
        estimate = corrected(tracks, base, model)
        # Everything below this line is for scoring only.
        ids = {t[0]: t[1:] for t in tracks}
        visible = correct = 0
        for i, (x, y, d, fraction, t) in enumerate(truth):
            if t >= 0 and fraction >= 0.72 and not info["miss"]:
                visible += 1
                if i in ids and np.hypot(ids[i][0] - x, ids[i][1] - y) <= 3:
                    correct += 1
        event = -info["start"] - info["offset"]
        actual = info["shot"][:3] + [event] if not info["miss"] else None
        error = (
            None
            if estimate is None or info["miss"]
            else abs(np.array(estimate) - actual).tolist()
        )
        rows.append(
            dict(
                clip=path.name,
                inside=info["inside"],
                club=info["club"],
                miss=info["miss"],
                empirical=info["empirical"],
                actual=actual if not info["miss"] else None,
                base=base,
                estimate=estimate,
                error=error,
                correct=correct,
                visible=visible,
                tracks=tracks,
            )
        )
    if not rows:
        raise ValueError("No evaluation clips")
    summary = {
        name: summarize([r for r in rows if r["inside"] == value])
        for name, value in [("indoor", True), ("outdoor", False)]
    }
    output.write_text(
        json.dumps(dict(summary=summary, clips=rows), indent=2, allow_nan=False)
    )
    print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("test", type=Path)
    p.add_argument(
        "--coverage", type=Path, required=True, help="Full-frame field panel root"
    )
    p.add_argument("weights", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--correction", type=Path)
    a = p.parse_args()
    score(a.test, a.weights, a.output, a.correction, coverage=a.coverage)
