"""Compare frozen camera returns with two review models on paired development renders."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import csv
import json
from pathlib import Path

import numpy as np

from vision.engine_video import native_club
from vision.paired_score import VIEWS, read, rows, values
from vision.shared_confidence import confidence
from vision.shared_impact import load_model, predict


def evidence(view, record):
    """Extract camera inputs without references. This replay lacks full quality metadata."""
    v = values(view, record)
    x = np.array([v[i] for i in (0, 1, 2, 3, 5, 7, 6, 4, 8, 9)], float)
    sigma = np.full(10, np.nan)
    tags = np.full(10, "tracked", dtype="U10")
    if view == "Lead":
        x[6], x[8] = record.get("face_deg"), record.get("lateral_mm")
        tags[[6, 8]] = "projected"
    elif view == "Behind":
        tags[:] = "estimated"
        st = record.get("station") or []
        if len(st) != 128 or st[39] or not any(t > 0 for t in st[56::10]):
            tags[3:] = "inferred"
    else:
        # ImpactViews retains the speed error but lacks the two angular error scales.
        tags[3:] = "estimated"
        x[4:] = np.nan
        if club := record.get("club"):
            s, e, n = club["speed"], club["speedError"], club["count"]
            if (
                5 <= n <= 12
                and 3 <= s <= 117
                and (s >= 18 or (n >= 8 and e <= 3))
                and 0 < e <= min(8, s / 4)
                and abs(club["path"]) <= 19
                and -10 <= club["attack"] <= 7
            ):
                sigma[3] = e
            else:
                x[3] = np.nan
    tags[~np.isfinite(x)] = ""
    return x, sigma, tags


def compare(render, results, models):
    cameras, clubs, data, raw = [], [], [], []
    for i in range(550):
        for name in VIEWS:
            r = read(results / f"{i:03d}-{name}.json")
            cameras.append(name.lower())
            clubs.append(
                native_club(read(render / "data" / f"{i:03d}" / f"{name}.json")["club"])
            )
            data.append(evidence(name, r))
            raw.append(values(name, r)[-2:])
    view, club = np.array(cameras), np.array(clubs)
    x, sigma, tags = map(np.stack, zip(*data, strict=True))
    outputs = {"camera": np.asarray(raw, float)}
    for model in models:
        label = "v" + str(model["version"])
        if label in outputs:
            raise ValueError("Duplicate version")
        outputs[label] = predict(
            model, view, club, x, sigma, tags, confidence(view, tags, sigma)
        )[:, -2:]
    # Read scoring labels only after all predictions have been frozen.
    records = list(rows(render, results))
    truth = np.array([[r["ref_spin_rpm"], r["ref_axis_deg"]] for r in records], float)
    struck = np.isfinite(truth).all(1)
    observed = {k: np.isfinite(v).all(1) for k, v in outputs.items()}
    common = np.logical_and.reduce(list(observed.values())) & struck
    report = {}
    for name in VIEWS:
        mask = view == name.lower()
        report[name] = {}
        for k, y in outputs.items():
            error = y - truth
            error[:, 1] = (error[:, 1] + 180) % 360 - 180
            passed = (np.abs(error) <= [300, 5]).all(1)
            available = observed[k] & mask
            group = common & mask
            report[name][k] = dict(
                reads=int(sum(available & struck)),
                passes=int(sum(mask & passed)),
                false_spin=int(sum(available & ~struck)),
                common=int(sum(group)),
                common_passes=int(sum(group & passed)),
                common_mae=np.abs(error[group]).mean(0).tolist()
                if group.any()
                else None,
            )
        for i in np.flatnonzero(mask):
            for k, y in outputs.items():
                for key, value in zip(("rpm", "axis_deg"), y[i], strict=True):
                    records[i][k + "_" + key] = (
                        float(value) if np.isfinite(value) else None
                    )
    return report, records


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for key in ("render", "results", "v1", "v2", "output"):
        p.add_argument(key, type=Path)
    a = p.parse_args()
    summary, records = compare(
        a.render, a.results, [load_model(a.v1), load_model(a.v2)]
    )
    a.output.mkdir(parents=True, exist_ok=True)
    with (a.output / "comparisons.csv").open("x", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=list(records[0]))
        writer.writeheader()
        writer.writerows(records)
    (a.output / "comparison.json").write_text(
        json.dumps(summary, indent=2, allow_nan=False) + "\n"
    )
