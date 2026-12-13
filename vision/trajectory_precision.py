"""Correct dense detections with a high-resolution crop and estimate scale of error."""

import argparse
import json
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import cv2
import numpy as np
import torch
from torch import nn

from vision.trajectory_data import paths
from vision.trajectory_detail import crop
from vision.trajectory_detect import read_frames
from vision.trajectory_net import block


class PrecisionNet(nn.Module):
    def __init__(self):
        super().__init__()
        self.encoder = nn.Sequential(
            block(6, 24, 2),
            block(24, 32),
            block(32, 48, 2),
            block(48, 48),
            block(48, 64, 2),
            block(64, 64),
            nn.Flatten(),
            nn.Linear(1024, 192),
            nn.SiLU(),
            nn.Linear(192, 6),
        )

    def forward(self, x):
        a, b = (x.permute(0, 3, 1, 2).float() / 255 - 0.5).chunk(2, dim=1)
        result = self.encoder(torch.cat([a, a - b], dim=1))
        return result[:, :3], result[:, 3:].clamp(-4.5, 2)


def train(root, device, epochs):
    torch.manual_seed(842)
    inputs, targets, seeds = [], [], []
    for path in sorted((root / "detail").glob("*.npz")):
        with np.load(path, allow_pickle=False) as data:
            seeds.extend(data["seeds"])
            inputs.append(data["x"])
            targets.append(data["y"])
    if seeds != [
        int(p.stem) for name in ("crop", "training") for p in paths(root, name)
    ]:
        raise ValueError("Incomplete or mixed data")
    samples = torch.from_numpy(np.concatenate(inputs))
    labels = torch.from_numpy(np.concatenate(targets))
    del inputs, targets
    net = PrecisionNet().to(device)
    print(len(samples), sum(p.numel() for p in net.parameters()), flush=True)
    opt = torch.optim.AdamW(net.parameters(), lr=0.0015)
    schedule = torch.optim.lr_scheduler.CosineAnnealingLR(opt, epochs, eta_min=0.000045)
    start = time.monotonic()
    for epoch in range(epochs):
        total = torch.zeros(3, device=device)
        for ids in torch.randperm(len(samples)).split(256):
            opt.zero_grad(set_to_none=True)
            pred, log_scale = net(samples[ids].to(device))
            delta = (pred - labels[ids].to(device)).abs()
            loss = (delta * torch.exp(-log_scale) + log_scale + 0.4 * delta).mean()
            loss.backward()
            opt.step()
            total += delta.detach().sum(0)
        schedule.step()
        print(
            epoch + 1,
            (total / len(samples)).tolist(),
            round(time.monotonic() - start, 1),
            flush=True,
        )
    torch.save({k: v.cpu() for k, v in net.state_dict().items()}, root / "precision.pt")


@torch.no_grad()
def refine(net, frames, items, device):
    if len(frames) != len(items):
        raise ValueError("Proposal count does not match the video length")
    crops, positions = [], []
    for i, frame in enumerate(items):
        for x, y, d, p in frame:
            if p < 0.13:
                continue
            image, (a, b) = crop(frames[i], frames[0], (x, y))
            crops.append(image)
            positions.append((i, x, y, d, p, a, b))
    found = [[] for _ in frames]
    if positions:
        pred, scale = net(torch.from_numpy(np.stack(crops)).to(device))
        for row, delta, unc in zip(
            positions, pred.cpu().numpy(), scale.exp().cpu().numpy()
        ):
            i, x, y, d, p, a, b = row
            u, v, size = np.asarray([a, b, 12]) + delta
            found[i].append([float(u), float(v), float(size), p, *unc.tolist()])
    return found


def apply_model(root, split, source, out, device):
    cv2.setNumThreads(1)
    net = PrecisionNet()
    net.load_state_dict(
        torch.load(root / "precision.pt", map_location="cpu", weights_only=True)
    )
    net.to(device).eval()
    out.mkdir(parents=True, exist_ok=True)
    if any(out.glob("*.json")):
        raise ValueError("Use an empty directory for refined detections")
    files = paths(root, split)
    start = time.monotonic()
    with ThreadPoolExecutor(3) as pool:
        for i in range(0, len(files), 8):
            batch = files[i : i + 8]
            for path, frames in zip(batch, pool.map(read_frames, batch)):
                name = path.stem + ".json"
                proposals = json.loads((source / name).read_text())
                measurements = refine(net, frames, proposals, device)
                (out / name).write_text(json.dumps(measurements, allow_nan=False))
            if i % 80 == 0:
                print(i, time.monotonic() - start, flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--device", default="mps")
    p.add_argument("--epochs", type=int, default=16)
    p.add_argument("--split", choices=["development", "holdout"])
    p.add_argument("--source", type=Path)
    p.add_argument("--output", type=Path)
    a = p.parse_args()
    if a.split:
        if not a.source or not a.output or a.source.resolve() == a.output.resolve():
            p.error("Provide separate detection and output directories")
        apply_model(a.root, a.split, a.source, a.output, a.device)
    else:
        train(a.root, a.device, a.epochs)
