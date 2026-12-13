"""Dense ball heatmap and subpixel localization, using only two RGB images."""

import argparse
import time
from pathlib import Path

import numpy as np
import torch
from torch import nn
from torch.nn import functional as F

from vision.trajectory_data import RANGES

torch.set_num_threads(3)


def block(i, o, stride=1):
    return nn.Sequential(
        nn.Conv2d(i, o, 3, stride, 1, bias=False), nn.BatchNorm2d(o), nn.SiLU()
    )


class DenseBall(nn.Module):
    def __init__(self):
        super().__init__()
        self.encoder = nn.Sequential(
            block(6, 24, 2),
            block(24, 32),
            block(32, 40, 2),
            block(40, 56),
            block(56, 64),
            block(64, 64),
            block(64, 64),
        )
        self.head = nn.Sequential(block(64, 48), nn.Conv2d(48, 4, 1))

    def forward(self, x):
        frame, reference = (x.permute(0, 3, 1, 2).float() / 255 - 0.5).chunk(2, 1)
        return self.head(
            self.encoder(torch.cat([frame, frame - reference], dim=1))
        ).permute(0, 2, 3, 1)


def loss(output, y, grid):
    # Each output cell is responsible for a disk around its receptive field.
    delta = y[:, None, None, :2] - grid
    r2 = (delta * delta).sum(-1)
    valid = y[:, None, None, 3]
    pos = (r2 <= 42) & (valid >= 0.55)
    neg = (r2 >= 90) | (valid < 0.2)
    logits = output[..., 0]
    mask = pos.float()
    score = F.binary_cross_entropy_with_logits(logits, mask, reduction="none")
    score = score * (mask - logits.sigmoid()).square() * (pos | neg)
    target = torch.cat(
        [delta / 5, ((y[:, None, None, 2:3] - 12) / 4).expand(-1, *grid.shape[:2], -1)],
        dim=-1,
    )
    regr = F.smooth_l1_loss(output[..., 1:], target, beta=0.055, reduction="none")
    denom = mask.sum().clamp(min=1)
    return (score.sum() + 4 * (mask * regr.sum(-1)).sum()) / denom


def samples(root):
    images, targets, seeds = [], [], []
    for path in sorted((root / "patches").glob("*.npz")):
        with np.load(path, allow_pickle=False) as z:
            images.append(z["x"])
            targets.append(z["y"])
            seeds.extend(z["seeds"])
    expected = []
    for k in ("crop", "training"):
        start, count = RANGES[k]
        expected.extend(range(start, start + count))
    if seeds != expected:
        raise ValueError("Expected complete disjoint training split")
    return torch.from_numpy(np.concatenate(images)), torch.from_numpy(
        np.concatenate(targets)
    )


def train(root, device, epochs):
    torch.manual_seed(617)
    x, y = samples(root)
    net = DenseBall().to(device)
    print(len(x), sum(p.numel() for p in net.parameters()), flush=True)
    opt = torch.optim.AdamW(net.parameters(), lr=0.002)
    schedule = torch.optim.lr_scheduler.CosineAnnealingLR(opt, epochs, eta_min=0.00008)
    axis = torch.arange(10) * 8 + 0.5
    grid = torch.stack(torch.meshgrid(axis, axis, indexing="xy"), -1).to(device)
    start = time.monotonic()
    for epoch in range(epochs):
        running = torch.zeros((), device=device)
        for i, ids in enumerate(torch.randperm(len(x)).split(256)):
            opt.zero_grad(set_to_none=True)
            pred = net(x[ids].to(device))
            error = loss(pred, y[ids].to(device), grid)
            error.backward()
            opt.step()
            running += error.detach() * len(ids)
        schedule.step()
        print(
            epoch + 1,
            running.item() / len(x),
            round(time.monotonic() - start, 2),
            flush=True,
        )
        tmp = root / "training.tmp"
        torch.save({k: v.detach().cpu() for k, v in net.state_dict().items()}, tmp)
        tmp.replace(root / f"dense-{epoch + 1}.pt")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--device", default="mps")
    parser.add_argument("--epochs", type=int, default=15)
    a = parser.parse_args()
    train(a.root, a.device, a.epochs)
