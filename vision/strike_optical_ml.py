"""Fit conservative confidence gates for the on-device optical spin search.

Input is StrikeAudit JSONL compiled with STRIKE_TRAINING. Detections and
competing registration scores come from pixels. Only training and development
scoring use simulated truth. Neither head predicts a new spin value.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import numpy as np

from vision.strike_benchmark import BASE, PANELS
from vision.strike_network import export_network

THRESHOLD = 0.75
SEED = 2718


def load(path, split, limit=None):
    if split not in ("train", "dev"):
        raise ValueError("Optical selection uses only train and dev")
    rows = []
    seen = set()
    with Path(path).open() as source:
        for line in source:
            row = json.loads(line)
            ref = row["ref"]
            panel = ref["panel"]
            start = BASE[split] + 10000 * PANELS.index(panel)
            key = (ref["seed"], row["tilt"], row["shutter"])
            if (
                row["split"] != split
                or not start <= ref["seed"] < start + 9000
                or (split == "train" and panel != "core")
                or key in seen
            ):
                raise ValueError("Wrong split, panel, seed or duplicate shot")
            seen.add(key)
            x = features(row)
            if x is not None and (
                len(x) != 17
                or not np.isfinite(x).all()
                or min(x[3:6]) <= 0
                or x[14] <= 0
                or x[15] <= 0
                or x[2] not in (0, 1)
            ):
                raise ValueError("Invalid optical diagnostics")
            rows.append(row)
            if limit and len(rows) == limit:
                break
    if not rows or not any(features(r) is not None for r in rows):
        raise ValueError("No optical candidates. Compile with STRIKE_TRAINING")
    return rows


def features(row):
    return row["pred"].get("optical_features")


def inputs(x):
    """Match StrikeRotation's fixed normalization. No labels or club IDs."""
    return [
        abs(x[1]) / 45,
        x[3] / x[5],
        x[4] / x[3],
        x[5] / 32,
        x[6] / x[14],
        x[7] / x[5],
        x[8],
        x[9] / 7,
        x[10],
        x[11] / 3,
        x[12],
        x[13],
        x[16],
    ]


def eligible(x):
    """A confidence head may only recover physically supported fits."""
    return (
        600 <= x[0] < 0.47 * x[15]
        and abs(x[1]) <= 60
        and x[3] >= 4
        and x[6] >= 4
        and x[7] >= max(8, int(x[5]) // 2)
        and x[8] > 0.45
        and x[9] >= 2
        and (x[10] or (x[9] >= 4 and x[11] * x[15] / x[0] < 7.5))
        and x[11] >= 1
        and x[12] < 0.96
        and x[13] < 0.8
    )


def errors(row):
    x, ref = features(row), row["ref"]
    return abs(x[0] - ref["spin_rpm"]), abs(x[1] - ref["axis_deg"])


def good(row):
    rpm, axis = errors(row)
    return row["ref"]["marked"] and rpm <= 250 and axis <= 6


def train(rows, hidden):
    from vision.scene_policy import deprecated

    deprecated("strike_optical_ml.train")


def _train_archived(rows, hidden):
    """Full-batch cross entropy. Training includes ambiguous registration peaks."""
    import torch
    from torch import nn

    if any(r["split"] != "train" for r in rows):
        raise ValueError("Expected training shots only")
    candidates = [r for r in rows if features(r) is not None]
    if len(candidates) < 60:
        raise ValueError("Too few training candidates")
    x = torch.tensor([inputs(features(r)) for r in candidates], dtype=torch.float32)
    y = torch.tensor([[float(good(r))] for r in candidates])
    if y.min() == y.max():
        raise ValueError("Training requires positive and negative candidates")
    torch.manual_seed(SEED)
    width = x.shape[1]
    model = (
        nn.Sequential(nn.Linear(width, hidden), nn.Tanh(), nn.Linear(hidden, 1))
        if hidden
        else nn.Sequential(nn.Linear(width, 1))
    )
    # Use plain, deterministic full-batch gradient descent on CPU.
    for _ in range(450):
        model.zero_grad()
        loss = nn.functional.binary_cross_entropy_with_logits(model(x), y)
        loss.backward()
        with torch.no_grad():
            for p in model.parameters():
                p.add_(p.grad, alpha=-0.2)
    model.append(nn.Sigmoid())
    return model.eval()


def predictions(rows, model):
    import torch

    x = [inputs(features(r)) if features(r) else [0.0] * 13 for r in rows]
    with torch.no_grad():
        return model(torch.tensor(x, dtype=torch.float32)).flatten().tolist()


def scores(rows, accepted):
    reads = [r for r, yes in zip(rows, accepted, strict=True) if yes]
    error = np.array([errors(r) for r in reads])
    return {
        "attempts": len(rows),
        "marked": sum(int(r["ref"]["marked"]) for r in rows),
        "reads": len(reads),
        "no_read": len(rows) - len(reads),
        "within_250rpm_6deg": sum(int(good(r)) for r in reads),
        "unmarked_reads": sum(not r["ref"]["marked"] for r in reads),
        "large_error": sum(int(rpm > 500 or axis > 12) for rpm, axis in error),
        "mae_rpm_axis": error.mean(axis=0).tolist() if reads else None,
        "worst_rpm_axis": error.max(axis=0).tolist() if reads else None,
    }


def compare(train_rows, dev):
    import torch

    if any(r["split"] != "dev" for r in dev):
        raise ValueError("Expected development shots only")
    torch.set_num_threads(1)
    nets = {name: train(train_rows, h) for name, h in (("linear", 0), ("mlp", 8))}
    vectors = [features(r) for r in dev]
    baseline = [x is not None and bool(x[2]) for x in vectors]
    methods = {"current": baseline}
    # Ablate the classifier entirely to isolate gains from geometric changes.
    methods["eligible_only"] = [
        yes or (x is not None and eligible(x))
        for x, yes in zip(vectors, baseline, strict=True)
    ]
    methods["rule"] = [
        yes
        or (
            x is not None
            and eligible(x)
            and x[12] < 0.8
            and x[3] >= max(5, 0.33 * x[5])
        )
        for x, yes in zip(vectors, baseline, strict=True)
    ]
    for name, net in nets.items():
        confidence = predictions(dev, net)
        methods[name] = [
            yes or (x is not None and eligible(x) and p >= THRESHOLD)
            for x, yes, p in zip(vectors, baseline, confidence, strict=True)
        ]
    results = {}
    for name, accepted in methods.items():
        by_panel = {}
        for panel in PANELS:
            indices = [i for i, r in enumerate(dev) if r["ref"]["panel"] == panel]
            if indices:
                by_panel[panel] = scores(
                    [dev[i] for i in indices], [accepted[i] for i in indices]
                )
        results[name] = dict(overall=scores(dev, accepted), panels=by_panel)
    # Freeze one model based on additional precise readings. No new gross
    # errors or plain-ball returns. Prefer the linear gate on a tie.
    best = results["current"]["overall"]
    selected = None
    for name in nets:
        score = results[name]["overall"]
        if (
            score["unmarked_reads"] == 0
            and score["large_error"] <= best["large_error"]
            and score["within_250rpm_6deg"] > best["within_250rpm_6deg"]
        ):
            best = score
            selected = name
    report = dict(
        source="rendered 240 fps training and development only",
        seed=SEED,
        threshold=THRESHOLD,
        training_attempts=len(train_rows),
        training_candidates=sum(features(r) is not None for r in train_rows),
        comparison=results,
        selected=selected,
    )
    return report, export_network(nets[selected]) if selected else None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("training", type=Path)
    parser.add_argument("development", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--train-limit", type=int)
    args = parser.parse_args()
    report, model = compare(
        load(args.training, "train", args.train_limit), load(args.development, "dev")
    )
    args.output.mkdir(parents=True, exist_ok=True)
    if model:
        with (args.output / "optical.json").open("x") as out:
            json.dump(model, out, allow_nan=False)
    with (args.output / "dev.json").open("x") as out:
        json.dump(report, out, allow_nan=False, indent=2)
    print(json.dumps({k: v["overall"] for k, v in report["comparison"].items()}))


if __name__ == "__main__":
    main()
