"""Freeze the full-frame detector, native-resolution measurements and track IDs."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np

from vision.benchmark_run import INDEX, inputs
from vision.scene import Camera
from vision.temporal_data import PRECISION, embed
from vision.trajectory import (
    DenseBall,
    PrecisionNet,
    detect,
    downsample,
    load_model,
    refine,
)
from vision.trajectory_detail import crop
from vision.trajectory_detect import read_frames
from vision.trajectory_fit import moving_points

DENSE = "f738899b6d4deec5b0263a03adeb7708231892e72d14e28e3ac21b7ec5c74884"


def camera(config):
    args = dict(config)
    for k in ("eye", "aim"):
        args[k] = np.array(args[k])
    return Camera(**args)


def encode(detector, detail, frames, setup, device):
    cam = camera(setup["camera"])
    hits = detect(detector, downsample(frames), device)
    points = refine(detail, frames, hits, device)
    origin, track = moving_points(cam, points)
    if not track:
        return dict(origin=[], track=[], features=[], embedding=[])
    images, features = [], []
    for i, x, y, *rest in track:
        j = points[i].index([x, y, *rest])
        proposals = [v for v in hits[i] if v[3] >= 0.13]
        image, (a, b) = crop(frames[i], frames[0], proposals[j][:2])
        images.append(image)
        features.append([i, a, b, setup["exposure_s"], cam.readout, cam.focal])
    z = embed(detail, images, device)
    return dict(
        origin=origin.tolist(),
        track=track,
        features=features,
        embedding=z.astype(np.float16).tolist(),
    )


def prefetch(rows):
    # Bound memory to one future decoded burst while the GPU processes the last.
    with ThreadPoolExecutor(1) as pool:
        last = config = future = None
        for uid, setup, path in rows:
            following = pool.submit(read_frames, path)
            if future is not None:
                yield last, config, future.result()
            last, config, future = uid, setup, following
        if future is not None:
            yield last, config, future.result()


def cache(directory, split, weights, out, device):
    for name, digest in [("dense-15.pt", DENSE), ("precision.pt", PRECISION)]:
        if hashlib.sha256((weights / name).read_bytes()).hexdigest() != digest:
            raise ValueError("Wrong front end")
    detector = load_model(DenseBall(), weights / "dense-15.pt", device)
    detail = load_model(PrecisionNet(), weights / "precision.pt", device)
    lock = json.loads((INDEX / f"{split}-lock.json").read_text())
    out.mkdir(parents=True, exist_ok=True)
    start = time.monotonic()
    for n, (uid, setup, frames) in enumerate(prefetch(inputs(directory, lock)), 1):
        target = out / f"{uid}.json"
        if target.exists():
            continue
        t = time.monotonic()
        record = encode(detector, detail, frames, setup, device)
        record.update(
            inference_seconds=time.monotonic() - t,
            uid=uid,
            setup=setup,
            manifest=lock["inputs_sha256"],
        )
        tmp = target.with_suffix(".tmp")
        tmp.write_text(json.dumps(record, allow_nan=False))
        tmp.replace(target)
        if n % 50 == 0:
            print(n, round(time.monotonic() - start, 1), flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("directory", type=Path)
    p.add_argument("split", choices=["dev", "test"])
    p.add_argument("weights", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--device", default="cpu")
    a = p.parse_args()
    cache(a.directory, a.split, a.weights, a.out, a.device)
