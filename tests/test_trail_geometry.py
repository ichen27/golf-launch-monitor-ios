import unittest
from copy import deepcopy

import numpy as np

from flight import FORCE_SCALE, RADIUS
from vision.engine_video import Sensor, synthetic_profile
from vision.trail_geometry import apply


def example():
    meta = synthetic_profile().calibration
    camera = Sensor(meta)
    speed = 100 * 0.44704
    u, a = np.deg2rad([14, -3])
    heading = np.array([np.cos(a), np.sin(a), 0])
    vertical = np.array([0, 0, 1])
    velocity = speed * (np.cos(u) * heading + np.sin(u) * vertical)
    lift = speed * (np.cos(u) * vertical - np.sin(u) * heading)
    drag = 0.23 + 0.12 / (1 + (speed / 32) ** 6)
    acc = (
        FORCE_SCALE * speed * (lift * 0.25 / (1 + (speed / 65) ** 3) - drag * velocity)
        - 9.80665 * vertical
    )
    track = []
    for t in np.arange(1, 18) / 240:
        x, y, d = camera.project(RADIUS * vertical + velocity * t + 0.5 * acc * t * t)
        track.append(
            dict(
                pixel=dict(x=(x - 0.5) / 2, y=(y - 0.5) / 2),
                diameter=d / 2,
                time=0.12 + t,
            )
        )
    raw = dict(
        launch=dict(mph=99, elevation=14.4, direction=-2.9, impactSeconds=0.12),
        track=track,
    )
    return raw, meta


class TrailGeometryTests(unittest.TestCase):
    def test_recovers_signed_launch_on_curved_flight(self):
        raw, meta = example()
        original = deepcopy(raw)
        result = apply(raw, meta)
        self.assertEqual(raw, original)
        fit = result["launch"]
        self.assertAlmostEqual(fit["mph"], 100, delta=0.1)
        self.assertAlmostEqual(fit["elevation"], 14, delta=0.03)
        self.assertAlmostEqual(fit["direction"], -3, delta=0.03)
        self.assertAlmostEqual(fit["impactSeconds"], 0.12, delta=0.0001)
        self.assertLess(fit["medianPixelError"], 0.1)

    def test_does_not_consume_spin_club_or_render_pose(self):
        raw, meta = example()
        source = dict(raw, spin={"rpm": 11000, "axisDegrees": -35}, club={"speed": 40})
        result = apply(
            source, dict(meta, eye=[25, 50, 100], matrix=None, scan=0.02, readout=0.003)
        )
        self.assertEqual(result["launch"], apply(raw, meta)["launch"])
        for key in ("spin", "club", "track"):
            self.assertEqual(result[key], source[key])

    def test_preserve_missing_and_unsupported_results(self):
        raw, meta = example()
        for replacement in (
            dict(foam={}),
            dict(k1=0.01),
            dict(screenEdge=True),
            dict(matStart={"x": 10, "y": 5}),
        ):
            self.assertIs(apply(raw, dict(meta, **replacement)), raw)
        for row in (
            {},
            dict(track=raw["track"]),
            dict(raw, track=raw["track"][:4]),
            dict(raw, track=raw["track"][::-1]),
        ):
            self.assertIs(apply(row, meta), row)
        raw["track"][2]["diameter"] = float("nan")
        self.assertIs(apply(raw, meta), raw)

    def test_keep_native_launch_if_incompatible_with_track(self):
        raw, meta = example()
        raw["launch"]["mph"] = 65
        self.assertIs(apply(raw, meta), raw)
