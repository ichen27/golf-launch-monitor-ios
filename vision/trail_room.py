"""Create labelled Trail address patches in a camera-matched rendered room."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import json
from pathlib import Path

import numpy as np

from .indoor_study import load, save
from .transfer_study import digest


def _ball(rgb, x, y, r, color, rng):
    """Shade an antialiased sphere with contact occlusion and a cast shadow."""
    import cv2

    h, w = rgb.shape[:2]
    u, v = np.meshgrid(np.arange(w), np.arange(h), sparse=True)
    # Work only on a small patch, even on a large backdrop.
    region = np.s_[
        max(0, int(y - 2 * r)) : int(y + 4 * r), max(0, int(x - 4 * r)) : int(x + 4 * r)
    ]
    a = (u[:, region[1]] - x) / r
    b = (v[region[0], :] - y) / r
    shadow = np.exp(-((a + 0.3) ** 2 * 0.94 + (b - 1.30) ** 2 * 0.77))
    contact = np.exp(-((a * 1.4) ** 2 + ((b - 0.86) * 3.8) ** 2))
    patch = rgb[region].astype(float) * (1 - 0.4 * shadow - 0.38 * contact)[:, :, None]
    z = np.sqrt(np.maximum(1 - a * a - b * b, 0))
    sun = np.maximum(0, -0.24 * a - 0.77 * b + 0.59 * z)
    linear = (0.28 + 0.72 * sun**0.68) * rng.uniform(0.9, 1.09) + rng.normal(
        0, 0.019, z.shape
    )
    light = np.array(color) * linear[:, :, None] + (sun**38)[:, :, None] * rng.uniform(
        11, 51
    )
    opacity = np.clip(0.5 + (1 - np.hypot(a, b)) * r, 0, 1)[:, :, None]
    rgb[region] = cv2.convertScaleAbs(
        np.clip(patch * (1 - opacity) + light * opacity, 0, 255)
    )


def _iron(rgb, x, y, r, rng):
    """The near lip of the iron masks a variable fraction of the lower cap."""
    import cv2

    x += r * rng.uniform(-0.58, 0.58)
    y += r * rng.uniform(-0.34, 1.54)
    angle = rng.uniform(-0.31, 0.14)
    dx, dy = np.cos(angle), np.sin(angle)

    def pt(a, b):
        return (round(x + r * (a * dx - b * dy)), round(y + r * (a * dy + b * dx)))

    a = pt(-1.4, 0.43)
    b = pt(-rng.uniform(10, 19), -27)
    steel = int(rng.integers(35, 140))
    cv2.line(rgb, a, b, (steel, steel, steel), max(2, round(0.35 * r)), cv2.LINE_AA)
    cv2.line(rgb, a, b, (192, 194, 196), 1, cv2.LINE_AA)
    for offset, light in ((0.29, 0.4), (0.03, 0.78), (0, 1)):
        center = pt(0.02, 0.49 + offset)
        shade = int(steel * light)
        cv2.ellipse(
            rgb,
            center,
            (round(1.78 * r), round(0.55 * r)),
            np.degrees(angle),
            0,
            360,
            (shade, shade, shade),
            -1,
            cv2.LINE_AA,
        )
    glint = int(rng.integers(145, 246))
    cv2.line(
        rgb,
        pt(-1.48, 0.23),
        pt(1.36, 0.1),
        (glint,) * 3,
        max(1, round(0.17 * r)),
        cv2.LINE_AA,
    )


def sample(image, meta, seed):
    import cv2

    if (
        image.shape != (540, 960, 3)
        or image.dtype != np.uint8
        or meta["view"] != "trail"
    ):
        raise ValueError("Expected 960 by 540 RGB Trail plate")
    rng = np.random.default_rng(seed)
    r = meta["diameter_px"] * 0.5 * rng.uniform(0.88, 1.16)
    x, y = np.array(meta["center"]) + rng.uniform([-3, -1.7], [3, 1.7]) * r
    if not (3 < r < 23 and 5 * r < x < 960 - 5 * r and 3 * r < y < 540 - 3 * r):
        raise ValueError("Invalid projection")
    rgb = image.copy()
    if rng.random() < 0.38:
        _ball(
            rgb,
            rng.uniform(754, 893),
            rng.uniform(353, 490),
            r * 0.85,
            [228, 225, 218],
            rng,
        )
    kind = rng.choice(["orange", "white", "empty"], p=[0.72, 0.12, 0.16])
    if kind != "empty":
        color = (
            [235, rng.uniform(41, 102), rng.uniform(8, 50)]
            if kind == "orange"
            else [252, 248, 244]
        )
        _ball(rgb, x, y, r, color, rng)
    iron = bool(rng.random() < 0.76)
    if iron:
        _iron(rgb, x, y, r, rng)
    rgb = cv2.GaussianBlur(rgb, (5, 5), rng.uniform(0.39, 1.06))
    gain = rng.uniform(0.81, 1.15) * rng.uniform(0.96, 1.04, 3).astype("float32")
    rgb = np.clip(
        rgb * gain + rng.normal(0, 1.9, rgb.shape[:2]).astype("float32")[:, :, None],
        0,
        255,
    ).astype("uint8")
    ok, data = cv2.imencode(
        ".jpg", rgb[:, :, ::-1], [cv2.IMWRITE_JPEG_QUALITY, int(rng.integers(74, 96))]
    )
    if not ok:
        raise ValueError("Failed camera encoding")
    return cv2.imdecode(data, 1)[:, :, ::-1].copy(), dict(
        center=None if kind == "empty" else [x, y], cover=str(kind), iron=iron
    )


def generate(bank, out, per_view=32):
    import cv2

    out.mkdir(parents=True, exist_ok=False)
    items = []
    rows = []
    for i, meta in enumerate(load(bank / "bank.json")):
        path = bank / meta["file"]
        image = cv2.imread(str(path))[:, :, ::-1]
        for j in range(per_view):
            seed = 16500000 + len(rows)
            frame, labels = sample(image, meta, seed)
            stem = f"room-{seed}"
            dst = out / (stem + ".npy")
            np.save(dst, frame)
            sha = digest(dst)
            rows.append(
                dict(
                    dataset="room-plates",
                    version="v1",
                    modality="rendered",
                    event_id=stem,
                    family_id=f"plate-{i}",
                    seed=seed,
                    view="trail",
                    split="train",
                    asset_sha256=sha,
                )
            )
            items.append(
                dict(
                    stem=stem,
                    event_id=stem,
                    view="trail",
                    arm="room",
                    source=sha,
                    path=str(dst),
                    sha256=sha,
                    plate=digest(path),
                    **labels,
                )
            )
    (out / "inventory.jsonl").write_text("".join(json.dumps(r) + "\n" for r in rows))
    save(out / "train.json", items)


if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bank", type=Path)
    parser.add_argument("out", type=Path)
    generate(**vars(parser.parse_args()))
