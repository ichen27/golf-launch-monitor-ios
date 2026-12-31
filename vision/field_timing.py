"""Paired row-timing sensitivity on full-frame, pre-cut synthetic strikes."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import subprocess
from dataclasses import replace
from pathlib import Path

import numpy as np

from vision.dataset import read
from vision.detect import detect, load
from vision.track import measure


def compress(frames):
    # Match the phone's per-pixel budget at half linear resolution. This is
    # an extra round trip on decoded JPEGs, not an emulation of VideoToolbox.
    cmd = ["ffmpeg", "-v", "error", "-threads", "1"]
    raw = ["-pix_fmt", "rgb24", "-f", "rawvideo"]
    encode = (
        cmd
        + raw
        + [
            "-s",
            "960x540",
            "-r",
            "240",
            "-i",
            "pipe:0",
            "-c:v",
            "libx264",
            "-threads",
            "1",
            "-preset",
            "veryfast",
            "-pix_fmt",
            "yuv420p",
            "-bf",
            "0",
            "-g",
            "60",
            "-b:v",
            "18M",
            "-f",
            "h264",
            "pipe:1",
        ]
    )
    decode = (
        cmd
        + [
            "-f",
            "h264",
            "-framerate",
            "240",
            "-i",
            "pipe:0",
            "-fps_mode",
            "passthrough",
        ]
        + raw
        + ["pipe:1"]
    )

    def pipe(args, data):
        return subprocess.run(
            args, input=data, stdout=subprocess.PIPE, check=True
        ).stdout

    data = pipe(decode, pipe(encode, np.stack(frames).tobytes()))
    return list(np.frombuffer(data, np.uint8).reshape(len(frames), 540, 960, 3))


def score(folder, weights, h264=False):
    net = load(weights)
    groups = {}
    for path in sorted(folder.glob("*.npz")):
        frames, cam, _, s = read(path)
        if s["miss"] or s["foam"]:
            continue
        if s.get("crop") != [0, 0, cam.width, cam.height] or s["empirical"]:
            raise ValueError("Expected full synthetic frames")
        det = detect(net, compress(frames) if h264 else frames)
        group = groups.setdefault(
            "long" if s["exposure"] > 0.00135 else "short",
            dict(strikes=0, calibrated=0, uncorrected=0, both=0),
        )
        group["strikes"] += 1
        passes = []
        for name, config in [
            ("calibrated", cam),
            ("uncorrected", replace(cam, readout=0.0)),
        ]:
            _, est = measure(config, det, wide=True)
            ok = est is not None and np.all(
                np.abs(np.subtract(est[:3], s["shot"][:3])) <= [3, 1.5, 1.5]
            )
            group[name] += int(ok)
            passes.append(ok)
        group["both"] += int(all(passes))
    if not groups:
        raise ValueError("Missing regulation strikes")
    return groups


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("weights", type=Path)
    p.add_argument("--h264", action="store_true")
    a = p.parse_args()
    print(json.dumps(score(a.folder, a.weights, a.h264), indent=2))
