"""Fit independent stationary setup refiners on the three RTX camera zones.

These use the Trail portrait detector's local grayscale BallNet and acceptance
rule. The 192 square working images and automatic initial marks do not test
the native 464 by 192 portrait crop or a real user's placement. Only the two
designated stationary and empty poses are evaluated, with no acquisition task.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import numpy as np

from vision.portrait_detector import valid
from vision.rtx_ball import INDOOR, digest, save, summarize, targets
from vision.tee_registration import locate

SEED = 2657
EPOCHS = 10


def gray(image):
    import cv2

    if image.shape != (192, 192, 3) or image.dtype != np.uint8:
        raise ValueError("Expected a 192 square RGB zone")
    return cv2.cvtColor(image, cv2.COLOR_RGB2GRAY)


def patch(frame, xy):
    """Same half-pixel marks as portrait_detector.crop, with the RTX zone width."""
    x, y = np.floor(xy).astype(int)
    if not (15 <= x <= 175 and 15 <= y <= 175):
        raise ValueError("Setup mark clipped")
    return frame[y - 15 : y + 17, x - 15 : x + 17].copy(), np.array([x + 0.5, y + 0.5])


def proposal(image):
    """No simulator geometry or marks provided, also on the empty control."""
    score, x, y, radius = locate(image)
    image, center = patch(gray(image), (x, y))
    return image, center, [x, y, 2 * radius, score]


def samples(image, dot, rng, empty=None):
    """Jitter the measured disk for training. Exclude it from hard negatives."""
    import cv2

    if not np.isfinite(dot).all() or not 3 < dot[2] < 24:
        raise ValueError("Invalid training disk")
    frame = gray(image)
    xy, diameter = np.asarray(dot[:2]), dot[2]
    for delta in (np.clip(rng.normal(size=2), -3, 3), rng.uniform(-6, 6, 2)):
        crop, center = patch(frame, xy + delta)
        yield crop, [1, *((xy - center) / 4), (diameter - 11) / 6]
    # Choose a high contrast patch that cannot touch the disk, even at a corner.
    y, x = np.ogrid[15:176, 15:176]
    safe = (x + 0.5 - xy[0]) ** 2 + (y + 0.5 - xy[1]) ** 2 >= (25 + diameter / 2) ** 2
    contrast = cv2.subtract(cv2.blur(frame, (5, 5)), cv2.blur(frame, (25, 25)))
    scores = np.where(safe, contrast[15:176, 15:176], -1.0)
    j, i = np.unravel_index(scores.argmax(), scores.shape)
    yield patch(frame, (15 + i, 15 + j))[0], [0, 0, 0, 0]
    if empty is None:
        # No known empty indoor frame. Sample only geometric negatives.
        j, i = np.unravel_index(rng.choice(np.flatnonzero(safe)), safe.shape)
        negative = patch(frame, (15 + i, 15 + j))[0]
    else:
        negative = proposal(empty)[0]
    yield negative, [0, 0, 0, 0]


def seated(row, view):
    kind, dot = targets(row["shot"], view)[0]
    if kind != "setup":
        raise ValueError("Missing setup ball")
    return dot


def training(root, views):
    from vision.rtx_data import clips, indoor, labels

    records = labels(root, "train")
    rng = np.random.default_rng(SEED)
    rows = {v: [] for v in views}
    remaining = {(event, view) for event in records for view in views}
    for event, view, frames in clips(root, "train"):
        if (event, view) not in remaining:
            raise ValueError("Duplicate or unmatched training clip")
        remaining.remove((event, view))
        dot = seated(records[event], view)
        rows[view].extend(samples(frames[0], dot, rng, frames[4]))
    if remaining or not records:
        raise ValueError("Missing training clips")
    for view in views:
        rgb, xy, radius = indoor(root, view)
        for i in INDOOR:
            rows[view].extend(samples(rgb[i], (*xy, 2 * radius), rng))
    return rows, len(records)


def tensor(images):
    import torch

    return torch.from_numpy(np.stack(images))[..., None].expand(-1, -1, -1, 3)


def run(models, clips, device):
    """Only decoded pixels and camera routing enter either estimator."""
    import torch

    positions = {view: [] for view in models}
    predictions = {}
    for event, view, frames in clips:
        if view in predictions.setdefault(event, {}):
            raise ValueError("Duplicate camera")
        predictions[event][view] = {}
        for name, i in (("seated", 0), ("empty", 4)):
            crop, center, initial = proposal(frames[i])
            positions[view].append((event, name, crop, center, initial))
    with torch.inference_mode():
        for view, rows in positions.items():
            for i in range(0, len(rows), 192):
                batch = rows[i : i + 192]
                rgb = tensor([row[2] for row in batch]).to(device)
                output = models[view](rgb).cpu().numpy()
                for (event, name, _, center, initial), p in zip(
                    batch, output, strict=True
                ):
                    refined = None
                    if valid(p):
                        refined = [
                            *(center + 4 * p[1:3]).tolist(),
                            11 + 6 * float(p[3]),
                        ]
                    predictions[event][view][name] = dict(
                        initial=initial, refined=refined
                    )
    return predictions


def statistics(rows):
    stats = summarize(rows)
    residuals = [
        np.linalg.norm(np.subtract(t[:2], p[:2])) for t, p in rows if p is not None
    ]
    stats["p95_center_px"] = float(np.percentile(residuals, 95)) if residuals else None
    return stats


def evaluate(records, predictions, views):
    if (
        not records
        or set(records) != set(predictions)
        or any(set(p) != set(views) for p in predictions.values())
    ):
        raise ValueError("Incomplete setup roster")
    result = {}
    for view in views:
        baseline, refined, matched = [], [], []
        false = 0
        for event, row in records.items():
            truth = seated(row, view)
            p = predictions[event][view]
            first = p["seated"]
            baseline.append((truth, first["initial"]))
            refined.append((truth, first["refined"]))
            if first["refined"] is not None:
                matched.append(baseline[-1])
            false += int(p["empty"]["refined"] is not None)
        result[view] = dict(
            events=len(records),
            initial=statistics(baseline),
            refined=statistics(refined),
            initial_on_accepted=statistics(matched),
            false_on_empty=false,
        )
    return result


def train(root, device):
    from vision.scene_policy import deprecated

    deprecated("rtx_setup.train")


def _train_archived(root, device):
    import torch

    from vision.detect import optimize
    from vision.models.active.ball import BallNet
    from vision.rtx_data import VIEWS, clips, labels

    torch.set_num_threads(2)
    torch.manual_seed(SEED)
    out = root / "setup"
    out.mkdir()
    data, n = training(root, VIEWS)
    nets, models = {}, {}
    for view, rows in data.items():
        net = BallNet()
        x, y = zip(*rows, strict=True)
        values = torch.tensor(np.asarray(y, dtype=np.float32))
        optimize(net, tensor(x), values, EPOCHS, device)
        path = out / f"{view}.pt"
        torch.save(net.cpu().state_dict(), path)
        models[view] = dict(
            samples=len(rows), positives=int(values[:, 0].sum()), sha256=digest(path)
        )
        nets[view] = net.to(device).eval()
    # Development is descriptive only, after all fixed-length fits have ended.
    dev = run(nets, clips(root, "dev"), device)
    save(
        out / "training.json",
        dict(
            device=device,
            seed=SEED,
            epochs=EPOCHS,
            events=n,
            indoor_frames=INDOOR,
            models=models,
            development=evaluate(labels(root, "dev"), dev, VIEWS),
        ),
    )


def predict(root, device):
    import torch

    from vision.models.active.ball import BallNet
    from vision.rtx_data import VIEWS, clips

    out = root / "setup"
    log = out / "training.json"
    models = json.loads(log.read_text())["models"]
    nets = {}
    for view in VIEWS:
        path = out / f"{view}.pt"
        if digest(path) != models[view]["sha256"]:
            raise ValueError("Changed setup checkpoint")
        net = BallNet()
        net.load_state_dict(torch.load(path, map_location="cpu", weights_only=True))
        nets[view] = net.to(device).eval()
    path = out / "predictions.json"
    save(path, run(nets, clips(root, "test"), device))
    save(
        out / "receipt.json",
        dict(training=digest(log), predictions=digest(path), device=device),
    )


def score(root):
    from vision.rtx_data import VIEWS, labels

    out = root / "setup"
    receipt = json.loads((out / "receipt.json").read_text())
    for name in ("training", "predictions"):
        if receipt[name] != digest(out / (name + ".json")):
            raise ValueError("Changed frozen setup artifact")
    p = json.loads((out / "predictions.json").read_text())
    save(out / "scores.json", evaluate(labels(root, "test"), p, VIEWS))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("mode", choices=["train", "predict", "score"])
    parser.add_argument("--device", choices=["auto", "mps", "cpu"], default="auto")
    args = parser.parse_args()
    if args.mode == "score":
        score(args.root)
        return
    import cv2
    import torch

    cv2.setNumThreads(1)
    torch.set_num_threads(2)
    device = args.device
    if device == "auto":
        device = "mps" if torch.backends.mps.is_available() else "cpu"
    if args.mode == "train":
        train(args.root, device)
    else:
        predict(args.root, device)


if __name__ == "__main__":
    main()
