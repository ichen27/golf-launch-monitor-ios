"""Compare the iOS pre-contact models on the same five frames. Never read labels."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import struct
import subprocess
from pathlib import Path

import numpy as np

from vision.club_approach import ROOT, diameter


def build(binary):
    subprocess.run(
        [
            "xcrun",
            "swiftc",
            "-O",
            "-DCLUB_APPROACH_REPLAY",
            "iOS/Core/Calibration.swift",
            "iOS/Core/Ball.swift",
            "iOS/App/PortraitClubTrace.swift",
            "iOS/App/PortraitClubHead.swift",
            "vision/portrait_club_replay.swift",
            "-o",
            binary,
        ],
        cwd=ROOT,
        check=True,
    )


def inputs(folder):
    import cv2

    for path in sorted(folder.glob("*.json")):
        m = json.loads(path.read_text())
        jpg = path.with_suffix(".jpg")
        if jpg.exists():
            pixels = cv2.imread(str(jpg), cv2.IMREAD_GRAYSCALE)
        else:
            pixels = np.fromfile(path.with_suffix(".gray"), np.uint8)
        if pixels is None or pixels.size != 5 * 256 * 464:
            raise ValueError("Incomplete five-frame luma input")
        yield path.stem, m, pixels.reshape(5, 256, 464)


def replay(binary, model, bursts, destination, short=False):
    with (
        subprocess.Popen(
            [binary, model], stdin=subprocess.PIPE, stdout=subprocess.PIPE
        ) as proc,
        destination.open("x") as output,
    ):
        for key, m, pixels in bursts:
            rows = 192 if short else min(256, 960 - m["offset"][1])
            if not 192 <= rows <= 256:
                raise ValueError("Invalid camera offset")
            proc.stdin.write(struct.pack("<dddd", *m["address"], diameter(m), rows))
            proc.stdin.write(pixels[:, :rows].tobytes())
            proc.stdin.flush()
            reading = json.loads(proc.stdout.readline())
            row = dict(
                id=key,
                m=m,
                learned=reading.get("learned"),
                legacy=reading.get("legacy"),
            )
            print(json.dumps(row, allow_nan=False), file=output)
        proc.stdin.write(bytes(32))
        proc.stdin.close()
        if proc.wait():
            raise RuntimeError("Native replay failed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("model", type=Path)
    parser.add_argument("folder", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--short", action="store_true")
    args = parser.parse_args()
    if not args.binary.exists():
        build(args.binary)
    replay(args.binary, args.model, inputs(args.folder), args.destination, args.short)
