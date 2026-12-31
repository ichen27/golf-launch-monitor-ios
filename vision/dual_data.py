"""Paired, anonymized, calibrated impact windows from shared engine events."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import colorsys
import hashlib
import json
from pathlib import Path

import numpy as np

from vision.engine_video import DELIVERY, LAUNCH, EngineSwing, club_name, read_events
from vision.scene import Renderer
from vision.whole_swing import placement, projected_ball

FORMATS = ("portrait", "horizontal")
SHAPE = (192, 464)
TICKS = np.arange(-6, 10)
METRICS = (*LAUNCH[:3], *DELIVERY, *LAUNCH[3:], "carry", "offline")


def setup(mode, rng, scan, *, lateral=None):
    if mode not in FORMATS:
        raise ValueError(mode)
    portrait = mode == "portrait"
    radius, height, tilt = (2.5, 0.9, -3) if portrait else (1.86, 0.89, -16)
    cam = placement(
        "hands" if portrait else "control",
        portrait,
        radius + rng.uniform(-0.12, 0.12),
        height + rng.uniform(-0.06, 0.06),
        tilt + rng.uniform(-1.0, 1.0),
        scan,
        677.2727,
    )
    cam.width //= 2
    cam.height //= 2
    yaw = rng.uniform(-2, 2) * np.pi / 180
    m = np.array([[np.cos(yaw), -np.sin(yaw)], [np.sin(yaw), np.cos(yaw)]])
    cam.eye[:2] = m @ cam.eye[:2]
    cam.aim[:2] = m @ cam.aim[:2]
    if lateral is not None:
        if not portrait or not 0 < lateral < 1:
            raise ValueError("Expected a portrait lateral offset in meters")
        # Translate the lens and aim together, preserving the original yaw.
        shift = -lateral - cam.eye[1]
        cam.eye[1] += shift
        cam.aim[1] += shift
    return cam


def crop_at(cam, xy):
    h, w = SHAPE
    return np.clip(
        np.rint(xy).astype(int) - [w // 2, 146], 0, [cam.width - w, cam.height - h]
    )


def identifiers(event, miss):
    raw = f"dual1/{event['family']}/{event['id']}/{int(miss)}".encode()
    return hashlib.sha256(raw).hexdigest()[:20]


def foam_appearance(key):
    """Sample a paint and lighting once per burst, independently of camera and motion."""
    seed = hashlib.sha256(f"portrait-foam-v1/{key}".encode()).digest()
    rng = np.random.default_rng(int.from_bytes(seed[:8], "big"))
    if rng.random() < 0.75:
        saturation, value = rng.uniform(0.45, 0.98), rng.uniform(0.6, 1)
    else:
        # Include near-white and dark neutral balls that have no useful hue.
        saturation = rng.uniform(0, 0.08)
        value = rng.uniform(0.06, 0.3) if rng.random() < 0.5 else rng.uniform(0.85, 1)
    warmth = rng.uniform(-0.2, 0.2)
    gain = rng.uniform(0.58, 1.22)
    return dict(
        paint=colorsys.hsv_to_rgb(rng.random(), saturation, value),
        illuminant=(gain * (1 + warmth), gain, gain * (1 - warmth)),
        shadeEdge=rng.uniform(0.06, 0.9) if rng.random() < 0.25 else 0.0,
        surfaceKind=int(rng.choice([0, 0, 0, 2, 4, 5])),
        matGain=tuple(rng.uniform(0.65, 1.3, 3)),
    )


def render_window(
    renderer, event, mode, miss, *, lateral=None, station=None, foam_colors=False
):
    import cv2

    if foam_colors and (mode != "portrait" or event["split"] != "train"):
        raise ValueError("Foam colors are for portrait training only")
    key = identifiers(event, miss)
    rng = np.random.default_rng(int(key[:15], 16))
    # Only nuisance settings depend on this seed. Neither key nor seed enters a predictor.
    scan = rng.uniform(0, 0.00415)
    cam = setup(mode, rng, scan, lateral=lateral)
    indoor = bool(rng.integers(2))
    exposure = rng.uniform(0.00028, 0.0026 if indoor else 0.0012)
    phase = rng.uniform(-1, 1)
    tee = 0.035 if event["club"] == "Driver" else 0.0
    if station is not None:
        if mode != "portrait" or lateral is not None:
            raise ValueError("Station override requires an upright camera")
        cam, tee = station(cam, tee)
    seed = int(rng.integers(10000, 900000))
    swing = EngineSwing(event, seed, tee, miss)
    address = cam.project(swing.origin)[:2] + rng.normal(0, 0.85, 2)
    offset = crop_at(cam, address)
    shader = renderer.program
    shader["sideways"].value = mode == "portrait"
    shader["venue"].value = 2 if indoor else 0
    shader["clutterMode"].value = 1
    frames, dots = [], []
    appearance = foam_appearance(key) if foam_colors else {}
    previous = {name: shader[name].value for name in appearance}
    try:
        for name, value in appearance.items():
            shader[name].value = value
        for t in (TICKS + phase) / 240:
            rgb, _ = renderer.frame(
                cam,
                swing,
                t,
                indoor,
                seed,
                exposure,
                3,
                crop=offset,
                marking=5 if foam_colors else 4,
            )
            frames.append(cv2.cvtColor(rgb, cv2.COLOR_RGB2GRAY))
            dot = projected_ball(cam, swing, t)
            dots.append([*(dot[:2] - offset), dot[2]])
    finally:
        # A single renderer also produces the unchanged development and test splits.
        for name, value in previous.items():
            shader[name].value = value
    ok, jpg = cv2.imencode(".jpg", np.vstack(frames), [cv2.IMWRITE_JPEG_QUALITY, 88])
    if not ok:
        raise ValueError("Cannot encode window")
    meta = dict(
        mode=mode,
        station="trailArm" if mode == "portrait" else "rear",
        club=club_name(event["club"]),
        eye=cam.eye.tolist(),
        matrix=cam.matrix.tolist(),
        focal=cam.focal,
        offset=offset.tolist(),
        address=(address - offset).tolist(),
        scan=scan,
        exposure=exposure,
    )
    if station is not None:
        meta["teeMM"] = round(tee * 1000)
    labels = (
        [event["launch"][k] for k in LAUNCH[:3]]
        + [event["delivery"][k] for k in DELIVERY]
        + [event["launch"][k] for k in LAUNCH[3:]]
        + [event["carry"], event["offline"]]
    )
    answer = dict(
        family=event["family"],
        shape=event["shape"],
        indoor=indoor,
        miss=miss,
        dots=dots,
        phase=phase,
        values=None if miss else labels,
    )
    if foam_colors:
        answer["foamAppearance"] = appearance
    return key, meta, jpg, answer


def materialize(src, root, mode, start, step, limit, *, foam_colors=False):
    import cv2

    if foam_colors and mode != "portrait":
        raise ValueError("Foam colors are for portrait training only")
    # The same event IDs are used by both recipes. Never silently resume one
    # run from the other's cached windows.
    marker = root / mode / "foam-colors-v1"
    if marker.exists() != foam_colors:
        if not foam_colors or (root / mode / "inputs" / "train").exists():
            raise ValueError("Use a separate output directory for foam colors")
        marker.parent.mkdir(parents=True, exist_ok=True)
        marker.touch()
    cv2.setNumThreads(1)
    renderer = Renderer(SHAPE[1], SHAPE[0], True)
    try:
        for split in ("train", "dev", "test"):
            data, truth = [root / mode / name / split for name in ("inputs", "answers")]
            data.mkdir(parents=True, exist_ok=True)
            truth.mkdir(parents=True, exist_ok=True)
            events = read_events(src / (split + ".jsonl"))
            for i in range(start, min(len(events), limit), step):
                row = events[i]
                if row["split"] != split:
                    raise ValueError("Inconsistent event split")
                for miss in [False, True] if i % 10 == 0 else [False]:
                    key = identifiers(row, miss)
                    if (truth / (key + ".json")).exists():
                        continue
                    key, meta, jpg, answer = render_window(
                        renderer,
                        row,
                        mode,
                        miss,
                        foam_colors=foam_colors and split == "train",
                    )
                    (data / (key + ".jpg")).write_bytes(jpg.tobytes())
                    (data / (key + ".json")).write_text(
                        json.dumps(meta, allow_nan=False)
                    )
                    (truth / (key + ".json")).write_text(
                        json.dumps(answer, allow_nan=False)
                    )
                if ((i - start) // step) % 100 == 0:
                    print(mode, split, i, flush=True)
    finally:
        renderer.ctx.release()


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("pilot", type=Path)
    p.add_argument("destination", type=Path)
    p.add_argument("mode", choices=FORMATS)
    p.add_argument(
        "--foam-colors",
        action="store_true",
        help="Vary smooth ball paint, lighting and mats in portrait training windows only",
    )
    p.add_argument("--start", type=int, default=0)
    p.add_argument("--step", type=int, default=1)
    p.add_argument("--limit", type=int, default=5000)
    args = p.parse_args()
    if not 0 <= args.start < args.step or args.limit < 1:
        p.error("Expected nonnegative shard below step and positive event limit")
    materialize(
        args.pilot,
        args.destination,
        args.mode,
        args.start,
        args.step,
        args.limit,
        foam_colors=args.foam_colors,
    )
