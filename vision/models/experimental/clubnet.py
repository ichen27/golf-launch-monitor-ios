"""ClubNet. Localize the head before impact, then learn delivery from its timed track."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from pathlib import Path

import cv2
import numpy as np
import torch
from torch import nn

from vision.motion_data import camera, checked_bursts

CENTER = np.array([75.0, 0.0, -3.0])
SPREAD = np.array([20.0, 6.0, 5.0])


def locator():
    blocks = []
    for n, m in [(2, 12), (12, 20), (20, 32), (32, 32)]:
        blocks.extend(
            [
                nn.Conv2d(n, m, 3, 2 if n in (2, 12) else 1, 1, bias=False),
                nn.BatchNorm2d(m),
                nn.ReLU(),
            ]
        )
    return nn.Sequential(*blocks, nn.Conv2d(32, 1, 1))


def regressor(size):
    return nn.Sequential(
        nn.Linear(size, 64), nn.SiLU(), nn.Linear(64, 48), nn.SiLU(), nn.Linear(48, 3)
    )


def inputs(images):
    if images.ndim != 3 or images.shape[1:] != (160, 320) or len(images) < 3:
        raise ValueError("Expected at least three 320 by 160 club images")
    x = np.asarray(
        [cv2.resize(im, (160, 80), interpolation=cv2.INTER_AREA) for im in images],
        np.float32,
    )
    return np.stack([(x - 110) / 70, (x - x.mean(0)) / 40], axis=1)


def peaks(logits):
    # Refine the strongest peak with nearby cells only.
    maps = logits.reshape(-1, 800)
    y, x = np.mgrid[:20, :40].reshape(2, -1)
    index = maps.argmax(1)[:, None]
    near = (abs(index // 40 - y) <= 1) & (abs(index % 40 - x) <= 1)
    scores = maps - maps.max(axis=1, keepdims=True)
    weights = np.exp(scores) * near
    loc = (weights @ np.stack([x, y], axis=1)) / weights.sum(axis=1, keepdims=True)
    return loc * 8 + 3.5, maps.max(axis=1)


def features(loc, conf, times, ball, origin, pose, rate):
    """No collision time or club ID. Fit timed optical motion relative to the ball."""
    good = conf > -1.5
    if good.sum() < 2 or np.any(np.diff(times) <= 0):
        return None
    cam = camera(pose, 1, rate)
    pixel = loc[good] + origin
    t = times[good] + cam.readout * ((pixel[:, 1] + 0.5) / cam.height - 0.5)
    t = (t - t[-1]) * 1000
    if -t[0] < 3 or np.any(np.diff(t) <= 0):
        return None
    size = np.linalg.norm(cam.eye) / cam.focal
    coords = (pixel - ball) * size * 1000
    v, b = np.polyfit(t, coords, 1)
    residual = coords - (b + t[:, None] * v)
    span = np.ptp(coords, axis=0)
    if np.linalg.norm(span) < 12:
        return None
    return np.r_[
        pose,
        rate / 240,
        len(t),
        t[0],
        *v,
        *b,
        *span,
        *residual[0],
        *residual[-1],
        *residual.std(0),
        *coords[0],
        *coords[-1],
        conf[good].mean(),
    ]


def training_data(folder):
    inputs_all = []
    centers = []
    records = []
    for path in checked_bursts(folder, "club", training=True):
        with np.load(path) as d:
            inputs_all.append(inputs(d["images"]))
            centers.append(d["center"])
            records.append(
                ([d[k] for k in ("times", "ball", "origin", "pose", "rate")], d["goal"])
            )
    return np.concatenate(inputs_all), np.concatenate(centers), records


def train(folder, out, device, epochs):
    from vision.scene_policy import deprecated

    deprecated("clubnet.train")


def _train_archived(folder, out, device, epochs):
    torch.manual_seed(73)
    torch.set_num_threads(3)
    x, center, rows = training_data(folder)
    y, xg = np.mgrid[:20, :40] * 8 + 3.5
    dist = (center[:, 0, None, None] - xg) ** 2 + (center[:, 1, None, None] - y) ** 2
    target = torch.tensor(np.exp(-dist / 65), dtype=torch.float32, device=device)
    images = torch.from_numpy(x).to(device)
    net = locator().to(device)
    opt = torch.optim.AdamW(net.parameters(), lr=0.003)
    for e in range(epochs):
        net.train()
        for batch in torch.randperm(len(x), device=device).split(128):
            logits = net(images[batch])[:, 0]
            label = target[batch]
            # Focal weighting limits the influence of the many turf pixels.
            loss = (
                nn.functional.binary_cross_entropy_with_logits(
                    logits, label, reduction="none"
                )
                * (logits.sigmoid() - label).abs().square()
            ).sum() / len(batch)
            opt.zero_grad()
            loss.backward()
            opt.step()
        print("locator", e + 1, float(loss.detach()), flush=True)
    net.eval()
    with torch.no_grad():
        loc, conf = peaks(torch.cat([net(b) for b in images.split(128)]).cpu().numpy())
    print(
        "training pixel median",
        np.median(np.linalg.norm(loc - center, axis=-1)),
        flush=True,
    )
    samples = []
    labels = []
    i = 0
    for args, goal in rows:
        j = i + len(args[0])
        f = features(loc[i:j], conf[i:j], *args)
        if f is not None:
            samples.append(f)
            labels.append(goal)
        i = j
    mean = np.mean(samples, axis=0)
    scale = np.std(samples, axis=0).clip(min=1e-5)
    X = torch.tensor((samples - mean) / scale, dtype=torch.float32)
    Y = torch.tensor((labels - CENTER) / SPREAD, dtype=torch.float32)
    reg = regressor(len(mean))
    opt = torch.optim.AdamW(reg.parameters(), lr=0.004)
    for epoch in range(110):
        for idx in torch.randperm(len(X)).split(128):
            error = nn.functional.smooth_l1_loss(
                reg(X[idx]), Y[idx], beta=0.3, reduction="none"
            )
            loss = (error * torch.tensor([3, 1, 1])).mean()
            opt.zero_grad()
            loss.backward()
            opt.step()
    torch.save(
        dict(
            net=net.cpu().state_dict(),
            reg=reg.state_dict(),
            mean=torch.from_numpy(mean),
            scale=torch.from_numpy(scale),
            baseline=torch.tensor(np.median([r[1] for r in rows], axis=0)),
        ),
        out,
    )


class ClubNet:
    def __init__(self, path):
        d = torch.load(path, map_location="cpu", weights_only=True)
        self.net = locator().eval()
        self.net.load_state_dict(d["net"])
        self.mean = d["mean"].numpy()
        self.scale = d["scale"].numpy()
        self.baseline = d["baseline"].numpy()
        self.reg = regressor(len(self.mean)).eval()
        self.reg.load_state_dict(d["reg"])

    @torch.inference_mode()
    def predict(self, images, times, ball, origin, pose, rate):
        loc, conf = peaks(self.net(torch.from_numpy(inputs(images))).numpy())
        f = features(loc, conf, times, ball, origin, pose, rate)
        centers = [p.tolist() if c > -1.5 else None for p, c in zip(loc, conf)]
        if f is None:
            return None, centers
        x = torch.tensor((f - self.mean) / self.scale, dtype=torch.float32)
        result = self.reg(x).numpy() * SPREAD + CENTER
        if not np.isfinite(result).all() or not 10 < result[0] < 150:
            return None, centers
        return result, centers


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--device", default="cpu")
    p.add_argument("--epochs", type=int, default=14)
    a = p.parse_args()
    train(a.folder, a.out, a.device, a.epochs)


if __name__ == "__main__":
    main()
