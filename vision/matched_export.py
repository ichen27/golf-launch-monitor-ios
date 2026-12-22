"""Validate the sharp-time schedule and export two synthetic cameras' clocks."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import csv
import json
from pathlib import Path

import numpy as np
from PIL import Image

from .matched_capture import STYLES, WINDOWS, schedule
from .matched_measure import center, decode, measure
from .omni_phone import _codec
from .range_labels import row, scene


def validate(info, camera, shot, style):
    if (
        info.get("flight_end_key") != 592
        or info["camera"] != camera
        or info["shot"] != shot
        or info["style"] != style
        or info["frames"] != list(schedule(shot, style))
    ):
        raise ValueError("Capture and scheduled shot disagree")


def export_labels(study, camera, records, output):
    shot, pose = scene(study)
    labels = []
    for desc in records:
        if desc["fps"] != 240:
            continue
        for sample, key in enumerate([desc["key"], *desc["times"]], start=-1):
            t = (key - shot["impact"]) / 240
            labels.append(row(desc["index"], sample, t, shot, pose, camera))
    with output.open("x", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(labels[0]))
        w.writeheader()
        w.writerows(labels)


def encode(source, out, camera, rate):
    low, high = WINDOWS[rate]
    count = high - low + 1
    frames = np.empty((count, camera["height"], camera["width"], 3), np.uint8)
    for i in range(count):
        with Image.open(source / f"{rate}-{i:02d}.png") as f:
            if f.size != (camera["width"], camera["height"]) or f.mode != "RGB":
                raise ValueError("Expected a full RGB exposure")
            frames[i] = np.asarray(f)
    clip = out / ("Render.mp4" if rate == 30 else "Fast.mp4")
    if clip.exists():
        raise FileExistsError(clip)
    decoded = _codec(frames, rate, 14, mp4=clip)
    if any(np.array_equal(a, b) for a, b in zip(decoded, decoded[1:])):
        raise ValueError("Duplicated adjacent output frames")
    del frames, decoded
    decode(clip, camera, rate)


def process(study, capture, root, styles, landmarks=None):
    cameras = json.loads((study / "cameras.json").read_text())
    shot = json.loads((study / "shot.json").read_text())
    main = json.loads((capture / "complete.json").read_text())
    if main["probe"] or main["renderer"] != "PathTracing":
        raise ValueError("Expected a full path-traced sequence")
    for style in styles:
        out = root / style
        camera = cameras[style]
        info = main["scenes"][style]
        validate(info, camera, shot, style)
        for rate in WINDOWS:
            encode(capture / style, out, camera, rate)
        export_labels(study, camera, info["frames"], out / "burst.csv")
        feet = landmarks[style]["marks"][:4] if landmarks is not None else None
        report = measure(root, style, camera, feet)
        point = [report["render"][c] for c in ("u", "v")]
        if np.linalg.norm(point - center(camera)) > 2.5:
            raise ValueError("Resting ball is misregistered")
        print(
            style,
            "centre offset",
            round(report["offset_px"], 2),
            "mat delta",
            round(report["mat_luma_delta"], 2),
            flush=True,
        )


if __name__ == "__main__":
    a = argparse.ArgumentParser(description=__doc__)
    for k in ["study", "capture", "root"]:
        a.add_argument(k, type=Path)
    a.add_argument("--styles", nargs="+", choices=list(STYLES), default=list(STYLES))
    a.add_argument(
        "--landmarks",
        type=Path,
        help="First four marks must be the two ankles and two toe bases at setup",
    )
    args = a.parse_args()
    fits = json.loads(args.landmarks.read_text()) if args.landmarks else None
    process(args.study, args.capture, args.root, args.styles, fits)
