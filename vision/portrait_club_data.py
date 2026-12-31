"""Generate pre-contact luma clips and separate visible clubhead centroids."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import subprocess
from pathlib import Path

import numpy as np

from vision.dual_data import SHAPE, crop_at, identifiers, setup
from vision.engine_video import DELIVERY, EngineSwing
from vision.portrait_stations import SOURCE, frame_pose, pose
from vision.scene import Renderer


def visible_center(mask):
    """Reject edge-clipped heads and tiny visible fragments."""
    mass = mask.sum()
    if (
        mass < 255 * 25
        or mask[0].any()
        or mask[-1].any()
        or mask[:, 0].any()
        or mask[:, -1].any()
    ):
        return None
    y, x = np.nonzero(mask)
    return np.average(np.column_stack((x, y)), axis=0, weights=mask[y, x]).tolist()


def events(split, count, start):
    # Reserve independent station families above previous study indices.
    code = """import {stationEvent} from './course/engine/spin-pilot.js';
    for(let i=0;i<Number(process.argv[2]);i++)
      console.log(JSON.stringify(stationEvent(process.argv[1],Number(process.argv[3])+i)));"""
    with subprocess.Popen(
        ["node", "--input-type=module", "-e", code, split, str(count), str(start)],
        cwd=SOURCE,
        stdout=subprocess.PIPE,
    ) as stream:
        for line in stream.stdout:
            yield json.loads(line)
        if stream.wait():
            raise RuntimeError("Event generation failed")


def draw(renderer, event, view, miss):
    import cv2

    key = identifiers(event, miss)
    rng = np.random.default_rng(int(key[:15], 16))
    scan = rng.uniform(0, 0.00415)
    cam = setup("portrait", rng, scan)
    indoor = bool(rng.integers(2))
    exposure = rng.uniform(0.00028, 0.0026 if indoor else 0.0012)
    phase = rng.uniform(-1, 1)
    tee = 0.035 if event["club"] == "Driver" else 0.0
    if view == "varied":
        cam, tee = pose(cam, tee, int(event["family"][:12], 16))
    else:
        cam, tee = frame_pose(cam, tee, view)
    seed = int(rng.integers(10000, 900000))
    swing = EngineSwing(event, seed, tee, miss)
    address = cam.project(swing.origin)[:2] + rng.normal(0, 0.85, 2)
    offset = crop_at(cam, address)
    renderer.program["venue"].value = 2 if indoor else 0
    images, centers = [], []
    for stamp in (np.arange(-6, -1) + phase) / 240:
        rgb, mask = renderer.frame(
            cam, swing, stamp, indoor, seed, exposure, 3, crop=offset, marking=4
        )
        height = min(mask.shape[0], cam.height - int(offset[1]))
        rgb[height:] = rgb[height - 1]
        centers.append(visible_center(mask[:height]))
        images.append(cv2.cvtColor(rgb, cv2.COLOR_RGB2GRAY))
    meta = dict(
        address=(address - offset).tolist(),
        eye=cam.eye.tolist(),
        matrix=cam.matrix.tolist(),
        focal=cam.focal,
        scan=scan,
        offset=offset.tolist(),
        exposure=exposure,
        teeMM=round(tee * 1000),
    )
    truth = dict(
        family=event["family"],
        miss=miss,
        club=event["club"],
        view=view,
        centers=centers,
        delivery=[event["delivery"][k] for k in DELIVERY] if not miss else None,
    )
    return key, np.vstack(images), meta, truth


def generate(root, split, count, paired=False, start=4000):
    import cv2

    if (
        not 4000 <= start < 10000
        or not 1 <= count <= 10000 - start
        or (paired and split != "test")
    ):
        raise ValueError("Invalid station split")
    cv2.setNumThreads(1)
    renderer = Renderer(SHAPE[1], SHAPE[0] + 64, True)
    renderer.program["sideways"].value = True
    renderer.program["labelHead"].value = True
    renderer.program["clutterMode"].value = 1
    folder = root / split
    (folder / "inputs").mkdir(parents=True)
    (folder / "answers").mkdir()
    views = ("inward-low", "inward-level", "normal", "varied")
    try:
        for i, event in enumerate(events(split, count, start)):
            for view in (
                views if paired else [views[int(event["family"][-4:], 16) % len(views)]]
            ):
                for miss in [False, True] if i % 10 == 0 else [False]:
                    key, image, meta, truth = draw(renderer, event, view, miss)
                    name = key + "-" + str(views.index(view))
                    if not cv2.imwrite(
                        str(folder / "inputs" / (name + ".jpg")),
                        image,
                        [cv2.IMWRITE_JPEG_QUALITY, 88],
                    ):
                        raise OSError("Cannot save club burst")
                    for sub, item in (("inputs", meta), ("answers", truth)):
                        (folder / sub / (name + ".json")).write_text(
                            json.dumps(item, allow_nan=False)
                        )
            if (i + 1) % 100 == 0:
                print(split, i + 1, flush=True)
        if i + 1 != count:
            raise RuntimeError("Incomplete event split")
    finally:
        renderer.ctx.release()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("split", choices=["train", "dev", "test"])
    parser.add_argument("count", type=int)
    parser.add_argument("--start", type=int, default=4000)
    parser.add_argument("--paired", action="store_true")
    generate(**vars(parser.parse_args()))
