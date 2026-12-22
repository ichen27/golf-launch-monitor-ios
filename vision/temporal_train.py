"""Train from disjoint rendered bursts, selecting epochs on a private validation tail."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import time
from pathlib import Path

import numpy as np
import torch

from vision.curriculum import VERSION
from vision.temporal_data import SHARD, START, TOTAL, TRAIN
from vision.temporal_models import SIZES, Head, batch, objective

RUNS = [(k, 4000) for k in SIZES] + [
    ("hybrid", 24000),
    ("transformer", 24000),
    ("hybrid", 96000),
    ("transformer", 96000),
    ("tcn", 96000),
]


def load(root, start, count):
    xs, ys = [], []
    for first in range(start, start + count, SHARD):
        with np.load(root / f"{first:06}.npz", allow_pickle=False) as d:
            if str(d.get("curriculum")) != VERSION:
                raise ValueError("Stale temporal cache")
            if not np.array_equal(
                d["seeds"], np.arange(START + first, START + first + SHARD)
            ):
                raise ValueError("Source mismatch")
            z = d["embedding"].astype(np.float32)
            x, i, j = batch(d["features"], z, d["lengths"])
            y = np.zeros((*x.shape[:2], 5), np.float32)
            y[i, j, :3] = (d["labels"][:, :3] - z[:, 192:195]) * 4
            y[i, j, 3:] = d["labels"][:, 3:] / 12
            keep = d["lengths"] >= 2
            xs.append(x[keep])
            ys.append(y[keep])
    return torch.from_numpy(np.concatenate(xs)), torch.from_numpy(np.concatenate(ys))


@torch.no_grad()
def metrics(pred, y, x):
    err = (pred[:, :, :3] - y[:, :, :3]).abs() * 0.25
    values = err.sum(dim=(0, 1)) / x[:, :, 203].sum()
    return values.cpu().tolist()


def train(root, kind, count, device, seed, epochs, train_data, val):
    from vision.scene_policy import deprecated

    deprecated("temporal_train.train")


def _train_archived(root, kind, count, device, seed, epochs, train_data, val):
    name = f"{kind}-{count}-{seed}"
    path = root / f"{name}.pt"
    if path.exists():
        raise FileExistsError(path)
    torch.manual_seed(seed)
    net = Head(kind).to(device)
    x, y = train_data
    vx, vy = val
    info = dict(
        name=name,
        kind=kind,
        seed=seed,
        source_clips=count,
        tracks=len(x),
        observations=int(x[:, :, 203].sum().item()),
        parameters=sum(p.numel() for p in net.parameters()),
        device=device,
        epochs=epochs,
        initial=metrics(torch.zeros_like(vy), vy, vx),
        history=[],
    )
    print(json.dumps(info), flush=True)
    step = 512
    opt = torch.optim.AdamW(
        net.parameters(),
        lr=0.0007 if kind == "transformer" else 0.0015,
        weight_decay=0.015,
    )
    scheduler = torch.optim.lr_scheduler.CosineAnnealingLR(opt, epochs, eta_min=0.00005)
    best = np.inf
    rng = torch.Generator().manual_seed(seed + 1000)
    start = time.monotonic()
    for epoch in range(epochs):
        net.train()
        for ix in torch.randperm(len(x), generator=rng).split(step):
            ids = ix.to(device)
            a, b = x[ids], y[ids]
            opt.zero_grad(set_to_none=True)
            loss = objective(net(a), b, a, kind)
            loss.backward()
            torch.nn.utils.clip_grad_norm_(net.parameters(), 1.0)
            opt.step()
        scheduler.step()
        net.eval()
        with torch.no_grad():
            pred = torch.cat([net(t) for t in vx.split(step)])
            errors = metrics(pred, vy, vx)
        if not np.isfinite(errors).all():
            raise ValueError("Nonfinite validation errors")
        if sum(errors) < best:
            best = sum(errors)
            info["selected"] = epoch + 1
            torch.save(
                dict(
                    kind=kind, state={k: v.cpu() for k, v in net.state_dict().items()}
                ),
                path.with_suffix(".tmp"),
            )
        row = dict(
            epoch=epoch + 1, mae=errors, seconds=round(time.monotonic() - start, 2)
        )
        info["history"].append(row)
        print(name, json.dumps(row), flush=True)
    path.with_suffix(".json").write_text(json.dumps(info, indent=2) + "\n")
    path.with_suffix(".tmp").replace(path)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--device", default="cpu")
    p.add_argument("--seed", type=int, default=417)
    p.add_argument("--epochs", type=int, default=10)
    p.add_argument("--max-clips", type=int, choices=[4000, 24000, 96000], default=96000)
    args = p.parse_args()
    torch.set_num_threads(4)
    val = tuple(
        t.to(args.device) for t in load(args.root / "train", TRAIN, TOTAL - TRAIN)
    )
    data = None
    current = 0
    for kind, count in RUNS:
        if (
            count > args.max_clips
            or (args.root / f"{kind}-{count}-{args.seed}.pt").exists()
        ):
            continue
        if count != current:
            del data
            data = tuple(t.to(args.device) for t in load(args.root / "train", 0, count))
            current = count
        train(args.root, kind, count, args.device, args.seed, args.epochs, data, val)
