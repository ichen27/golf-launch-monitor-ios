"""Train and compare image refiners for Strike's post-capture ball candidates.

Inference uses only a 28 x 28 luma patch. The renderer supplies synthetic
labels for training and evaluation. Nothing here opens a held-out test split.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import numpy as np

from vision.strike_benchmark import BASE
from vision.strike_scene import (
    CX,
    CY,
    FPS,
    HEIGHT,
    LEAD,
    PANELS,
    _Camera,
    make_shot,
    render,
)

SIDE = 28


def crop(frame, xy):
    """Even patch centered at the half-pixel just above the floored coordinate."""
    x, y = np.floor(xy).astype(int)
    i = x - SIDE // 2 + 1
    j = y - SIDE // 2 + 1
    if i < 0 or j < 0 or i + SIDE > frame.shape[1] or j + SIDE > frame.shape[0]:
        return None
    return frame[j : j + SIDE, i : i + SIDE].copy()


def _projection(camera, swing, shot, frame):
    # Iterate the rolling scan to the time at the ball's own projected row.
    middle = frame / FPS - shot.impact_seconds
    t = middle
    for _ in range(5):
        ball = swing.pose(t)[0]
        x, y = camera.project(ball)
        t = middle + (y - CY) * shot.readout / HEIGHT
    depth = ((ball - camera.eye) @ camera.matrix.T)[2]
    radial = ((x - CX) ** 2 + (y - CY) ** 2) / camera.f**2
    diameter = 2 * swing.radius * camera.f / max(0.1, depth) * (1 + radial) ** 0.25
    return np.array([x, y, diameter])


def _examples(shot, tilt, shutter, training, detections=None):
    # Recreate the renderer camera for targets only, never as an input feature.
    swing = shot.swing()
    camera = _Camera(
        swing,
        tilt,
        np.random.default_rng([shot.seed, PANELS.index(shot.panel), 0x4D4154]),
    )
    rng = np.random.default_rng([shot.seed, 108])
    frames = render(shot, tilt, shutter)[3]
    for i, frame in enumerate(frames):
        if i > LEAD + 15:
            break
        if i < LEAD - 3 and i != LEAD - 10:
            continue
        truth = _projection(camera, swing, shot, i)
        xy = truth[:2]
        proposals = []
        if detections is not None:
            if i in detections:
                proposals.append(detections[i])
        elif (i == LEAD - 10 or i > LEAD) and truth[2] <= 24:
            for scale in [0.25, 0.83] if training else [0.25]:
                center = xy + rng.uniform(-scale, scale, 2)
                proposals.append(np.r_[center, truth[2]])
        # Use actual rendered hard negatives: moving hosel, blade highlights,
        # shaft, tee left behind after impact, and a static mat alignment line.
        if LEAD - 3 <= i <= LEAD + 4:
            _, _, face, basis, shaft = swing.pose(i / FPS - shot.impact_seconds)
            offsets = [
                basis[:, 1] * rng.uniform(-0.04, 0.04),
                shaft * 0.16 - 0.04 * basis[:, 1],
            ]
            center = camera.project(face + offsets[i % 2])
            if np.linalg.norm(center - xy) > 21:
                proposals.append(np.r_[center, 0.0])
        if i in (LEAD - 2, LEAD + 6):
            center = (
                [rng.uniform(50, 900), 437]
                if i < LEAD
                else camera.project(swing.origin)
            )
            if np.linalg.norm(center - xy) > 21:
                proposals.append(np.r_[center, 0.0])
        for p in proposals:
            pixels = crop(frame, p[:2])
            if pixels is None:
                continue
            delta = xy - (np.floor(p[:2]) + 0.5)
            if np.linalg.norm(p[:2] - xy) <= 3 and 12 <= truth[2] <= 24:
                yield (
                    pixels,
                    [1.0, *delta, (truth[2] - 18) / 3],
                    [*(p[:2] - xy), p[2] - truth[2], float(i <= LEAD)],
                )
            elif np.linalg.norm(p[:2] - xy) > 15:
                yield pixels, [0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0]


def generate(count):
    """Independently seeded training scenes. Keep crops only, never full clips."""
    if not 50 <= count <= 8000:
        raise ValueError("Expected 50–8000 training shots")
    import cv2

    cv2.setNumThreads(1)
    samples = []
    for i in range(count):
        panel = ("core",) * 6 + ("stress", "foam")
        name = panel[i % len(panel)]
        seed = BASE["train"] + 10000 * PANELS.index(name) + i
        shot = make_shot(seed, name)
        rng = np.random.default_rng([seed, 32])
        tilt = float(rng.choice([45, 58]))
        shutter = 1 / float(rng.choice([4500, 6000, 6000, 8000]))
        samples.extend(_examples(shot, tilt, shutter, True))
        if (i + 1) % 100 == 0:
            print("training renders", i + 1, "crops", len(samples), flush=True)
    return tuple(np.asarray(x) for x in zip(*samples))


def _calibration():
    rows = []
    for i in range(64):
        shot = make_shot(BASE["train"] + 8600 + i, "core")
        rows.extend(_examples(shot, (45, 58)[i % 2], 1 / 6000, False))
    return tuple(np.asarray(x) for x in zip(*rows))


def _development(path):
    samples = []
    shots = 0
    with path.open() as source:
        for line in source:
            row = json.loads(line)
            ref = row["ref"]
            seed, panel = ref["seed"], ref["panel"]
            start = BASE["dev"] + 10000 * PANELS.index(panel)
            if row["split"] != "dev" or not start <= seed < start + 10000:
                raise ValueError(
                    "Only development tracker proposals may select a model"
                )
            shot = make_shot(seed, panel)
            detections = {}
            for j, (x, y, d, t) in enumerate(row["pred"].get("raw_detections", [])):
                # Use an earlier unoccluded image to refine the stationary ball.
                frame = round(t * FPS) if j else LEAD - 10
                detections[frame] = np.array([x, y, d])
            samples.extend(
                _examples(shot, row["tilt"], 1 / row["shutter"], False, detections)
            )
            shots += 1
    if not samples or not any(s[1][0] for s in samples):
        raise ValueError("No development ball candidates")
    return shots, tuple(np.asarray(x) for x in zip(*samples))


def network(deep):
    from torch import nn

    w = 8 if deep else 4
    layers = [nn.Conv2d(1, w, 3, 2, 1), nn.ReLU()]
    if deep:
        layers += [nn.Conv2d(w, w, 3, 1, 1), nn.ReLU()]
    return nn.Sequential(
        *layers,
        nn.Conv2d(w, 2 * w, 3, 2, 1),
        nn.ReLU(),
        nn.Flatten(),
        nn.Linear(2 * w * 7 * 7, 6 * w),
        nn.ReLU(),
        nn.Linear(6 * w, 4),
    )


def _predict(model, pixels):
    import torch

    with torch.no_grad():
        x = torch.from_numpy(pixels)[:, None]
        return torch.cat([model(b.float() / 128 - 1) for b in x.split(128)]).numpy()


def _fit(model, data, epochs):
    import torch
    from torch.nn import functional as f

    pixels, target, _ = data
    x = torch.from_numpy(pixels)[:, None]
    y = torch.tensor(target, dtype=torch.float32)
    optimizer = torch.optim.AdamW(model.parameters(), lr=0.003)
    schedule = torch.optim.lr_scheduler.CosineAnnealingLR(
        optimizer, epochs, eta_min=0.00012
    )
    for epoch in range(epochs):
        total = 0.0
        for ix in torch.randperm(len(x)).split(160):
            b = x[ix].float() / 128 - 1
            truth = y[ix]
            pred = model(b)
            positive = truth[:, 0]
            score = f.binary_cross_entropy_with_logits(pred[:, 0], positive)
            regression = f.smooth_l1_loss(
                pred[:, 1:], truth[:, 1:], beta=0.08, reduction="none"
            )
            loss = 0.18 * score + (regression.sum(dim=1) * positive).mean()
            optimizer.zero_grad(set_to_none=True)
            loss.backward()
            optimizer.step()
            total += loss.item() * len(ix)
        schedule.step()
        if epoch % 3 == 2:
            print("epoch", epoch + 1, round(total / len(x), 5), flush=True)
    return model.eval()


def _calibrate(model, calibration):
    """Fold score and regression calibration into the last affine layer."""
    import torch
    from sklearn.linear_model import LogisticRegression

    pixels, truth, _ = calibration
    raw = _predict(model, pixels)
    positive = truth[:, 0] > 0
    platt = LogisticRegression(C=0.5).fit(raw[:, :1], positive)
    scales = [platt.coef_[0, 0]]
    biases = [platt.intercept_[0]]
    for j in range(1, 4):
        x = raw[positive, j]
        gain, bias = np.polyfit(x, truth[positive, j], 1)
        scales.append(gain)
        biases.append(bias)
    with torch.no_grad():
        layer = model[-1]
        factor = torch.tensor(scales, dtype=torch.float32)
        layer.weight.mul_(factor[:, None])
        layer.bias.mul_(factor).add_(torch.tensor(biases, dtype=torch.float32))


def _metrics(model, dev):
    """Conditional crop errors, before device setup and launch-fit gates.

    The positives are tracked proposals with an identifiable rendered ball.
    Negatives include sampled clutter. End-to-end coverage and false shots
    must be measured separately by running the full Swift benchmark.
    """
    pixels, truth, raw = dev
    scores = _predict(model, pixels)
    pos = truth[:, 0] > 0
    good = scores[:, 0] >= 2.2
    prediction = (scores[pos, 1:] - truth[pos, 1:]) * [1, 1, 3]
    original = raw[pos, :3]
    still = raw[pos, 3] > 0
    if not np.any(still) or np.all(still) or np.all(pos):
        raise ValueError("Need rest, flight and background examples for selection")
    shift = prediction - original
    diameter = 18 + scores[pos, 3] * 3
    choose = (
        good[pos]
        & (np.linalg.norm(shift[:, :2], axis=1) < 1.25)
        & (abs(shift[:, 2]) < 1.5)
        & (diameter >= 13)
        & (diameter <= 24)
    )

    def errors(residual):
        center = np.linalg.norm(residual[:, :2], axis=1)
        d = abs(residual[:, 2])
        return dict(
            center_mae=float(center.mean()),
            diameter_mae=float(d.mean()),
            rest_diameter_mae=float(d[still].mean()),
            flight_center_mae=float(center[~still].mean()),
        )

    return dict(
        parameters=sum(p.numel() for p in model.parameters()),
        positive=int(pos.sum()),
        negative=int((~pos).sum()),
        false_positive=int(good[~pos].sum()),
        false_negative=int((~good[pos]).sum()),
        refined=int(choose.sum()),
        tracker=errors(original),
        cnn=errors(prediction),
        combined=errors(original + 0.8 * shift * choose[:, None]),
    )


def run(data, output, dev_path, count, epochs):
    import torch

    from vision.strike_network import export_network

    torch.set_num_threads(2)
    calibration = _calibration()
    candidates = {}
    dev = None
    report = dict(
        train_shots=count,
        train_crops=len(data[0]),
        calibration_shots=64,
        epochs=epochs,
        models={},
    )
    for deep in (False, True):
        name = "deep" if deep else "light"
        torch.manual_seed(1216)
        print("training", name, flush=True)
        model = _fit(network(deep), data, epochs)
        _calibrate(model, calibration)
        if dev is None:
            report["dev_shots"], dev = _development(dev_path)
        metrics = _metrics(model, dev)
        print(name, metrics, flush=True)
        report["models"][name] = metrics
        candidates[name] = model

    def cost(name):
        metrics = report["models"][name]
        e = metrics["combined"]
        return (
            e["flight_center_mae"]
            + e["rest_diameter_mae"]
            + 0.25 * e["diameter_mae"]
            + metrics["false_positive"] / metrics["negative"]
        )

    name = "deep" if cost("deep") < 0.95 * cost("light") else "light"
    report["selected"] = name
    model = candidates[name]
    output.mkdir(parents=True, exist_ok=True)
    (output / "dev.json").write_text(
        json.dumps(report, indent=2, allow_nan=False) + "\n"
    )
    (output / "ball.json").write_text(
        json.dumps(export_network(model, side=SIDE, channels=1), allow_nan=False) + "\n"
    )
    print("selected", name, flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "dev", type=Path, help="Development audit JSONL with raw_detections"
    )
    parser.add_argument("output", type=Path)
    parser.add_argument("--count", type=int, default=540)
    parser.add_argument("--epochs", type=int, default=18)
    args = parser.parse_args()
    if args.epochs <= 0:
        parser.error("A positive epoch count is required")
    run(generate(args.count), args.output, args.dev, args.count, args.epochs)


if __name__ == "__main__":
    main()
