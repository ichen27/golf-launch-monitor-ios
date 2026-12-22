"""Compare two exposures on one synthetic shot using the same frame times."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import subprocess
import tempfile
from pathlib import Path

import cv2
import numpy as np

from vision.dataset import read
from vision.field_render import render_job


def compare(root):
    panels = []
    with tempfile.TemporaryDirectory() as temp:
        for i, ms in enumerate([0.5, 4.038]):
            path = Path(temp) / f"{i}.npz"
            render_job((path, 6400097, True, None), exposure_seconds=ms / 1000)
            frames, _, truth, _ = read(path)
            frameset = []
            for j, (frame, (x, y, d, _, t)) in enumerate(zip(frames, truth)):
                # Zoom into the same known simulated position in both views.
                patch = cv2.getRectSubPix(frame, (160, 90), (float(x), float(y)))
                panel = np.full((496, 640, 3), [12, 26, 32], dtype=np.uint8)
                panel[76:436] = cv2.resize(patch, (640, 360))
                cv2.putText(
                    panel,
                    f"{ms:g} ms exposure",
                    (24, 49),
                    0,
                    0.95,
                    (190, 239, 143),
                    2,
                    cv2.LINE_AA,
                )
                cv2.putText(
                    panel,
                    f"Simulated orange foam   /   240 fps   /   {t * 1000:+.1f} ms",
                    (24, 474),
                    0,
                    0.59,
                    (230, 233, 240),
                    1,
                    cv2.LINE_AA,
                )
                frameset.append(panel)
            panels.append(frameset)
    images = [np.hstack(pair) for pair in zip(*panels)]
    cv2.imwrite(str(root / "exposure.png"), cv2.cvtColor(images[10], cv2.COLOR_RGB2BGR))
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
            "1280x496",
            "-r",
            "4",
            "-i",
            "pipe:0",
            "-vcodec",
            "libx264",
            "-crf",
            "16",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
            str(root / "exposure.mp4"),
        ],
        input=np.stack(images).tobytes(),
        check=True,
    )


if __name__ == "__main__":
    compare(Path("examples/validation"))
