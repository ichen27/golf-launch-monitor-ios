"""Place reviewed pieces, export USD, and inspect the layout in OpenGL."""

import argparse
import json
import shutil
from collections import Counter
from pathlib import Path

import numpy as np
from PIL import Image
from review import approved

from course import ASSETS, components, placement, validate

VIEWS = ["tee", "bunker", "green", "water"]


def run(out, tracks, action):
    approved(out)
    data = components()
    validate(data)
    items = placement(data)
    print(Counter(k for k, m in items), flush=True)
    frames = json.loads((tracks / "frames.json").read_text())
    views = json.loads((tracks / "stills.json").read_text())
    assert len(frames) == 264 and len(views) == 4
    if action == "export":
        from unreal.export import export

        print(
            export(
                out / "Cove",
                data,
                items,
                frames,
                out / "finishes/Sky.jpg",
                out / "finishes/Ground.jpg",
                views=dict(zip(VIEWS, views)),
            )
        )
        shutil.copyfile(tracks / "frames.json", out / "Cove/frames.json")
        shutil.copyfile(
            ASSETS / "CoastalKit/Generated/Textures/Ryegrass.png",
            out / "Cove/Ryegrass.png",
        )
        (out / "Cove/Details.json").write_text(
            json.dumps(dict(zip(VIEWS, views)), indent=2) + "\n"
        )
        return
    from preview import Scene

    scene = Scene(out / "finishes", data)
    scene.stage(items)
    samples = np.array([p["ball"] for p in frames])
    for name in ["study", "reference"]:
        (out / name).mkdir(exist_ok=True)

    def pair(name, pose, trail=None, seconds=0):
        filename = name + ".jpg"
        with Image.open(tracks / filename) as image:
            for key, bg in [("study", None), ("reference", image)]:
                frame = scene.render(pose, trail, seconds, bg)
                frame.save(out / key / filename, quality=97, subsampling=0)

    for name, pose in zip(VIEWS, views):
        pair(name, pose)
    indexes = range(264) if action == "movie" else [0, 50, 78, 112, 154, 180, 225, 260]
    for i in indexes:
        pair(f"{i:04d}", frames[i], samples[36 : min(241, i + 1)], i / 24)
        if not i % 48:
            print(i, flush=True)


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    cli.add_argument("output", type=Path)
    cli.add_argument("tracks", type=Path)
    cli.add_argument("action", choices=["check", "movie", "export"])
    args = cli.parse_args()
    run(args.output, args.tracks, args.action)
