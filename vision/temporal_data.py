"""Cache motion-aligned PrecisionNet features for supervised temporal refinement."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import cv2
import numpy as np

from vision.curriculum import VERSION, verify_row
from vision.dataset import read
from vision.trajectory_detail import crop

START = 6_100_000
TRAIN = 96_000
TOTAL = 100_000
SHARD = 500
PRECISION = "5b57d83bd6cb4999059fd28561ac3209cf330f68f232e2b7624cfd41551f9f8a"


def extract(path):
    cv2.setNumThreads(1)
    frames, cam, truth, info = read(path)
    seed = info["seed"]
    verify_row(info, "field-train", int(path.stem))
    if (
        not START <= seed < START + TOTAL
        or path.stem != str(seed)
        or info.get("private_plate")
        or info["empirical"]
        or info["crop"][2:] != [224, 144]
        or info["format"] != "bgr"
    ):
        raise ValueError("Expected synthetic field training crops")
    rng = np.random.default_rng(seed + 456)
    rows = []
    for i, (u, v, d, vis, t) in enumerate(truth):
        if t <= 0 or info["miss"] or vis < 0.60 or not (2 <= u < 222 and 2 <= v < 142):
            continue
        offset = rng.normal(size=2) * rng.choice([0.2, 0.45, 0.75, 1.1])
        pic, (a, b) = crop(frames[i], frames[0], (u + offset[0], v + offset[1]))
        j = max(i - 1, 0)
        k = min(i + 1, len(truth) - 1)
        motion = (
            (truth[k, :2] - truth[j, :2])
            * info["exposure"]
            / (truth[k, 4] - truth[j, 4])
        )
        rows.append(
            (
                pic,
                [
                    i,
                    a + info["crop"][0],
                    b + info["crop"][1],
                    info["exposure"],
                    cam.readout,
                    cam.focal,
                ],
                [u - a, v - b, d - 12, *motion],
            )
        )
    return rows


def embed(net, images, device):
    import torch

    with torch.no_grad():
        x = torch.from_numpy(np.stack(images)).to(device)
        a, b = (x.permute(0, 3, 1, 2).float() / 255 - 0.5).chunk(2, 1)
        h = net.encoder[:-1](torch.cat([a, a - b], dim=1))
        pred = net.encoder[-1](h)
        return torch.cat([h, pred], dim=1).cpu().numpy()


def prepare(source, weights, out, device, workers):
    import torch

    from vision.trajectory_precision import PrecisionNet

    if hashlib.sha256(weights.read_bytes()).hexdigest() != PRECISION:
        raise ValueError("Use the published PrecisionNet checkpoint")
    net = PrecisionNet()
    net.load_state_dict(torch.load(weights, weights_only=True, map_location="cpu"))
    net.to(device).eval()
    out.mkdir(parents=True, exist_ok=True)
    start = time.monotonic()
    # Prepare the independent validation tail first, then nested training prefixes.
    with ProcessPoolExecutor(workers) as pool:
        for first in [*range(TRAIN, TOTAL, SHARD), *range(0, TRAIN, SHARD)]:
            path = out / f"{first:06}.npz"
            if path.exists():
                continue
            seeds = np.arange(START + first, START + first + SHARD)
            groups = list(
                pool.map(extract, [source / f"{s}.npz" for s in seeds], chunksize=10)
            )
            lengths = [len(g) for g in groups]
            images, features, labels = zip(*(r for g in groups for r in g))
            z = np.concatenate(
                [
                    embed(net, images[i : i + 512], device)
                    for i in range(0, len(images), 512)
                ]
            )
            tmp = path.with_suffix(".part.npz")
            np.savez(
                tmp,
                curriculum=VERSION,
                seeds=seeds,
                lengths=lengths,
                features=np.float32(features),
                labels=np.float32(labels),
                embedding=z.astype(np.float16),
            )
            tmp.replace(path)
            print(
                json.dumps(
                    dict(
                        shard=first,
                        observations=len(images),
                        tracks=sum(n >= 2 for n in lengths),
                        seconds=round(time.monotonic() - start, 1),
                    )
                ),
                flush=True,
            )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("source", type=Path)
    p.add_argument("weights", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--device", default="cpu")
    p.add_argument("--workers", type=int, default=5)
    a = p.parse_args()
    prepare(a.source, a.weights, a.out, a.device, a.workers)
