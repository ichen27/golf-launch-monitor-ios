"""Train Strike's image-only club refinement on simulated 240 fps traces.

The Swift audit supplies the time and location of the last three visible
leading edges. Regenerate those exact images, using reference delivery only
as supervision. Dev rows choose a network and enable useful corrections.

Run with --train train.jsonl --dev dev.jsonl --out <directory>. Both files
must come from StrikeAudit with the same baseline StrikeFit and no neural
refinements. Non-core dev panels stay out of model selection.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from dataclasses import dataclass
from pathlib import Path

import numpy as np

from vision.strike_benchmark import BASE
from vision.strike_scene import FPS, FRAMES, HEIGHT, WIDTH, make_shot, render

KEYS = ("club_mps", "path_deg", "face_deg", "lateral_mm")
SCALES = np.array([1.5, 3.0, 1.5, 6.0], dtype=np.float32)
SIDE = 32
CHANNELS = 3


@dataclass
class Example:
    head: np.ndarray
    negative: np.ndarray
    wood: bool
    residual: np.ndarray


def validate(row, split):
    ref = row["ref"]
    if (
        split not in ("train", "dev")
        or row["split"] != split
        or ref["panel"] != "core"
        or not BASE[split] <= ref["seed"] < BASE[split] + 9000
        or row["tilt"] != 58
        or row["shutter"] != 6000
    ):
        raise ValueError(
            "Expected disjoint Strike core train/dev seeds at 58° and 1/6000 s"
        )


def crop(frame, x, y, diameter):
    """Resample four resting ball diameters. More of the head is behind the edge."""
    grid = np.arange(SIDE) - 15.5
    px = np.floor(x + 0.5 + (grid - 7) * (diameter / 8)).astype(int)
    py = np.floor(y + 0.5 + grid * (diameter / 8)).astype(int)
    return frame[np.ix_(py.clip(0, HEIGHT - 1), px.clip(0, WIDTH - 1))]


def images(prediction, frames):
    points = prediction.get("clubPoints", [])[-CHANNELS:]
    if len(points) != CHANNELS:
        return None
    diameter = prediction["rest"][2]
    indices = [round(p[2] * FPS) for p in points]
    if (
        not 13 <= diameter <= 23
        or not 0 < indices[0] < indices[1] < indices[2] < FRAMES
        or any(not (0 <= x < WIDTH and 0 <= y < HEIGHT) for x, y, *_ in points)
    ):
        return None
    head, negative = [], []
    for index, frame in enumerate(frames):
        if index in indices:
            x, y, *_ = points[len(head)]
            head.append(crop(frame, x, y, diameter))
            # A nearby crop can still contain the shaft and textured mat.
            shift = -1 if y > 6 * diameter else 1
            negative.append(crop(frame, x, y + shift * 5 * diameter, diameter))
        if index == indices[-1]:
            return np.stack(head), np.stack(negative)
    raise ValueError("Incomplete rendered sequence")


def example(row, split):
    validate(row, split)
    p, ref = row["pred"], row["ref"]
    if not p.get("clubPoints"):
        return None
    shot = make_shot(ref["seed"], ref["panel"])
    _, _, _, frames = render(shot, row["tilt"], 1 / row["shutter"])
    pixels = images(p, frames)
    if pixels is None:
        return None
    residual = np.array([ref[k] - p.get(k, np.nan) for k in KEYS], dtype=np.float32)
    return Example(*pixels, ref["club"] == "driver", residual)


def collect(rows, split):
    samples = []
    seen = set()
    for row in rows:
        if row["ref"]["panel"] != "core":
            continue
        seed = row["ref"]["seed"]
        if seed in seen:
            raise ValueError("Duplicate seed")
        seen.add(seed)
        if (item := example(row, split)) is not None:
            samples.append(item)
        if len(seen) % 100 == 0:
            print(split, len(seen), "shots,", len(samples), "head tracks", flush=True)
    if not samples:
        raise ValueError("No eligible tracked club images")
    return samples, len(seen)


def model(large):
    from torch import nn

    layers = (
        [
            nn.Conv2d(3, 12, 5, stride=2, padding=2),
            nn.ReLU(),
            nn.Conv2d(12, 16, 3, padding=1),
            nn.ReLU(),
            nn.Conv2d(16, 24, 3, stride=2, padding=1),
            nn.ReLU(),
        ]
        if large
        else [
            nn.Conv2d(3, 6, 3, stride=2, padding=1),
            nn.ReLU(),
            nn.Conv2d(6, 10, 3, stride=2, padding=1),
            nn.ReLU(),
        ]
    )
    width, hidden = (24, 40) if large else (10, 24)
    return nn.Sequential(
        *layers,
        nn.AvgPool2d(2),
        nn.Flatten(),
        nn.Linear(4 * 4 * width, hidden),
        nn.ReLU(),
        nn.Linear(hidden, 3 + len(KEYS)),
    )


def tensors(samples):
    """Luma is centered separately for each frame. Never feed metadata or labels."""
    import torch

    head = np.stack([r.head for r in samples])
    neg = np.stack([r.negative for r in samples])
    values = torch.from_numpy(np.concatenate([head, neg])).float()
    values = (values - values.mean((2, 3), keepdim=True)) / 64
    classes = torch.tensor([1 + int(r.wood) for r in samples] + [0] * len(samples))
    residual = np.stack([r.residual for r in samples])
    valid = np.isfinite(residual)
    expected = torch.from_numpy(np.nan_to_num(residual / SCALES)).clamp(-3, 3)
    mask = torch.from_numpy(valid)
    return values, classes, expected, mask


def train(data, large, epochs):
    from vision.scene_policy import deprecated

    deprecated("strike_club_ml.train")


def _train_archived(data, large, epochs):
    import torch
    from torch.nn import functional as F

    torch.manual_seed(713)
    net = model(large)
    optimizer = torch.optim.AdamW(net.parameters(), lr=0.003)
    schedule = torch.optim.lr_scheduler.CosineAnnealingLR(optimizer, epochs)
    values, classes, targets, mask = data
    n = len(classes) // 2
    for _ in range(epochs):
        for positive in torch.randperm(n).split(48):
            indices = torch.cat([positive, positive + n])
            image = values[indices]
            image = image * (0.8 + 0.4 * torch.rand(len(image), 1, 1, 1))
            prediction = net(image + 0.03 * torch.randn_like(image))
            classification = F.cross_entropy(
                prediction[:, :3], classes[indices], label_smoothing=0.015
            )
            delta = F.smooth_l1_loss(
                prediction[: len(positive), 3:], targets[positive], reduction="none"
            )
            support = mask[positive]
            loss = classification + 2 * (
                delta * support
            ).sum() / support.sum().clamp_min(1)
            optimizer.zero_grad(set_to_none=True)
            loss.backward()
            optimizer.step()
        schedule.step()
    return net.eval()


def score(net, data, samples):
    """Only ship heads with a meaningful dev improvement over the fitted baseline."""
    import torch

    values, classes, _, _ = data
    n = len(samples)
    with torch.no_grad():
        output = net(values)
        probabilities = output[:, :3].softmax(1).numpy()
        changes = output[:n, 3:].numpy() * SCALES
    support = 1 - probabilities[:, 0] >= 0.85
    wood = probabilities[:n, 2] > probabilities[:n, 1]
    truth = classes[:n].numpy() == 2
    positive = support[:n]
    valid_wood = positive & truth
    valid_iron = positive & ~truth
    report = {
        "parameters": sum(p.numel() for p in net.parameters()),
        "tracked": n,
        "accepted": int(positive.sum()),
        "negative_crops_accepted": int(support[n:].sum()),
        "wood": int(valid_wood.sum()),
        "wood_correct": int(wood[valid_wood].sum()),
        "iron": int(valid_iron.sum()),
        "iron_correct": int((~wood[valid_iron]).sum()),
        "metrics": {},
    }
    residuals = np.stack([r.residual for r in samples])
    gains = np.zeros(len(KEYS), dtype=np.float32)
    for k, name in enumerate(KEYS):
        allowed = positive & (np.abs(changes[:, k]) <= 2 * SCALES[k])
        ok = np.isfinite(residuals[:, k])
        if not ok.any():
            continue
        before = np.abs(residuals[ok, k])
        after = np.abs(residuals[ok, k] - np.where(allowed, changes[:, k], 0)[ok])
        use = bool(
            len(before) >= 40
            and after.mean() < 0.95 * before.mean()
            and np.percentile(after, 90) <= np.percentile(before, 90) * 1.05
        )
        gains[k] = SCALES[k] if use else 0
        report["metrics"][name] = {
            "readings": len(before),
            "baseline_mae": float(before.mean()),
            "cnn_mae": float(after.mean()),
            "baseline_p90": float(np.percentile(before, 90)),
            "cnn_p90": float(np.percentile(after, 90)),
            "enabled": use,
        }
    # Assign the same cost to a missed true proposal, wrong family, or false
    # acceptance. Prefer the smaller CNN within one point on this score.
    mistakes = (
        (~positive).sum() + (positive & (wood != truth)).sum() + support[n:].sum()
    )
    report["proposal_errors"] = int(mistakes)
    report["score"] = float(mistakes / n) + sum(
        (v["cnn_mae"] / max(0.001, v["baseline_mae"]) - 1) / len(KEYS)
        for v in report["metrics"].values()
        if v["enabled"]
    )
    # Fold physical units and disabled output channels into the last layer.
    factors = torch.from_numpy(gains)
    with torch.no_grad():
        net[-1].weight[3:].mul_(factors[:, None])
        net[-1].bias[3:].mul_(factors)
    return report


def run(training, development, out, epochs=16):
    import torch

    from vision.strike_network import export_network

    torch.set_num_threads(1)
    data, dev = tensors(training[0]), tensors(development[0])
    out.mkdir(parents=True, exist_ok=True)
    report = {
        "split": "dev",
        "scope": "synthetic core, 58 degrees, 240 fps, 1/6000 s",
        "task": "recheck three aligned crops from existing club tracks",
        "controls": "one nearby off-head stack per track, no full-frame search",
        "selection": "lower score wins, prefer small within 0.01",
        "family_labels": ["iron including wedge", "driver"],
        "train_attempts": training[1],
        "train_tracked": len(training[0]),
        "dev_attempts": development[1],
        "epochs": epochs,
        "candidates": {},
    }
    best = None
    for name in ["small", "large"]:
        net = train(data, name == "large", epochs)
        candidate = score(net, dev, development[0])
        report["candidates"][name] = candidate
        print(name, candidate, flush=True)
        if best is None or candidate["score"] < best - 0.01:
            selected = export_network(net, side=SIDE, channels=CHANNELS)
            report["selected"] = name
            best = candidate["score"]
    (out / "club.json").write_text(json.dumps(selected, allow_nan=False))
    (out / "dev.json").write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")


def main():
    import cv2

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--train", type=Path, required=True)
    parser.add_argument("--dev", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--epochs", type=int, default=16)
    args = parser.parse_args()
    cv2.setNumThreads(1)
    if args.epochs < 1:
        parser.error("Expected a positive epoch count")
    with args.train.open() as source:
        training = collect(map(json.loads, source), "train")
    with args.dev.open() as source:
        dev = collect(map(json.loads, source), "dev")
    run(training, dev, args.out, args.epochs)


if __name__ == "__main__":
    main()
