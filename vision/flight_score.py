"""Deprecated archive. Summarize frozen airborne observations. Internal development diagnostics only."""

import argparse
import json
from collections import defaultdict
from pathlib import Path

import numpy as np

from .flight_optics import project
from .flight_study import ARMS, digest, inventory, write


def angles(v):
    x, y, z = v
    return np.array(
        [
            np.linalg.norm(v) / 0.44704,
            np.degrees(np.arctan2(z, np.hypot(x, y))),
            np.degrees(np.arctan2(y, x)),
        ]
    )


def score(row, label):
    request = row["input"]
    fit = row["native"]
    if fit["id"] != request["id"] or fit["id"] != label["id"]:
        raise ValueError("Prediction and label do not match")
    control = label["control"]
    projected = project(label["camera"], label["positions"])
    inside = (
        (projected[:, 0] >= -0.5)
        & (projected[:, 0] <= 959.5)
        & (projected[:, 1] >= -0.5)
        & (projected[:, 1] <= 539.5)
    )
    correct = 0
    for t, x, y, _, _ in request["observations"]:
        i = 2 + round(t * 240)
        if inside[i] and np.hypot(x - projected[i, 0], y - projected[i, 1]) <= 2:
            correct += 1
    result = dict(
        status=fit["result"],
        control=control,
        frames=int(inside[3 : 19 if label["arm"] == "short" else len(inside)].sum()),
        hits=correct,
        observations=len(request["observations"]),
        inliers=fit["count"],
    )
    if fit["result"] == "noFit" or control:
        return result
    true = angles(label["velocity"])
    native = angles(fit["velocity"])
    points = [
        np.linalg.norm(np.array([x, y, z]) - label["positions"][2 + round(t * 240)])
        for t, x, y, z in fit["points"]
    ]
    return dict(
        result,
        position_cm=100 * float(np.mean(points)),
        native_abs=np.abs(native - true).tolist(),
        model_abs=np.abs(angles(row["corrected"]) - true).tolist()
        if row["corrected"] is not None
        else None,
    )


def summary(rows):
    strikes = [r for r in rows if not r["control"]]
    controls = [r for r in rows if r["control"]]
    accepted = [r for r in strikes if r["status"] == "resolved"]

    def errors(key):
        values = [r[key] for r in accepted if r[key] is not None]
        return np.mean(values, axis=0).tolist() if values else None

    return dict(
        attempts=len(strikes),
        resolved=len(accepted),
        tentative=sum(r["status"] == "tentative" for r in strikes),
        no_fit=sum(r["status"] == "noFit" for r in strikes),
        controls=len(controls),
        false_resolved=sum(r["status"] == "resolved" for r in controls),
        false_tentative=sum(r["status"] == "tentative" for r in controls),
        within_2px=sum(r["hits"] for r in strikes),
        proposals=sum(r["observations"] for r in strikes),
        in_frame=sum(r["frames"] for r in strikes),
        position_mae_cm=float(np.mean([r["position_cm"] for r in accepted]))
        if accepted
        else None,
        native_mae=errors("native_abs"),
        model_mae=errors("model_abs"),
    )


def report(folder, *, sensor_only=False):
    meta = json.loads((folder / "predictions.json").read_text())
    if meta["sha256"] != digest(folder / "predictions.jsonl"):
        raise ValueError("Predictions changed")
    keys = {
        f"{r['event_id']}-{r['view']}-{r['variant']}-{arm}"
        for r in inventory()
        if r["split"] == "dev" and (not sensor_only or r["dataset"] == "sensor")
        for arm in ARMS
    }
    groups = defaultdict(list)
    with (
        (folder / "predictions.jsonl").open() as raw,
        (folder / "labels.jsonl").open() as truth,
    ):
        for a, b in zip(raw, truth, strict=True):
            item, label = json.loads(a), json.loads(b)
            if label["id"] not in keys:
                raise ValueError("Unexpected or duplicate attempt")
            keys.remove(label["id"])
            row = score(item, label)
            for view in [label["view"], "all"]:
                group = (label["dataset"], label["variant"], view, label["arm"])
                groups[group].append(row)
    if keys:
        raise ValueError("Missing development attempts")
    return {"/".join(k): summary(v) for k, v in sorted(groups.items())}


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    args = p.parse_args()
    write(args.folder / "score.json", report(args.folder))
