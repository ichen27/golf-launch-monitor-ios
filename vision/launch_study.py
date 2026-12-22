"""Train a small correction on RGB-derived tracks and audit it against geometry."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from concurrent.futures import ProcessPoolExecutor
from dataclasses import replace
from pathlib import Path

import cv2
import numpy as np
import torch

from vision.curriculum import VERSION, require_count, verify_row, video_split
from vision.dataset import read
from vision.detect import detect, load
from vision.launch_model import adjust, features, fit
from vision.placement import AUDIT, SEEDS
from vision.track import measure


def initialize(weights):
    global net
    cv2.setNumThreads(1)
    torch.set_num_threads(1)
    net = load(weights)


def extract(path):
    frames, cam, _, info = read(path)
    candidates = detect(net, frames)
    result = {}
    for name, scale in (("nominal", 1.0), ("short", 0.98), ("long", 1.02)):
        calibration = replace(cam, eye=cam.eye * scale, aim=cam.aim * scale)
        track, launch = measure(calibration, candidates, wide=True)
        result[name] = (
            launch,
            features(calibration, track, launch).tolist()
            if launch is not None
            else None,
        )
    # Supervision and grouping metadata are never detector or model inputs.
    result.update(
        {k: info[k] for k in ("seed", "cm", "angle", "inside", "miss", "empirical")}
    )
    verify_row(info, video_split(info["seed"]), info["seed"])
    result["curriculum"] = info["curriculum"]
    result["target"] = info["shot"][:3] if not info["miss"] else None
    return result


def collect(folder, weights, workers):
    paths = sorted(folder.glob("*.npz"))
    if not paths:
        raise ValueError("No clips")
    with ProcessPoolExecutor(
        workers, initializer=initialize, initargs=(weights,)
    ) as exe:
        rows = []
        for row in exe.map(extract, paths, chunksize=4):
            rows.append(row)
            if len(rows) % 100 == 0:
                print(folder, len(rows), flush=True)
    return rows


def validate(rows, split):
    seeds = {}
    for r in rows:
        seed = r["seed"]
        if not SEEDS[split] <= seed < SEEDS[split] + 10000 or r["empirical"]:
            raise ValueError(
                "Only fresh synthetic clips from the requested split are allowed"
            )
        key = (r["cm"], r["angle"])
        label = (r["target"], r["inside"], r["miss"])
        group = seeds.setdefault(seed, {})
        if key in group or any(v != label for v in group.values()):
            raise ValueError("Duplicate or mismatched swing")
        group[key] = label
    if not seeds or any(
        (set(g) != set(AUDIT) if split == "audit" else len(g) != 1)
        for g in seeds.values()
    ):
        raise ValueError("Incomplete split")


def require_coverage(rows, split):
    validate(rows, split)
    ids = set(r["seed"] for r in rows)
    require_count(len(ids), images=True, misses=True)
    if ids != set(range(SEEDS[split], SEEDS[split] + len(ids))) or any(
        r.get("curriculum") != VERSION for r in rows
    ):
        raise ValueError("Incomplete or legacy launch study")


def train(rows):
    from vision.scene_policy import deprecated

    deprecated("launch_study.train")


def _train_archived(rows):
    require_coverage(rows, "residual")
    inputs = []
    targets = []
    for row in rows:
        base, data = row["nominal"]
        if base is not None and not row["miss"]:
            inputs.append(data)
            targets.append(np.subtract(row["target"], base[:3]))
    return fit(inputs, targets), len(inputs), np.median(targets, axis=0)


def metrics(rows, model, mode, offset):
    hits = sum(not r["miss"] for r in rows)
    errors = [[], [], []]
    false = 0
    for r in rows:
        raw, x = r[mode]
        if raw is None:
            continue
        if r["miss"]:
            false += 1
            continue
        for e, result in zip(
            errors, (raw, adjust(model, x, raw), np.add(raw[:3], offset))
        ):
            e.append(abs(np.subtract(r["target"], result[:3])))

    def stats(e):
        return dict(
            passed=sum(bool(np.all(a <= [3.0, 1.5, 1.5])) for a in e),
            median_abs=np.median(e, axis=0).tolist() if e else None,
            p90_abs=np.quantile(e, 0.90, axis=0).tolist() if e else None,
        )

    return dict(
        strikes=hits,
        misses=len(rows) - hits,
        read=len(errors[0]),
        false_triggers=false,
        geometry=stats(errors[0]),
        corrected=stats(errors[1]),
        constant=stats(errors[2]),
    )


def evaluate(rows, model, offset):
    require_coverage(rows, "audit")
    groups = {
        "all": rows,
        "indoor": [r for r in rows if r["inside"]],
        "outdoor": [r for r in rows if not r["inside"]],
    }
    for h, a in AUDIT:
        groups[f"{h}cm_{a}deg"] = [r for r in rows if (r["cm"], r["angle"]) == (h, a)]
    return {
        mode: {
            key: metrics(group, model, mode, offset) for key, group in groups.items()
        }
        for mode in ("nominal", "short", "long")
    }


def run(train_rows, audit_rows, out):
    model, n, offset = train(train_rows)
    np.savez(out.with_suffix(".npz"), **model)
    report = dict(
        training_clips=len(train_rows),
        training_tracks=n,
        audit_swings=len(audit_rows) // len(AUDIT),
        constant_offset=offset.tolist(),
        results=evaluate(audit_rows, model, offset),
    )
    out.write_text(json.dumps(report, allow_nan=False, indent=2) + "\n")
    print("training tracks", n)
    for mode, stats in report["results"].items():
        for group, m in stats.items():
            print(
                mode,
                group,
                m["geometry"]["passed"],
                m["corrected"]["passed"],
                m["strikes"],
            )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument(
        "folder", type=Path, help="Contains residual/ and audit/ clip folders"
    )
    p.add_argument("weights", type=Path)
    p.add_argument("--workers", type=int, default=5)
    a = p.parse_args()
    run(
        collect(a.folder / "residual", a.weights, a.workers),
        collect(a.folder / "audit", a.weights, a.workers),
        a.folder / "study.json",
    )
