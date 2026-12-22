"""Deprecated archive. Encode synchronized, slowed crops of two matched swings for inspection."""

import argparse
import json
import subprocess
from contextlib import ExitStack
from pathlib import Path

import cv2
import numpy as np

from vision.impact_views import VIEWS

ORDER = ("range", "narrow", "raised", "guide")


def frames(clips, rows):
    for i, club in zip((4, 5), ("Driver", "7 iron")):
        with ExitStack() as stack:
            tiles = []
            for view in ORDER:
                folder = clips / f"{i:04d}-{view}"
                cap = cv2.VideoCapture(str(folder / "swing.mp4"))
                stack.callback(cap.release)
                ball = json.loads((folder / "setup.json").read_text())["calibration"][
                    "ball"
                ]
                u, v = round(2 * ball["x"]), round(2 * ball["y"])
                tiles.append((cap, u, v, view))
            for frame in range(49):
                image = np.full((900, 1440, 3), (32, 26, 21), np.uint8)
                for j, (cap, u, v, key) in enumerate(tiles):
                    ok, pixels = cap.read()
                    if not ok:
                        raise ValueError("Incomplete movie")
                    if frame < 21:
                        continue
                    x = 720 * (j % 2)
                    y = 450 * (j // 2)
                    tile = image[y : y + 450, x : x + 720]
                    tile[54:434, 8:712] = pixels[v - 220 : v + 160, u - 352 : u + 352]
                    dist, az, h = VIEWS[key]
                    label = (
                        f"{az} deg   /   {dist:.2f} m away   /   {h * 100:.0f} cm high"
                    )
                    cv2.putText(
                        tile,
                        label,
                        (17, 34),
                        cv2.FONT_HERSHEY_SIMPLEX,
                        0.66,
                        (248, 248, 248),
                        1,
                        cv2.LINE_AA,
                    )
                    cv2.putText(
                        tile,
                        f"{club}   {rows[i]['truth']['speed']:.1f} mph",
                        (477, 34),
                        cv2.FONT_HERSHEY_SIMPLEX,
                        0.66,
                        (82, 182, 255),
                        2,
                        cv2.LINE_AA,
                    )
                    if frame >= 40:
                        reading = rows[i]["views"][key]
                        text = "Club unavailable"
                        if "club" in reading:
                            text = f"Club {reading['club']['speed']:.1f} mph"
                        cv2.rectangle(tile, (8, 379), (320, 434), (32, 26, 21), -1)
                        cv2.putText(
                            tile,
                            text,
                            (19, 413),
                            cv2.FONT_HERSHEY_SIMPLEX,
                            0.77,
                            (248, 248, 248),
                            2,
                            cv2.LINE_AA,
                        )
                if frame >= 21:
                    yield image
            for _ in range(6):
                yield image


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("clips", type=Path)
    p.add_argument("rows", type=Path)
    p.add_argument("out", type=Path)
    args = p.parse_args()
    cmd = [
        "ffmpeg",
        "-nostdin",
        "-loglevel",
        "error",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "bgr24",
        "-s",
        "1440x900",
        "-r",
        "6",
        "-i",
        "-",
        "-pix_fmt",
        "yuv420p",
        "-c:v",
        "libx264",
        "-crf",
        "18",
        "-movflags",
        "+faststart",
        str(args.out),
    ]
    with subprocess.Popen(cmd, stdin=subprocess.PIPE) as proc:
        for image in frames(args.clips, json.loads(args.rows.read_text())):
            proc.stdin.write(image)
        proc.stdin.close()
        if proc.wait():
            raise RuntimeError("Encoding failed")


if __name__ == "__main__":
    main()
