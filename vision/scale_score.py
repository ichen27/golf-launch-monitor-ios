"""Paired full-shot tests with the original BallNet proposals and geometric fit."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import time
from pathlib import Path

import numpy as np

from vision.scene import Camera
from vision.track import associate, measure


def score_clip(meta, detections, impact_lookback=5):
    camera = dict(meta["camera"])
    for key in ("eye", "aim"):
        camera[key] = np.asarray(camera[key])
    cam = Camera(**camera)
    frames = [[] for _ in range(meta["frames"])]
    for i, x, y, d, p in detections:
        frames[int(i)].append((x, y, d, p))
    row = dict(seed=meta["seed"], long=meta["exposure"] > 0.00135)
    if meta["foam"] or meta["miss"]:
        _, track = associate(cam, frames, wide=True)
        return dict(
            **row, kind="control" if meta["miss"] else "foam", linked=len(track) >= 5
        )
    track, est = measure(cam, frames, wide=True, impact_lookback=impact_lookback)
    err = None if est is None else np.abs(np.subtract(est[:3], meta["shot"][:3]))
    return dict(
        **row,
        kind="regulation",
        linked=len(track) >= 5,
        speed_boundary=bool(
            est is not None and (est[0] <= 15.0001 or est[0] >= 204.9999)
        ),
        error=err.tolist() if err is not None else None,
        passed=bool(err is not None and np.all(err <= [3, 1.5, 1.5])),
    )


def summarize(rows):
    reg = [r for r in rows if r["kind"] == "regulation"]
    errors = [r["error"] for r in reg if r["error"] is not None]

    def counts(group):
        return dict(
            total=len(group),
            passed=sum(r["passed"] for r in group),
            no_read=sum(r["error"] is None for r in group),
        )

    result = dict(
        **counts(reg),
        speed_boundary=sum(r["speed_boundary"] for r in reg),
        speed_percentiles=np.percentile(
            np.asarray(errors)[:, 0], [50, 90, 95, 100]
        ).tolist()
        if errors
        else None,
        mae=np.mean(errors, axis=0).tolist() if errors else None,
        long=counts([r for r in reg if r["long"]]),
        short=counts([r for r in reg if not r["long"]]),
    )
    for kind in ("control", "foam"):
        group = [r for r in rows if r["kind"] == kind]
        result[kind] = dict(total=len(group), linked=sum(r["linked"] for r in group))
    return result


def comparison(rows, baseline):
    if [(r["seed"], r["kind"]) for r in rows] != [
        (r["seed"], r["kind"]) for r in baseline
    ]:
        raise ValueError("Unpaired results")
    changes = np.array(
        [
            int(r["passed"]) - int(b["passed"])
            for r, b in zip(rows, baseline)
            if r["kind"] == "regulation"
        ]
    )
    delta = (
        np.random.default_rng(823).choice(changes, (10000, len(changes))).mean(axis=1)
    )
    return dict(
        gained=int(sum(changes > 0)),
        lost=int(sum(changes < 0)),
        paired_delta_95pct=np.percentile(delta, [2.5, 97.5]).tolist(),
    )


def evaluate(root, split, labels, teachers, device, impact_lookback=5):
    import torch

    from vision.scale_train import predict, read_batches, restore

    if split not in ("regression", "fresh") or len(set(labels)) != len(labels):
        raise ValueError("Expected evaluation split")
    images, raw, manifests = zip(*read_batches(root, split))
    x = torch.from_numpy(np.concatenate(images))
    inputs = np.concatenate(raw)
    base = torch.from_numpy(inputs[:, 3:5]).float()
    clips = sum(manifests, [])
    if len(inputs) != sum(m["count"] for m in clips):
        raise ValueError("Incomplete clip candidates")
    offsets = np.cumsum([0] + [m["count"] for m in clips])
    results = {}
    avg = torch.zeros((len(x), 3))
    if teachers and (
        len(set(teachers)) != len(teachers) or not set(teachers) <= set(labels)
    ):
        raise ValueError("Missing or duplicate ensemble members")
    for label in ["baseline", *labels, *(["ensemble"] if teachers else [])]:
        adjusted = inputs.copy()
        if label == "ensemble":
            adjusted[:, 1:4] += avg.numpy()
        elif label != "baseline":
            net = restore(root, label, device)
            pred = predict(net, x, base, device)
            if not torch.isfinite(pred).all():
                raise ValueError("Nonfinite prediction")
            if label in teachers:
                avg += pred / len(teachers)
            adjusted[:, 1:4] += pred.numpy()
            del net
        rows = [
            score_clip(m, adjusted[a:b], impact_lookback)
            for m, a, b in zip(clips, offsets, offsets[1:])
        ]
        score = summarize(rows)
        if label != "baseline":
            score.update(comparison(rows, results["baseline"]["shots"]))
        results[label] = dict(summary=score, shots=rows)
        print(split, label, score, flush=True)
    report = dict(split=split, synthetic=True, teachers=teachers, results=results)
    if impact_lookback != 5:
        report["experimental_impact_lookback"] = impact_lookback
    return report


def benchmark(root, label, device):
    import torch

    from vision.scale_train import predict, read_batches, restore

    net = restore(root, label, device)
    x, raw, _ = next(read_batches(root, "regression"))
    images = torch.from_numpy(x[:20])
    base = torch.from_numpy(raw[:20, 3:5]).float()
    times = []
    for i in range(55):
        start = time.perf_counter()
        predict(net, images, base, device)
        if i >= 5:
            times.append(1000 * (time.perf_counter() - start))
    return dict(
        median_ms=float(np.median(times)),
        p95_ms=float(np.percentile(times, 95)),
        weight_bytes=(root / f"{label}.pt").stat().st_size,
    )


if __name__ == "__main__":
    from vision.scale_models import NAMES

    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("split", choices=["regression", "fresh", "benchmark"])
    p.add_argument("output", type=Path)
    p.add_argument("labels", nargs="+", choices=(*NAMES, "student"))
    p.add_argument("--teachers", nargs="+", choices=NAMES, default=[])
    p.add_argument("--device", default="mps")
    p.add_argument(
        "--impact-lookback",
        type=int,
        default=5,
        help="Maximum frames before first linked point for impact fitting",
    )
    a = p.parse_args()
    if a.split == "benchmark":
        report = {label: benchmark(a.root, label, a.device) for label in a.labels}
    else:
        report = evaluate(
            a.root, a.split, a.labels, a.teachers, a.device, a.impact_lookback
        )
    a.output.write_text(json.dumps(report, allow_nan=False, indent=2) + "\n")
