"""Render individual components first. The assembly pass requires a reviewed manifest."""

import argparse
import hashlib
import json
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

from course import (
    MODEL,
    SAND,
    components,
    finishes,
    height,
    lattice,
    transform,
    validate,
)
from preview import Scene

UNITS = [
    "cypress",
    "pine",
    "willow",
    "fescue",
    "broom",
    "lupine",
    "ball",
    "marker",
    "stone",
    "flag",
    "pole",
    "cup",
]
GROUND = ["tee", "fairway", "first cut", "pond", "distant hills", "sky", "ocean"]
TITLES = (
    UNITS
    + GROUND
    + [f"green {i + 1:02d}" for i in range(5)]
    + [f"sand {i + 1:02d}" for i in range(11)]
)


def signature(directory):
    digest = hashlib.sha256()
    for name in [
        "vegetation.py",
        "terrain.py",
        "course.py",
        "preview.py",
        "look.frag",
        "review.py",
    ]:
        digest.update(Path(__file__).with_name(name).read_bytes())
    for name in ["Sky.jpg", "Ground.jpg"]:
        digest.update((directory / "finishes" / name).read_bytes())
    return digest.hexdigest()


def inspect(out):
    target = out / "details"
    target.mkdir(exist_ok=True, parents=True)
    if not (out / "finishes/Ground.jpg").exists():
        finishes(out / "finishes")
    data = components()
    validate(data)
    x, z = np.meshgrid([-10, 10], [-10, 10])
    floor = lattice(x, 0, z, "89977d")
    scene = Scene(out / "finishes", {**data, "floor": floor}, (560, 360))
    for slug in UNITS:
        p = data[slug][0]
        lo, hi = p.min(axis=0), p.max(axis=0)
        size = max(np.ptp(p, axis=0) * [0.72, 1, 0.72])
        center = (lo + hi) / 2
        foot = transform(0, -lo[1] / size, 0, scale=1 / size)
        foot[0, 3] = -center[0] / size
        foot[2, 3] = -center[2] / size
        scene.stage([(slug, foot), ("floor", transform(y=-0.002))], (0, 0.5, 0), 1.55)
        for j, direction in enumerate([[0.6, 0.46, -1.92], [-1.69, 0.83, -0.94]]):
            aim = np.array([0, (hi[1] - lo[1]) / (2 * size), 0])
            if slug == "pole" and j == 1:
                aim[1] = 0.97
                direction = [0.15, 0.02, -0.11]
            if slug == "cup":
                direction = [1, 1.95, -1.0]
                if j:
                    direction = [0, 2.15, -0.32]
            im = scene.render(dict(eye=aim + direction, aim=aim, fov=38))
            im.save(target / f"{slug}-{j}.jpg", quality=94)
    views = [
        (0, 0, 5),
        (0, 220, 23),
        (-42, 80, 15),
        (38, 60, 34),
        (0, 100, 260),
        (0, 0, 200),
        (0, 0, 80),
    ]
    views += [(s["x"], s["z"], s["w"] * 1.4) for s in MODEL["spots"]]
    views += [(x, z, max(w, d) * 1.65) for x, z, w, d, a in SAND]
    for i, (x, z, r) in enumerate(views):
        slug = TITLES[len(UNITS) + i]
        y = max(-9, height(x, z))
        positions = [("ground", transform())]
        if slug == "pond":
            positions.append(("water", transform()))
        if slug == "distant hills":
            positions = [("hills", transform())]
        if slug == "ocean":
            positions = [("ocean", transform())]
        if slug == "sky":
            positions = []
        scene.stage(positions, (x, y, z), r * 2.35)
        for j, direction in enumerate([[-0.54, 0.94, -1.35], [0.16, 1.98, -0.25]]):
            aim = np.array([x, y, z])
            if i == 6:
                aim = np.array([0, -11, 340])
                direction = [-0.66 * j, 0.22 + 0.3 * j, -1.63]
            if i in (4, 5):
                aim = np.array([100 * j, 40 + (i - 4) * 80, 340])
                direction = [-0.82 * j, -0.17 - (i - 4) * 0.18, -1.28]
            im = scene.render(dict(eye=aim + np.array(direction) * r, aim=aim, fov=49))
            im.save(target / f"{slug}-{j}.jpg", quality=94)
    for a, b, title in [
        (0, 12, "specimens"),
        (12, 24, "surfaces"),
        (24, 35, "bunkers"),
    ]:
        proof = Image.new("RGB", (4 * 310, 6 * 228), "#182528")
        draw = ImageDraw.Draw(proof)
        for k, slug in enumerate(TITLES[a:b]):
            for j in range(2):
                col, row = (2 * k + j) % 4, k // 2
                small = Image.open(target / f"{slug}-{j}.jpg").resize(
                    (305, 196), Image.Resampling.LANCZOS
                )
                proof.paste(small, (col * 310, row * 228))
                draw.text(
                    (col * 310 + 7, row * 228 + 201),
                    slug.upper() + "   " + ("A" if not j else "B"),
                    font_size=14,
                    fill="#f4ebd9",
                )
        proof.save(out / (title + ".jpg"), quality=92)
    (out / "review.json").write_text(
        json.dumps(dict(signature=signature(out), pieces=TITLES, accepted=[]), indent=2)
        + "\n"
    )


def approved(directory):
    report = json.loads((directory / "review.json").read_text())
    if report["signature"] != signature(directory) or set(report["accepted"]) != set(
        TITLES
    ):
        raise ValueError(
            "Review both images of each component before placing the course"
        )


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    cli.add_argument("directory", type=Path)
    args = cli.parse_args()
    inspect(args.directory)
