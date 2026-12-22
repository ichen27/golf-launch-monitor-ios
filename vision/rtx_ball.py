"""Fit and freeze three independent camera packs on rendered RGB zones.

Train, then predict from pixels, then score the saved decisions. PrecisionNet
only refines a proposed DenseBall center. Visibility is a geometric proxy, not
a measured mask. Errors are on returned, eligible centers in 192 px zones.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
from collections import Counter, defaultdict
from pathlib import Path

import numpy as np

EPOCHS = {"BallNet": 6, "DenseBall": 5, "PrecisionNet": 6}
FRAMES = (0, 4, *range(11, 27))
INDOOR = tuple(range(0, 85, 15))
RADIUS = 0.021335


def save(path, data):
    with path.open("x") as f:
        json.dump(data, f, allow_nan=False, sort_keys=True)
        f.write("\n")


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def targets(shot, view):
    """Reject clipped disks and possible club occlusions conservatively.

    Use the prescribed world pose for supervision only. A projected 85 mm
    radius around the head and an 11 mm shaft envelope approximate the
    silhouette. This intentionally discards some visible impact observations.
    """
    camera = shot["cameras"][view]
    if [camera["width"], camera["height"]] != [192, 192]:
        raise ValueError("Expected 192 px camera geometry")
    focal = camera["focal"]
    matrix = np.asarray(camera["matrix"])
    eye = np.asarray(camera["eye"])
    frames = [shot["frames"][i] for i in FRAMES]

    def project(points):
        xyz = (points - eye) @ matrix.T
        z = xyz[:, 2]
        scale = focal / np.maximum(z, 1e-6)
        xy = xyz[:, :2] * scale[:, None] * [1, -1] + 95.5
        return xy, scale, z

    balls = np.array([f["ball"] for f in frames])
    xy, scale, z = project(balls)
    radius = RADIUS * scale
    heads = np.array([f["head"] for f in frames])
    head, hscale, hz = project(heads)
    overlap = np.linalg.norm(xy - head, axis=1) < radius + 0.085 * hscale
    face = np.array([f["face"] for f in frames])
    base = heads - 0.011 * face[:, :, 0] - 0.044 * face[:, :, 1]
    sockets = np.array([f.get("socket", p) for f, p in zip(frames, base)])
    start, ss, sz = project(sockets)
    end, es, ez = project(sockets + 1.15 * np.array([f["shaft"] for f in frames]))
    direction = end - start
    t = ((xy - start) * direction).sum(1) / np.maximum((direction**2).sum(1), 1e-8)
    shaft = np.linalg.norm(xy - start - np.clip(t, 0, 1)[:, None] * direction, axis=1)
    overlap &= hz > 0
    overlap |= (sz > 0) & (ez > 0) & (shaft < radius + 0.011 * np.maximum(ss, es))
    out = {}
    for j, i in enumerate(FRAMES):
        if i == 4:
            out[i] = ("empty", None)
        elif z[j] <= 0 or np.any(abs(xy[j] - 95.5) > 95.5 - radius[j]):
            out[i] = ("outside_or_clipped", None)
        elif overlap[j]:
            out[i] = ("possible_cover", None)
        else:
            cls = (
                "setup"
                if i == 0
                else (
                    "airborne" if np.linalg.norm(balls[j] - balls[0]) > 1e-6 else "rest"
                )
            )
            out[i] = (cls, (*xy[j].tolist(), float(2 * radius[j])))
    return out


def samples(output, frame, ref, truth, rng):
    """Use the same patch coordinate conventions as the active models."""
    import cv2

    from vision.color_candidates import candidates
    from vision.trajectory_detail import crop

    def patch(center):
        return cv2.getRectSubPix(frame, (32, 32), tuple(map(float, center)))

    proposals = candidates(frame)
    if truth is not None:
        x, y, d = truth
        xy = np.array([x, y])
        proposed = next((p for p in proposals if np.linalg.norm(p - xy) < 5), None)
        for center in (xy + rng.uniform(-2, 2, 2), proposed):
            if center is not None:
                offset = (xy - center) / 4
                output["BallNet"].append((patch(center), [1, *offset, (d - 11) / 6]))
        for sigma in (0.55, 1.65):
            pair, point = crop(frame, ref, xy + rng.normal(0, sigma, 2))
            output["PrecisionNet"].append((pair, [*(xy - point), d - 12]))
        center = xy + rng.uniform(-23, 23, 2)
    else:
        center = rng.uniform(40, 152, 2)

    # Train against club and grass proposals as well as random background.
    negatives = [p for p in proposals if truth is None or np.linalg.norm(p - xy) > 24]
    if not negatives:
        p = rng.uniform(16, 175, 2)
        if truth is None or np.linalg.norm(p - xy) > 24:
            negatives.append(p)
    for p in negatives[:2]:
        output["BallNet"].append((patch(p), [0, 0, 0, 0]))
    left, top = np.clip(np.round(center / 2).astype(int) * 2 - 40, 0, 112)
    pair = [
        cv2.resize(
            im[top : top + 80, left : left + 80], (40, 40), interpolation=cv2.INTER_AREA
        )
        for im in (frame, ref)
    ]
    y = [x - left, y - top, d, 1] if truth is not None else [0, 0, 0, 0]
    output["DenseBall"].append((np.concatenate(pair, axis=-1), y))


def training(root, views, rng):
    from vision.rtx_data import clips, indoor, labels

    keys = labels(root, "train")
    seen = set()
    data = {v: {k: [] for k in EPOCHS} for v in views}
    for event, view, rgb in clips(root, "train"):
        if (event, view) in seen:
            raise ValueError("Repeated training input")
        seen.add((event, view))
        target = targets(keys[event]["shot"], view)
        if target[0][0] != "setup":
            raise ValueError("Missing setup on training shot")
        chosen = [0, 4]
        for indices, limit in [(range(11, 19), 1), (range(19, 27), 2)]:
            clear = [i for i in indices if target[i][1] is not None]
            rng.shuffle(clear)
            chosen.extend(clear[:limit])
        for i in chosen:
            samples(data[view], rgb[i], rgb[0], target[i][1], rng)
    if not keys or seen != {(event, v) for event in keys for v in views}:
        raise ValueError("Incomplete training inputs")
    for view in views:
        rgb, xy, r = indoor(root, view)
        for i in INDOOR:
            samples(data[view], rgb[i], rgb[150], (*xy, 2 * r), rng)
    return data, len(keys)


def networks(device):
    import cv2
    import torch

    from vision.models.active.ball import BallNet, DenseBall, PrecisionNet
    from vision.trajectory_net import loss

    cv2.setNumThreads(1)
    torch.set_num_threads(2)
    if device == "auto":
        device = "mps" if torch.backends.mps.is_available() else "cpu"
    return (
        device,
        {"BallNet": BallNet, "DenseBall": DenseBall, "PrecisionNet": PrecisionNet},
        loss,
    )


def optimize(name, net, pairs, device, dense_loss):
    import torch
    from torch.nn import functional as F

    x = torch.from_numpy(np.stack([a for a, _ in pairs]))
    y = torch.tensor(np.asarray([b for _, b in pairs], dtype=np.float32))
    pairs.clear()
    net.to(device).train()
    epochs = EPOCHS[name]
    opt = torch.optim.AdamW(
        net.parameters(), lr=0.0015 if name == "PrecisionNet" else 0.002
    )
    scheduler = torch.optim.lr_scheduler.CosineAnnealingLR(opt, epochs, eta_min=0.00012)
    axis = torch.arange(10) * 8 + 0.5
    grid = torch.stack(torch.meshgrid(axis, axis, indexing="xy"), -1).to(device)
    losses = []
    for epoch in range(epochs):
        total = torch.zeros((), device=device)
        for ids in torch.randperm(len(x)).split(128):
            row = y[ids].to(device)
            pred = net(x[ids].to(device))
            if name == "DenseBall":
                loss = dense_loss(pred, row, grid)
            elif name == "BallNet":
                error = F.smooth_l1_loss(
                    pred[:, 1:], row[:, 1:], reduction="none", beta=0.12
                )
                loss = (
                    F.binary_cross_entropy_with_logits(pred[:, 0], row[:, 0])
                    + 4 * (row[:, 0] * error.mean(1)).mean()
                )
            else:
                center, scale = pred
                delta = (center - row).abs()
                loss = (delta * torch.exp(-scale) + scale + 0.4 * delta).mean()
            opt.zero_grad(set_to_none=True)
            loss.backward()
            opt.step()
            total += loss.detach() * len(ids)
        scheduler.step()
        losses.append(total.item() / len(x))
        if not np.isfinite(losses[-1]):
            raise ValueError("Nonfinite training loss")
    return dict(samples=len(x), epochs=epochs, loss=losses)


def train(root, device):
    from vision.scene_policy import deprecated

    deprecated("rtx_ball.train")


def _train_archived(root, device):
    import torch

    from vision.rtx_data import VIEWS

    out = root / "ball"
    out.mkdir()
    seed = 17041
    torch.manual_seed(seed)
    device, models, dense_loss = networks(device)
    data, n = training(root, VIEWS, np.random.default_rng(seed))
    runs = {}
    for view in VIEWS:
        for name, cls in models.items():
            path = out / f"{view}-{name}.pt"
            net = cls()
            run = optimize(name, net, data[view][name], device, dense_loss)
            torch.save(net.cpu().state_dict(), path)
            runs[path.name] = dict(run, sha256=digest(path))
            print(
                view,
                name,
                run["samples"],
                "samples",
                run["epochs"],
                "epochs",
                flush=True,
            )
            del net
            if device == "mps":
                torch.mps.empty_cache()
    save(
        out / "training.json",
        dict(seed=seed, device=device, events=n, indoor_frames=INDOOR, models=runs),
    )


def infer(nets, poses, device):
    """Full-zone inference without calibration, labels or truth-based crops."""
    import cv2
    import torch

    from vision.color_candidates import candidates
    from vision.trajectory_detect import detect
    from vision.trajectory_precision import refine

    if poses.shape != (27, 192, 192, 3) or poses.dtype != np.uint8:
        raise ValueError("Expected native 27-pose camera record")
    frames = poses[list(FRAMES)]
    patches = []
    locations = []
    for i, image in enumerate(frames):
        for pt in candidates(image):
            patches.append(cv2.getRectSubPix(image, (32, 32), pt))
            locations.append((i, *pt))
    ball = [None] * len(frames)
    if patches:
        with torch.inference_mode():
            raw = nets["BallNet"](torch.from_numpy(np.stack(patches)).to(device))
            raw[:, 0] = raw[:, 0].sigmoid()
            for (i, u, v), (p, dx, dy, d) in zip(
                locations, raw.cpu().tolist(), strict=True
            ):
                diameter = 11 + 6 * d
                if (
                    p >= 0.65
                    and 3 < diameter < 26
                    and (ball[i] is None or p > ball[i][-1])
                ):
                    ball[i] = [u + dx * 4, v + dy * 4, diameter, p]
    low = np.stack(
        [cv2.resize(x, (96, 96), interpolation=cv2.INTER_AREA) for x in frames]
    )
    peaks = detect(nets["DenseBall"], low, device)
    dense = [[k[0]] if k and k[0][3] >= 0.50 else [] for k in peaks]
    fine = refine(nets["PrecisionNet"], frames, dense, device)
    return {
        "BallNet": ball,
        "DenseBall": [a[0] if a else None for a in dense],
        "PrecisionNet": [a[0][:4] if a else None for a in fine],
    }


def predict(root, device):
    import torch

    from vision.rtx_data import VIEWS, clips

    device, classes, _ = networks(device)
    out = root / "ball"
    metadata = json.loads((out / "training.json").read_text())
    models = {}
    for view in VIEWS:
        models[view] = {}
        for name, cls in classes.items():
            path = out / f"{view}-{name}.pt"
            if digest(path) != metadata["models"][path.name]["sha256"]:
                raise ValueError("Model changed after training")
            net = cls()
            net.load_state_dict(torch.load(path, map_location="cpu", weights_only=True))
            models[view][name] = net.to(device).eval()
    predictions = {}
    for event, view, poses in clips(root, "test"):
        if view in predictions.setdefault(event, {}):
            raise ValueError("Duplicate test input")
        predictions[event][view] = infer(models[view], poses, device)
    path = out / "predictions.json"
    save(path, predictions)
    save(
        out / "receipt.json",
        dict(
            predictions=digest(path),
            training=digest(out / "training.json"),
            device=device,
        ),
    )


def summarize(rows):
    n = len(rows)
    estimates = [(truth, pred) for truth, pred in rows if pred is not None]
    distance = [float(np.hypot(t[0] - p[0], t[1] - p[1])) for t, p in estimates]
    diam = [abs(t[2] - p[2]) for t, p in estimates]
    return dict(
        eligible=n,
        returned=len(estimates),
        no_read=n - len(estimates),
        within_3px=sum(e <= 3 for e in distance),
        center_error_px=float(np.mean(distance)) if estimates else None,
        diameter_mae_px=float(np.mean(diam)) if estimates else None,
    )


def evaluate(keys, predictions, views):
    if (
        not keys
        or set(keys) != set(predictions)
        or any(set(row) != set(views) for row in predictions.values())
    ):
        raise ValueError("Incomplete test roster")
    result = {}
    for view in views:
        records = {name: defaultdict(list) for name in EPOCHS}
        exclusions = Counter()
        false = Counter()
        for event, label in keys.items():
            target = targets(label["shot"], view)
            p = predictions[event][view]
            if set(p) != set(EPOCHS) or any(len(a) != len(FRAMES) for a in p.values()):
                raise ValueError("Missing detector decisions")
            for j, i in enumerate(FRAMES):
                kind, truth = target[i]
                if truth is None:
                    exclusions[kind] += 1
                for model, returns in p.items():
                    returned = returns[j]
                    if kind == "empty":
                        false[model] += int(returned is not None)
                    if truth is not None:
                        row = (truth, returned)
                        records[model]["all"].append(row)
                        records[model][kind].append(row)
                        records[model]["club:" + label["club"]].append(row)
        counts = {}
        for name, groups in records.items():
            counts[name] = dict(
                false_on_empty=false[name],
                by_club={
                    k[5:]: summarize(rows)
                    for k, rows in groups.items()
                    if k.startswith("club:")
                },
                **{
                    k: summarize(groups[k])
                    for k in ("all", "setup", "airborne", "rest")
                },
            )
        result[view] = dict(events=len(keys), excluded=dict(exclusions), models=counts)
    return result


def score(root):
    from vision.rtx_data import VIEWS, labels

    out = root / "ball"
    receipt = json.loads((out / "receipt.json").read_text())
    for k in ("training", "predictions"):
        if receipt[k] != digest(out / (k + ".json")):
            raise ValueError("Changed frozen artifact")
    predictions = json.loads((out / "predictions.json").read_text())
    result = evaluate(labels(root, "test"), predictions, VIEWS)
    save(out / "scores.json", result)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("mode", choices=["train", "predict", "score"])
    p.add_argument("--device", choices=["auto", "cpu", "mps"], default="auto")
    args = p.parse_args()
    if args.mode == "train":
        train(args.root, args.device)
    elif args.mode == "predict":
        predict(args.root, args.device)
    else:
        score(args.root)


if __name__ == "__main__":
    main()
