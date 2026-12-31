"""SpinNet ranks texture matches and rejects ambiguous rotations."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from pathlib import Path

import numpy as np
import torch
from torch import nn

from vision.curriculum import VERSION
from vision.models.active.optical import ranker
from vision.motion_data import checked_bursts
from vision.spin import evidence, extract


def train(folder, out):
    from vision.scene_policy import deprecated

    deprecated("spinnet.train")


def _train_archived(folder, out):
    torch.set_num_threads(2)
    torch.manual_seed(101)
    rows = []
    labels = []
    all_goals = []
    for f in checked_bursts(folder, "spin", training=True):
        result = extract(f)
        with np.load(f) as d:
            goal = d["goal"]
        all_goals.append(goal)
        if result is not None:
            coords, x = result
            rows.extend(x)
            labels.extend(np.all(np.abs(coords - goal) <= [300, 5], axis=1))
    if not any(labels) or all(labels):
        raise ValueError("Need correct and incorrect candidates")
    print(len(rows), "hypotheses;", sum(labels), "within limits", flush=True)
    mean = np.mean(rows, 0)
    scale = np.std(rows, 0).clip(1e-5)
    x = torch.tensor((rows - mean) / scale, dtype=torch.float32)
    y = torch.tensor(labels, dtype=torch.float32)
    model = ranker(x.shape[1])
    opt = torch.optim.AdamW(model.parameters(), lr=0.004)
    for epoch in range(32):
        for idx in torch.randperm(len(x)).split(512):
            loss = nn.functional.binary_cross_entropy_with_logits(
                model(x[idx])[:, 0], y[idx]
            )
            opt.zero_grad()
            loss.backward()
            opt.step()
    torch.save(
        dict(
            curriculum=VERSION,
            rank=model.state_dict(),
            mean=torch.from_numpy(mean),
            scale=torch.from_numpy(scale),
            baseline=torch.tensor(np.median(all_goals, 0)),
        ),
        out,
    )


class SpinNet:
    def __init__(self, path):
        d = torch.load(path, map_location="cpu", weights_only=True)
        self.mean = d["mean"].numpy()
        self.scale = d["scale"].numpy()
        self.baseline = d["baseline"].numpy()
        self.model = ranker(len(self.mean)).eval()
        self.model.load_state_dict(d["rank"])

    @torch.inference_mode()
    def predict(self, images, times, track, angles, pose, rate, scale, *, refine=False):
        raw = evidence(images, times, track, angles, pose, rate, scale, refine=refine)
        if raw is None:
            return None, 0.0, None
        coords, x = raw
        scores = (
            self.model(torch.tensor((x - self.mean) / self.scale, dtype=torch.float32))
            .sigmoid()[:, 0]
            .numpy()
        )
        best = scores.argmax()
        return coords[best], float(scores[best]), coords[0]


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("out", type=Path)
    a = p.parse_args()
    train(a.folder, a.out)


if __name__ == "__main__":
    main()
