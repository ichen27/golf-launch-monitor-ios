"""Generate disjoint rendered clips. Only RGB frames go to the image model."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from dataclasses import asdict
from pathlib import Path

import cv2
import numpy as np

from evaluate import fit, read_records
from flight import INITIAL
from vision.scene import CLUBS, FPS, RADIUS, Camera, Renderer, Swing


def camera_for(rng):
    return Camera(
        np.array(
            [-rng.uniform(2.2, 2.85), rng.uniform(-0.15, 0.15), rng.uniform(0.72, 1.06)]
        ),
        np.array([0.0, rng.uniform(-0.16, 0.16), rng.uniform(0.30, 0.47)]),
        rng.uniform(825.0, 970.0),
    )


def random_shot(rng, kind):
    limits = [
        ([106, 8, -11, 1550, -23], [175, 15, 11, 3100, 23]),
        ([73, 16, -13, 2900, -22], [127, 24, 13, 5950, 22]),
        ([43, 28, -14, 4100, -17], [89, 39, 14, 8600, 17]),
    ]
    return rng.uniform(*limits[kind])


def pool(source):
    if source is None:
        return None, None, INITIAL
    dates, x, y = read_records(source)
    mask = dates == max(dates)
    # Exclude skids and extreme spin reversals from this airborne experiment.
    eligible = (
        (x[:, 0] >= 38)
        & (x[:, 1] >= 5)
        & (x[:, 1] <= 40)
        & (abs(x[:, 2]) < 16)
        & (abs(x[:, 4]) < 45)
    )
    return x[eligible & ~mask], x[eligible & mask], fit(x[~mask], y[~mask])


def sequence(renderer, cam, swing, inside, seed, offset, start, stop, exposure):
    frames = []
    truth = []
    rng = np.random.default_rng(seed)
    softness = rng.uniform(0.35, 0.82)
    quality = int(rng.integers(77, 98))
    for k in range(start, stop):
        t = (k + offset) / FPS
        xyz = swing.pose(t)[0]
        if inside and xyz[0] + RADIUS >= 2.5:
            break
        if xyz[2] < RADIUS:
            break
        rgb, mask = renderer.frame(cam, swing, t, bool(inside), seed, exposure=exposure)
        x, y, d = cam.project(xyz)
        fraction = mask.sum() / (255 * np.pi * (d / 2) ** 2)
        rgb = cv2.GaussianBlur(rgb, (5, 5), softness)
        # Sensor noise and a lossy round trip vary independently from labels.
        grain = rng.normal(0, 2.3, (cam.height, cam.width, 1)).astype(np.int16)
        rgb = np.clip(rgb.astype(np.int16) + grain, 0, 255).astype(np.uint8)
        enc = cv2.imencode(".jpg", rgb, [cv2.IMWRITE_JPEG_QUALITY, quality])[1]
        frames.append(enc)
        truth.append([x, y, d, min(1.0, fraction), t])
    return frames, np.asarray(truth)


def encode(path, frames, truth, metadata):
    np.savez(
        path,
        images=np.concatenate(frames),
        sizes=[len(f) for f in frames],
        truth=truth,
        info=json.dumps(metadata),
    )


def read(path):
    with np.load(path, allow_pickle=False) as raw:
        info = json.loads(str(raw["info"]))
        cam = Camera(
            **{
                k: np.array(v) if isinstance(v, list) else v
                for k, v in info["camera"].items()
            }
        )
        frames = [
            cv2.imdecode(img, cv2.IMREAD_COLOR)
            for img in np.split(raw["images"], np.cumsum(raw["sizes"])[:-1])
        ]
        if info.get("format") == "bgr":
            frames = [cv2.cvtColor(frame, cv2.COLOR_BGR2RGB) for frame in frames]
        return frames, cam, raw["truth"], info


def generate(out, ntrain, ntest, source, benchmark=False):
    renderer = Renderer()
    train, test, params = pool(source)
    splits = [("train", ntrain, train, 1000), ("test", ntest, test, 300000)]
    if benchmark:
        splits = [("benchmark", ntest, None, 600000)]
    for split, count, launches, base in splits:
        folder = out / split
        folder.mkdir(parents=True, exist_ok=True)
        if any(folder.glob("*.npz")):
            raise FileExistsError(f"Use a fresh directory for {split}")
        for i in range(count):
            seed = base + i
            rng = np.random.default_rng(seed)
            inside = i % 2 == 0
            miss = (i // 2) % 10 == 9
            # Use each eligible holdout at most once. Remaining launches are synthetic.
            from_csv = (
                launches is not None
                and len(launches)
                and (i % 4 in (0, 3))
                and (split == "train" or i // 2 < len(launches))
            )
            if from_csv:
                index = rng.integers(len(launches)) if split == "train" else i // 2
                shot = launches[index].copy()
                if split == "train":
                    shot += rng.normal(size=5) * [2, 0.5, 0.5, 100, 1]
            else:
                shot = random_shot(rng, (i // 2) % 3)
            swing = Swing(shot, params, miss=miss)
            cam = camera_for(rng)
            offset = rng.random()
            start = -int(rng.integers(7, 13))
            exposure = rng.uniform(0.00022, 0.00078)
            frames, truth = sequence(
                renderer,
                cam,
                swing,
                inside,
                seed,
                offset,
                start,
                12 if inside else 20,
                exposure,
            )
            attrs = dict(
                seed=seed,
                inside=inside,
                club=CLUBS[swing.club],
                shot=shot.tolist(),
                miss=miss,
                camera={
                    k: v.tolist() if isinstance(v, np.ndarray) else v
                    for k, v in asdict(cam).items()
                },
                offset=offset,
                start=start,
                exposure=exposure,
                params=params.tolist(),
                empirical=bool(from_csv),
            )
            encode(folder / f"{i:04d}.npz", frames, truth, attrs)
            if i % 10 == 0:
                print(split, i, flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    p.add_argument("--train", type=int, default=160)
    p.add_argument("--test", type=int, default=60)
    p.add_argument("--source", type=Path)
    p.add_argument(
        "--benchmark",
        action="store_true",
        help="Generate a fresh, purely synthetic test split only",
    )
    a = p.parse_args()
    generate(a.out, a.train, a.test, a.source, a.benchmark)
