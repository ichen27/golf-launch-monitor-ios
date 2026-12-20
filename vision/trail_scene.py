"""Short, uncompressed synthetic bursts for the close rear-side Horizontal audit.

Coordinates in metres are downrange, across the line to the right, and up.
One disjoint 26-clip block has 12 driver and 12 iron strikes, then a whiff
with each club. Only the impact window moves. This is not a timing benchmark
for full swings or a simulation of the phone's video compression.
"""

from copy import copy
from math import atan, atan2, degrees, hypot

import numpy as np

from vision.impact_views import PLAIN, trial
from vision.scene import FPS, Camera

_START = {"train": 26_000, "dev": 52_000, "test": 78_000}
_EXPOSURE = 1 / 6000


def _plate(swing, ball):
    """Keep the tee and mat invariant. Put absent objects outside the view."""
    plate = copy(swing)
    _, texture, _, basis, shaft = swing.pose(0)
    hidden = np.array([12.0, 12.0, 1.0])
    center = swing.origin if ball else hidden
    plate.omega = 0.0
    plate.pose = lambda t: (center, texture, hidden, basis, shaft)
    return plate


def render(index, renderer, split="train"):
    """Return horizontal FOV and downward tilt (degrees), tap x/y (pixels),
    a stream of 60 grayscale frames, and separate evaluation labels.

    Use one detailed Renderer(960, 540, detailed=True) per worker. Consume
    the entire iterator before reusing the renderer. Whiffs have zero launch
    and no valid contact or spin label.
    """
    if split not in _START or not 0 <= index < 10_000:
        raise ValueError("Expected train/dev/test and an index from 0 to 9999")
    if not renderer.detailed or renderer.size != (960, 540):
        raise ValueError("Use Renderer(960, 540, detailed=True)")
    swing, spec = trial(_START[split] + index)
    rng = np.random.default_rng([spec["seed"], 75120])
    eye = [-0.10, 0.75, 1.20] + rng.uniform(-0.02, 0.02, 3)
    aim = [0.16, 0.0, 0.17] + rng.uniform(-0.015, 0.015, 3)
    focal = rng.uniform(710, 740)
    cam = Camera(eye, aim, focal, readout=rng.uniform(0.0027, 0.0033))
    dx, dy, dz = aim - eye
    yaw = degrees(atan2(dx, -dy))
    tilt = degrees(atan2(-dz, hypot(dx, dy)))
    fov = degrees(2 * atan(480 / focal))
    x, y, _ = cam.project(swing.origin)
    x, y = np.array([x, y]) + rng.uniform(-3, 3, 2)
    impact = (34 + rng.random()) / FPS
    light = str(rng.choice(["day", "cool", "warm", "dim", "bright", "shade"]))
    truth = dict(
        **spec,
        split=split,
        index=index,
        light=light,
        impact=impact,
        yaw=yaw,
        tilt=tilt,
        eye=eye.tolist(),
        aim=aim.tolist(),
        focal=focal,
        readout=cam.readout,
        exposure=_EXPOSURE,
    )
    if spec["miss"]:
        truth["shot"] = [0.0] * 5

    def frames():
        import cv2

        from vision.color_scenes import appearance

        appearance(renderer, "white", light, rng)
        renderer.program["shaftLength"].value = spec["length"]
        renderer.program["clutterMode"].value = int(rng.integers(3))

        def image(scene, t=0.0, samples=1):
            rgb, _ = renderer.frame(
                cam, scene, t, True, spec["seed"], _EXPOSURE, samples, marking=PLAIN
            )
            gray = cv2.cvtColor(rgb, cv2.COLOR_RGB2GRAY)
            return cv2.GaussianBlur(gray, (3, 3), 0.6)

        still = image(_plate(swing, True))
        empty = still if spec["miss"] else image(_plate(swing, False))
        # Different grain offsets avoid exactly frozen frames without
        # allocating a whole burst or changing OpenCV's global RNG.
        noise = rng.normal(0, 5 if light == "dim" else 3, (604, 1024)).astype(np.int8)
        for k, (i, j) in enumerate(rng.integers(0, 65, (60, 2))):
            if k < 28:
                frame = still
            elif k <= 41:
                frame = image(swing, k / FPS - impact, 3)
            else:
                frame = empty
            yield cv2.add(frame, noise[i : i + 540, j : j + 960], dtype=cv2.CV_8U)

    return fov, tilt, float(x), float(y), frames(), truth
