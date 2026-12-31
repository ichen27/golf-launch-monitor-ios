"""Generate repeatable 240 fps impact videos with a fixed crop of the full sensor."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import os
import shutil
import time
from concurrent.futures import ProcessPoolExecutor
from dataclasses import asdict
from pathlib import Path

import cv2
import numpy as np

from vision.color_scenes import COLORS, LIGHT, appearance
from vision.curriculum import VIDEO, require_count, scenario, verify_row, video_split
from vision.dataset import encode
from vision.placement import camera, observation
from vision.scene import Renderer
from vision.scene_coverage import configure, cutoff
from vision.shot_matrix import CLUBS, MatrixSwing, sample

_renderer = None
BASE = {s: VIDEO["field-" + s] for s in ("train", "test")}


def profile(seed):
    rng = np.random.default_rng(seed)
    inside = scenario(video_split(seed), seed)["inside"]
    exposure = rng.uniform(0.15, 4.15 if inside else 1.1)
    if inside and seed % 6 == 1:
        exposure = 4.038
    return inside, float(exposure / 1000)


def render_job(job, *, exposure_seconds=None, post_frames=14, trial=None, pose=None):
    global _renderer
    path, seed, full, plate = job
    if not 1 <= post_frames <= 26:
        raise ValueError("Stay inside the 27 simulated frame intervals")
    if path.exists():
        if trial is None:
            with np.load(path) as raw:
                info = json.loads(str(raw["info"]))
                verify_row(info, video_split(seed), seed)
                if info["crop"][2:] != ([960, 540] if full else [224, 144]):
                    raise ValueError(
                        "Mismatched crop size. Render in a fresh directory."
                    )
        return
    if shutil.disk_usage(path.parent).free < 25 * 2**30:
        raise OSError("Resume after freeing SSD space")
    cv2.setNumThreads(1)
    cv2.setRNGSeed(seed)
    w, h = (960, 540) if full else (224, 144)
    if _renderer is None or _renderer.size != (w, h):
        _renderer = Renderer(w, h, detailed=True)
    texture = None
    _renderer.program["usePlate"].value = plate is not None
    if plate is not None:
        image = cv2.imread(str(plate))
        if image is None or image.shape[1] * 9 != image.shape[0] * 16:
            raise ValueError("Use a 16:9 empty scene")
        pixels = cv2.cvtColor(cv2.resize(image, (960, 540)), cv2.COLOR_BGR2RGB)
        texture = _renderer.ctx.texture((960, 540), 3, pixels.tobytes())
        texture.use(0)
    rng = np.random.default_rng(seed + 300)
    if trial is not None:
        if (
            not full
            or plate is not None
            or seed != trial.seed
            or exposure_seconds is not None
        ):
            raise ValueError("Benchmark requires the specified synthetic full frame")
        club, kind, foam = trial.club, trial.kind, trial.group == "foam"
        s = sample(club, kind, seed, foam, foam_grams=trial.foam_grams)
        inside, exposure, color = trial.inside, trial.exposure, trial.color
        rng.choice(list(COLORS))  # preserve frozen benchmark RNG
        light = str(rng.choice(list(LIGHT)))
        mat = appearance(_renderer, color, light, rng)
        family = CLUBS[club].family
        for key, value in dict(
            shaftLength=s["length"],
            woodScale={"wood": 0.79, "hybrid": 0.67}.get(family, 1.0),
            putter=family == "putter",
            venue=0,
            surfaceKind=0,
            netDistance=0.0,
            clutterMode=0,
        ).items():
            _renderer.program[key].value = value
    else:
        s = scenario(video_split(seed), seed)
        inside, exposure = profile(seed)
        foam = s["foam"]
        color, light = s["color"], s["light"]
        mat = configure(_renderer, s, rng)
    swing = MatrixSwing(s)
    if exposure_seconds is not None:
        if not 0 < exposure_seconds <= 1 / 240:
            raise ValueError("Exposure exceeds frame interval")
        exposure = exposure_seconds
    cm = int(rng.integers(18, 106))
    angle = int(rng.integers(0, 65))
    if pose is not None:
        cm, angle = pose
    if trial is not None:
        cm, angle = trial.cm, trial.angle
    cam = camera(cm, angle, rng)
    cam.readout = rng.uniform(0.0003, 0.00415)
    x, y, _ = cam.project(swing.origin)
    left = int(np.clip(x - 63, 0, cam.width - w))
    top = int(np.clip(y - 101, 0, cam.height - h))
    phase = rng.random()
    sigma = rng.uniform(0.38, 1.1)
    quality = int(rng.integers(64, 97))
    grain_sd = rng.uniform(2, 9 if inside else 4)
    frames, labels = [], []
    start = -7 if full else -4
    if trial is not None:
        start = -trial.lead
        post_frames = 33 - trial.lead
    marking = 3 if rng.random() < 0.15 else 5 if foam else 0
    for k in range(start, post_frames if full else 8):
        t = (k + phase) / 240
        if swing.pose(t + (cam.readout + exposure) / 2)[0][0] + swing.radius >= cutoff(
            swing, inside
        ):
            break
        rgb, mask = _renderer.frame(
            cam,
            swing,
            t,
            inside,
            seed,
            exposure,
            max(5, int(np.ceil(exposure * 3200))),
            crop=(left, top),
            marking=marking,
        )
        u, v, d, now = observation(cam, swing, t)
        d *= swing.radius / 0.021335
        visible = min(1.0, cv2.sumElems(mask)[0] / (255 * np.pi * (d / 2) ** 2))
        bgr = cv2.cvtColor(cv2.GaussianBlur(rgb, (5, 5), sigma), cv2.COLOR_RGB2BGR)
        noise = np.empty((h, w), np.uint8)
        cv2.randn(noise, 128, grain_sd)
        cv2.addWeighted(
            bgr, 1, cv2.cvtColor(noise, cv2.COLOR_GRAY2BGR), 1, -128, dst=bgr
        )
        frames.append(cv2.imencode(".jpg", bgr, [cv2.IMWRITE_JPEG_QUALITY, quality])[1])
        labels.append((u - left, v - top, d, visible, now))
    if texture is not None:
        _renderer.empty_plate.use(0)
        texture.release()
        s["private_plate"] = True
    if s["miss"]:
        s["shot"] = None
    metadata = s | dict(
        exposure=exposure,
        inside=inside,
        cm=cm,
        angle=angle,
        mat=mat,
        color=color,
        light=light,
        marking=marking,
        offset=phase,
        start=start,
        empirical=False,
        format="bgr",
        crop=[left, top, w, h],
        camera={
            k: v.tolist() if isinstance(v, np.ndarray) else v
            for k, v in asdict(cam).items()
        },
    )
    tmp = path.with_suffix(f".{os.getpid()}.tmp.npz")
    encode(tmp, frames, np.array(labels), metadata)
    tmp.replace(path)


def run(root, split, count, workers, plates=None, *, full=False):
    require_count(count, images=True, misses=True)
    if not 1 <= count <= 100000 or workers < 1:
        raise ValueError("Check size or workers")
    directory = root / split
    directory.mkdir(parents=True, exist_ok=True)
    backgrounds = sorted(plates.glob("*.jpg")) if plates else []
    if plates and (split != "train" or not backgrounds or any(directory.glob("*.npz"))):
        raise ValueError("Use private JPGs only in a new training directory")
    jobs = []
    for i in range(count):
        seed = BASE[split] + i
        path = directory / f"{seed}.npz"
        if not path.exists() or not plates:
            jobs.append(
                (
                    path,
                    seed,
                    split == "test" or full,
                    backgrounds[i % len(backgrounds)] if backgrounds else None,
                )
            )
    start = time.monotonic()
    with ProcessPoolExecutor(workers) as pool:
        for n, _ in enumerate(pool.map(render_job, jobs, chunksize=8), 1):
            if n % 250 == 0 or n == len(jobs):
                print(
                    split, n, len(jobs), round(time.monotonic() - start, 1), flush=True
                )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("split", choices=BASE)
    p.add_argument("count", type=int)
    p.add_argument("--workers", type=int, default=5)
    p.add_argument("--plates", type=Path, help="Private 16:9 empty scene JPGs")
    p.add_argument(
        "--full", action="store_true", help="Full sensor for baseline training"
    )
    a = p.parse_args()
    run(a.root, a.split, a.count, a.workers, a.plates, full=a.full)
