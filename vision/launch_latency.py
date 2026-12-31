"""Timing sample. Reuse one measured detector pass per development clip across heads."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import resource
import time
from itertools import islice
from pathlib import Path

import numpy as np
import torch

from vision.benchmark_run import INDEX, inputs
from vision.temporal_cache import DENSE, PRECISION, encode
from vision.temporal_predict import corrections, load_models, sha, solve
from vision.trajectory import DenseBall, PrecisionNet, load_model
from vision.trajectory_detect import read_frames


def measure(directory, weights, models, device):
    if (
        sha(weights / "dense-15.pt") != DENSE
        or sha(weights / "precision.pt") != PRECISION
    ):
        raise ValueError("Expected released detector and refiner")
    detector = load_model(DenseBall(), weights / "dense-15.pt", device)
    detail = load_model(PrecisionNet(), weights / "precision.pt", device)
    lock = json.loads((INDEX / "dev-lock.json").read_text())
    stats = {k: [] for k in models}
    shared = []
    for n, (_, setup, path) in enumerate(islice(inputs(directory, lock), 53)):
        start = time.monotonic()
        r = encode(detector, detail, read_frames(path), setup, device)
        elapsed = time.monotonic() - start
        if n >= 3:
            shared.append(elapsed)
        for name, net in models.items():
            t = time.monotonic()
            delta = corrections(net, [r])[0] if net is not None else None
            solve((setup, r["origin"], r["track"], delta, name != "original"))
            if n >= 3:
                stats[name].append(time.monotonic() - t)

    def times(x):
        return np.percentile(np.array(x) * 1000, [50, 95]).tolist()

    return dict(
        device=device,
        count=len(shared),
        peak_rss=resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
        frontend_ms=times(shared),
        total_ms={k: times(np.add(v, shared)) for k, v in stats.items()},
        head_and_fit_ms={k: times(v) for k, v in stats.items()},
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("directory", type=Path)
    p.add_argument("weights", type=Path)
    p.add_argument("root", type=Path)
    p.add_argument("frozen", type=Path)
    p.add_argument("--device", default="cpu")
    a = p.parse_args()
    torch.set_num_threads(3)
    print(
        json.dumps(
            measure(
                a.directory,
                a.weights,
                load_models(a.root, json.loads(a.frozen.read_text())),
                a.device,
            ),
            indent=2,
        )
    )
