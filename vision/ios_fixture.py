"""Build an offline iPhone replay from a rendered synthetic swing."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import subprocess
from pathlib import Path

import cv2

from vision.dataset import read
from vision.scene import FPS


def fixture(path, folder):
    frames, cam, _, info = read(path)
    if info["empirical"]:
        raise ValueError("Expected a synthetic launch")
    folder.mkdir(parents=True, exist_ok=True)
    out = folder / "Replay.mov"
    # Hold the first image to exercise the stationary-ball detector.
    subprocess.run(
        [
            "ffmpeg",
            "-v",
            "error",
            "-y",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            "960x540",
            "-r",
            str(FPS),
            "-i",
            "-",
            "-c:v",
            "libx264",
            "-crf",
            "13",
            "-pix_fmt",
            "yuv420p",
            "-video_track_timescale",
            "60000",
            str(out),
        ],
        input=b"".join(f.tobytes() for f in [frames[0]] * 12 + frames),
        check=True,
    )
    cv2.imwrite(
        str(folder / "Preview.jpg"),
        cv2.cvtColor(frames[0], cv2.COLOR_RGB2BGR),
        [cv2.IMWRITE_JPEG_QUALITY, 97],
    )

    def point(p):
        u, v, _ = cam.project(p)
        return dict(x=float(u), y=float(v))

    tee = info.get("tee", 0.035 if info["club"] == "Driver" else 0.002)
    setup = dict(
        up=cam.matrix[:, 2].tolist(),
        focal=float(cam.focal),
        height=float(cam.eye[2]),
        tee=tee,
        k1=cam.k1,
        readout=cam.readout,
        ball=point([0, 0, 0.021335 + tee]),
        target=point([1.55, 0, 0]),
    )
    (folder / "Replay.json").write_text(json.dumps(setup, indent=2) + "\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("clip", type=Path)
    p.add_argument("folder", type=Path)
    a = p.parse_args()
    fixture(a.clip, a.folder)
