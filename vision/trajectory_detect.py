"""Decode RGB frames into dense detections. No shot labels enter this module."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import cv2
import numpy as np
import torch

from vision.trajectory_data import paths
from vision.trajectory_net import DenseBall


def read_frames(path):
    with np.load(path, allow_pickle=False) as raw:
        frames = [
            cv2.cvtColor(cv2.imdecode(j, cv2.IMREAD_COLOR), cv2.COLOR_BGR2RGB)
            for j in np.split(raw["images"], np.cumsum(raw["sizes"])[:-1])
        ]
    return frames


def downsample(frames):
    return np.stack(
        [cv2.resize(rgb, (480, 270), interpolation=cv2.INTER_AREA) for rgb in frames]
    )


def proposals(heat):
    peaks = np.argwhere(
        (heat[:, :, 0] > -2.8)
        & (heat[:, :, 0] >= cv2.dilate(heat[:, :, 0], np.ones((3, 3), np.uint8)))
    )
    if len(peaks) > 12:
        rank = np.argsort(-heat[peaks[:, 0], peaks[:, 1], 0], kind="stable")
        peaks = peaks[rank[:12]]
    found = []
    for j, i in peaks:
        tile = heat[max(0, j - 1) : j + 2, max(0, i - 1) : i + 2]
        iy, ix = np.mgrid[
            max(0, j - 1) : min(j + 2, len(heat)),
            max(0, i - 1) : min(i + 2, heat.shape[1]),
        ]
        u = ix * 8 + 0.5 + 5 * tile[:, :, 1]
        v = iy * 8 + 0.5 + 5 * tile[:, :, 2]
        d = 12 + 4 * tile[:, :, 3]
        logits = tile[:, :, 0]
        p = float(1 / (1 + np.exp(-logits.max())))
        w = (1 / (1 + np.exp(-logits))) ** 3
        w = w / w.sum()
        found.append([float((a * w).sum()) for a in (u, v, d)] + [p])
    return sorted(found, key=lambda r: -r[-1])[:12]


@torch.no_grad()
def detect(net, images, device):
    rgb = torch.from_numpy(images).to(device)
    x = torch.cat([rgb, rgb[0:1].expand_as(rgb)], dim=-1)
    heat = net(x).cpu().numpy()
    return [proposals(a) for a in heat]


def infer(root, split, weights, out, device):
    cv2.setNumThreads(1)
    net = DenseBall()
    net.load_state_dict(torch.load(weights, map_location="cpu", weights_only=True))
    net.to(device).eval()
    out.mkdir(exist_ok=True, parents=True)
    if any(out.glob("*.json")):
        raise ValueError("Use an empty directory for detections from this checkpoint")
    files = paths(root, split)

    def decode(p):
        return downsample(read_frames(p))

    start = time.monotonic()
    with ThreadPoolExecutor(3) as pool:
        for k in range(0, len(files), 20):
            group = files[k : k + 20]
            for path, images in zip(group, pool.map(decode, group)):
                found = detect(net, images, device)
                (out / (path.stem + ".json")).write_text(
                    json.dumps(found, allow_nan=False)
                )
            print(
                k + len(group),
                len(files),
                round(time.monotonic() - start, 2),
                flush=True,
            )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("split", choices=["development", "holdout"])
    p.add_argument("weights", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--device", default="mps")
    a = p.parse_args()
    infer(a.root, a.split, a.weights, a.out, a.device)
