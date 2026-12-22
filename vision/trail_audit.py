"""Stream the two club families through the same Swift capture and contact code as Dimple."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import os
import struct
import subprocess
from pathlib import Path

import numpy as np

from vision.scene import Renderer
from vision.trail_scene import render


def collect(executable, output, split, blocks, model=None, first=0):
    import cv2

    if first < 0 or blocks <= 0 or (first + blocks) * 26 > 10000:
        raise ValueError("Expected whole, non-overlapping blocks of 26")
    if model and split == "train":
        raise ValueError("Collect training features without a trail model")
    cv2.setNumThreads(1)
    engine = Renderer(960, 540, detailed=True)
    env = dict(os.environ, HORIZONTAL_CLOSE="1", STRIKE_EXPOSURE_SECONDS=str(1 / 6000))
    for k in ["STRIKE_FIT", "STRIKE_NETWORK_DIR", "TRAIL_FIT"]:
        env.pop(k, None)
    if model:
        env["TRAIL_FIT"] = str(model.resolve(strict=True))
    with (
        output.open("x") as out,
        subprocess.Popen(
            [str(executable.resolve(strict=True))],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            env=env,
        ) as proc,
    ):
        try:
            for index in range(first * 26, (first + blocks) * 26):
                fov, tilt, x, y, frames, truth = render(index, engine, split=split)
                # Club family is selected before capture. No delivery or spin labels enter Swift.
                proc.stdin.write(
                    struct.pack(
                        "<7d", 60, 240, fov, tilt, x, y, truth["club"] == "Driver"
                    )
                )
                count = 0
                for frame in frames:
                    if (
                        frame.shape != (540, 960)
                        or frame.dtype != np.uint8
                        or count >= 60
                    ):
                        raise ValueError("Unexpected frame")
                    proc.stdin.write(np.ascontiguousarray(frame))
                    count += 1
                if count != 60:
                    raise ValueError("Incomplete clip")
                proc.stdin.flush()
                raw = proc.stdout.readline()
                if not raw:
                    raise RuntimeError(f"No Swift response on {index}")
                pred = json.loads(raw)
                out.write(
                    json.dumps(dict(ref=truth, pred=pred), allow_nan=False) + "\n"
                )
                out.flush()
                if index % 26 == 25:
                    print(split, index + 1, flush=True)
        finally:
            proc.stdin.close()
    if proc.returncode:
        raise RuntimeError("Swift capture failed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("split", choices=["train", "dev", "test"])
    parser.add_argument("--blocks", type=int, required=True)
    parser.add_argument("--first", type=int, default=0)
    parser.add_argument("--model", type=Path)
    args = parser.parse_args()
    collect(**vars(args))


if __name__ == "__main__":
    main()
