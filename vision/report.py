"""Build a self-contained report from synthetic examples and paired test results."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import base64
import json
from pathlib import Path

import cv2
import numpy as np

from vision.dataset import read
from vision.placement import GRID
from vision.scene import Camera, Renderer, Swing


def picture(rgb, quality):
    raw = cv2.imencode(
        ".webp",
        cv2.cvtColor(rgb, cv2.COLOR_RGB2BGR),
        [cv2.IMWRITE_WEBP_QUALITY, quality],
    )[1]
    return "data:image/webp;base64," + base64.b64encode(raw).decode()


def gallery():
    r = Renderer(detailed=True)
    items = []
    for i, shot in enumerate(
        ([145, 11, -1, 2300, 3], [104, 20, 1, 5200, 6], [71, 33, 4, 7350, 4])
    ):
        s = Swing(shot, detailed=True)
        views = [([0.25, 0.121, 0.111], [-0.06, 0, 0.04], -0.00165)]
        if i == 0:
            views.insert(0, ([0.119, 0.06, 0.066], [0, 0, s.origin[2]], -0.005))
        for eye, aim, t in views:
            c = Camera(np.array(eye), np.array(aim), 1030.0)
            rgb, _ = r.frame(c, s, t, False, 902001, 0, 1)
            items.append(picture(rgb, 93))
    return items


def examples(folder):
    # One indoor driver, one outdoor iron. Matched across all poses.
    pictures = {}
    for i in [0, 3]:
        for h, a in GRID:
            path = folder / f"{i:04d}-{h:02d}-{a:02d}.npz"
            frames, _, _, info = read(path)
            if info["empirical"] or info["seed"] != 902000 + i:
                raise ValueError("Report accepts only synthetic placement grid clips")
            tiles = [
                cv2.resize(f, (480, 270), interpolation=cv2.INTER_AREA)
                for f in frames[:15]
            ]
            sheet = np.vstack([np.hstack(tiles[j : j + 5]) for j in range(0, 15, 5)])
            pictures[path.name] = dict(
                image=picture(sheet, 80), offset=info["start"] + info["offset"]
            )
    return pictures


def report(root, out):
    clips = examples(root / "grid")
    for row in json.loads((root / "grid.json").read_text()):
        if row["clip"] in clips:
            clips[row["clip"]].update(
                track=row["tracks"], estimate=row["estimate"], actual=row["actual"]
            )
    data = dict(clips=clips, gallery=gallery())
    for split in ["grid", "confirm"]:
        data[split] = json.loads((root / (split + ".summary.json")).read_text())
    data["stress"] = json.loads((root / "stress.json").read_text())
    template = Path(__file__).with_name("report.html").read_text()
    out.write_text(template.replace("/*DATA*/", json.dumps(data, allow_nan=False)))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    a = p.parse_args()
    report(a.root, a.out)
