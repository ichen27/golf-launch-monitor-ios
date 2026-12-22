"""Train and select checkpoints on separate synthetic impact bursts."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import math
import resource
import time
from pathlib import Path

import numpy as np
import torch
from torch.nn.functional import smooth_l1_loss

from vision.curriculum import VERSION
from vision.scale_data import BASE, SPLITS
from vision.scale_models import NAMES, Refiner


def read_batches(root, split):
    source, start, end = SPLITS[split]
    offset = BASE[source]
    next_seed = offset + start
    for file in sorted((root / split).glob("[0-9][0-9][0-9][0-9][0-9].npz")):
        with np.load(file, allow_pickle=False) as batch:
            if str(batch.get("curriculum")) != VERSION:
                raise ValueError("Stale scaling cache or mixed split")
            seeds, counts = batch["seeds"], batch["counts"]
            x, rows = batch["x"], batch["rows"]
            meta = json.loads(str(batch["meta"]))
            if source == "test" and (
                [m["seed"] for m in meta] != seeds.tolist()
                or [m["count"] for m in meta] != counts.tolist()
            ):
                raise ValueError("Misaligned evaluation labels")
            if (
                rows.shape != (len(x), 8 if source == "train" else 5)
                or x.dtype != np.uint8
                or not np.array_equal(
                    seeds, np.arange(next_seed, next_seed + len(seeds))
                )
                or len(seeds) != len(counts)
                or counts.sum() != len(x)
                or x.shape != (len(rows), 5, 32, 32, 3)
                or not np.isfinite(rows).all()
            ):
                raise ValueError("Invalid or mixed split")
            next_seed += len(seeds)
            yield x, rows, meta
    if next_seed != end + offset:
        raise ValueError("Incomplete split")


def training_set(root, split):
    if split not in ("train", "dev"):
        raise ValueError("Training and selection cannot use shot benchmarks")
    images, rows, _ = zip(*read_batches(root, split))
    data = torch.from_numpy(np.concatenate(rows)).float()
    return torch.from_numpy(np.concatenate(images)), data[:, 3:5], data[:, 5:8]


@torch.no_grad()
def predict(net, images, base, device, batch=256):
    net.eval()
    return torch.cat(
        [
            net(x.to(device), b.to(device)).cpu()
            for x, b in zip(images.split(batch), base.split(batch))
        ]
    )


def train(root, name, device, epochs, batch, teachers=()):
    from vision.scene_policy import deprecated

    deprecated("scale_train.train")


def _train_archived(root, name, device, epochs, batch, teachers=()):
    label = "student" if teachers else name
    target = root / f"{label}.pt"
    if (
        target.exists()
        or epochs < 1
        or batch < 2
        or len(set(teachers)) != len(teachers)
    ):
        raise ValueError("Use a fresh output and positive budget")
    x, b, y = training_set(root, "train")
    vx, vb, vy = training_set(root, "dev")
    if teachers:
        if name != "A" or any(t not in NAMES or t == "A" for t in teachers):
            raise ValueError("Distill larger checkpoints into A")
        soft = torch.zeros_like(y)
        for t in teachers:
            teacher = restore(root, t, device)
            soft += predict(teacher, x, b, device) / len(teachers)
            del teacher
        y = 0.75 * y + 0.25 * soft
    torch.manual_seed(721)
    model = Refiner(name).to(device)
    params = sum(p.numel() for p in model.parameters())
    lr = {
        "A": 0.001,
        "B": 0.00045,
        "C": 0.0004,
        "C1": 0.0004,
        "D": 0.00015,
        "E": 0.0001,
        "F": 0.00007,
    }[name]
    opt = torch.optim.AdamW(model.parameters(), lr=lr)
    order = torch.Generator().manual_seed(812)
    best = math.inf
    history = []
    start = time.monotonic()
    steps = math.ceil(len(y) / batch)
    print(label, params, len(y), len(vy), steps, flush=True)
    for epoch in range(epochs):
        model.train()
        total = torch.zeros((), device=device)
        for i, ids in enumerate(torch.randperm(len(y), generator=order).split(batch)):
            if len(ids) == 1:
                ids = torch.cat([ids, ids])
            step = epoch * steps + i
            warmup = min(1, (step + 1) / min(30, steps))
            opt.param_groups[0]["lr"] = (
                lr
                * warmup
                * (0.55 + 0.45 * math.cos(math.pi * step / (steps * epochs)))
            )
            opt.zero_grad(set_to_none=True)
            pred = model(x[ids].to(device), b[ids].to(device))
            loss = smooth_l1_loss(pred, y[ids].to(device), beta=0.2)
            loss.backward()
            torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
            opt.step()
            total += loss.detach() * len(ids)
            if i in (9, 49) and epoch == 0:
                print(
                    i + 1, loss.item(), round(time.monotonic() - start, 2), flush=True
                )
        guess = predict(model, vx, vb, device, batch)
        mae = (vy - guess).abs().mean(0)
        score = mae.mean().item()
        if not math.isfinite(score):
            raise ValueError("Non-finite validation")
        row = dict(
            epoch=epoch + 1,
            train_loss=total.item() / len(y),
            dev_mae_px=mae.tolist(),
            seconds=round(time.monotonic() - start, 2),
        )
        history.append(row)
        print(row, flush=True)
        if score < best:
            best = score
            best_epoch = epoch + 1
            tmp = target.with_suffix(".tmp")
            torch.save(
                dict(name=name, weights=model.state_dict(), epoch=best_epoch), tmp
            )
            tmp.replace(target)
    report = dict(
        name=name,
        parameters=params,
        train=len(y),
        dev=len(vy),
        batch=batch,
        device=device,
        teachers=teachers,
        dev_baseline_px=vy.abs().mean(0).tolist(),
        best_epoch=best_epoch,
        history=history,
        peak_rss=resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
    )
    (root / f"{label}.json").write_text(json.dumps(report, indent=2) + "\n")


def restore(root, label, device):
    ckpt = torch.load(
        root / f"{label}.pt", map_location="cpu", weights_only=True, mmap=True
    )
    with torch.device("meta"):
        net = Refiner(ckpt["name"])
    net.load_state_dict(ckpt["weights"], assign=True)
    return net.to(device).eval()


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("model", choices=NAMES)
    p.add_argument("--device", default="mps")
    p.add_argument("--epochs", type=int, default=4)
    p.add_argument("--batch", type=int, default=256)
    p.add_argument("--teachers", nargs="+", choices=NAMES)
    a = p.parse_args()
    train(a.root, a.model, a.device, a.epochs, a.batch, a.teachers or ())
