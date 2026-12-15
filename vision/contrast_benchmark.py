"""Run the contrast tracker on sanitized launch-v1 bursts."""

import argparse
import hashlib
import json
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np

from flight import RADIUS
from vision.benchmark_run import INDEX, locked
from vision.contrast import BurstCamera, candidates, estimate, link
from vision.scene import Camera


def predict(job):
    import cv2

    cv2.setNumThreads(1)
    uid, path, setup = job
    start = time.perf_counter()
    if hashlib.sha256(path.read_bytes()).hexdigest() != setup["sha256"]:
        raise ValueError("Changed clip")
    config = dict(setup["camera"])
    for k in ("eye", "aim"):
        config[k] = np.asarray(config[k])
    cam = Camera(**config)
    # Use the known ground plane and estimate resting center from early frames.
    ground = cam.project([0, 0, RADIUS])
    with np.load(path, allow_pickle=False) as data:
        buf = np.split(data["images"], np.cumsum(data["sizes"])[:-1])
        frames = [cv2.imdecode(a, cv2.IMREAD_COLOR) for a in buf[:24]]
    bg = np.median(np.stack(frames[:3]), axis=0).astype(np.uint8)
    origin = ground[:2].copy()
    x, y = np.rint(origin).astype(int)
    if 25 < x < 935 and 45 < y < 515:
        # Short vertical search for an elevated white ball.
        roi = bg[y - 42 : y + 20, x - 21 : x + 22]
        _, _, stats, pts = cv2.connectedComponentsWithStats(
            (roi.min(2) > 160).astype("uint8")
        )
        best = 1e9
        for pt, (_, _, w, h, area) in zip(pts[1:], stats[1:]):
            size = ground[2]
            if (
                0.3 * size**2 < area < 1.3 * size**2
                and abs(pt[0] - 21) < 9
                and pt[1] < 45
            ):
                score = abs(w - size) + abs(h - size) + abs(pt[0] - 21)
                if score < best:
                    best = score
                    origin = pt + [x - 21, y - 42]
    slope = cam.project([0, 0, RADIUS + 0.05]) - ground
    height = np.clip(0.05 * (origin[1] - ground[1]) / slope[1], 0, 0.07)
    camera = BurstCamera(
        cam.focal, cam.matrix.T, cam.eye[2] - height, cam.readout, cam.k1
    )
    frames = frames[6:24]
    times = np.arange(len(frames)) / 240
    hits = [candidates(frame, bg, scale=1) for frame in frames]
    track = link(hits, times, origin)
    res = estimate(camera, origin, track, times)
    return uid, res, len(track), time.perf_counter() - start


def run(directory, split, workers):
    lock = json.loads((INDEX / f"{split}-lock.json").read_text())
    inputs = locked(directory / f"{split}-inputs.json", lock["inputs_sha256"])
    jobs = [(uid, directory / f"{uid}.npz", setup) for uid, setup in inputs.items()]
    predictions = {}
    details = {}
    with ProcessPoolExecutor(workers) as pool:
        for uid, res, n, dt in pool.map(predict, jobs, chunksize=4):
            predictions[uid] = res[:3] if res else None
            details[uid] = [n, dt, res[4] if res else None]
            if len(predictions) % 100 == 0:
                print(len(predictions), flush=True)
    return dict(
        inputs_sha256=lock["inputs_sha256"], predictions=predictions, details=details
    )


def combine(report, baseline, settings):
    """Keep existing reads. Only recover missed regulation shots."""
    if (
        baseline["inputs_sha256"] != report["inputs_sha256"]
        or baseline["predictions"].keys() != settings.keys()
        or report["predictions"].keys() != settings.keys()
    ):
        raise ValueError("Incompatible submissions")
    pred = {}
    for uid, value in baseline["predictions"].items():
        if value is None and settings[uid]["grams"] > 15:
            value = report["predictions"][uid]
        pred[uid] = value
    return dict(inputs_sha256=report["inputs_sha256"], predictions=pred)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("directory", type=Path)
    p.add_argument("split", choices=("dev", "test"))
    p.add_argument("out", type=Path)
    p.add_argument("--workers", type=int, default=2)
    p.add_argument(
        "--baseline", type=Path, help="Also save a regulation fallback comparison"
    )
    args = p.parse_args()
    result = run(args.directory, args.split, args.workers)
    with args.out.open("x") as f:
        json.dump(result, f, allow_nan=False)
    if args.baseline:
        settings = json.loads(
            (args.directory / f"{args.split}-inputs.json").read_text()
        )
        mixed = combine(result, json.loads(args.baseline.read_text()), settings)
        with args.out.with_suffix(".combined.json").open("x") as f:
            json.dump(mixed, f, allow_nan=False)
