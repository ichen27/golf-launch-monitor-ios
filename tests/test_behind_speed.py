import unittest
from copy import deepcopy

import numpy as np

from flight import RADIUS
from vision.behind_speed import apply


def example():
    # Off-station 90 mph flight with a weaker detection in the middle.
    eye = np.array([-2.5, -0.2, 0.9])
    matrix = np.array([[0, 1, 0], [0, 0, 1], [1, 0, 0]])
    focal, offset = 677, np.array([76, 575])
    meta = dict(
        mode="portrait",
        focal=focal,
        offset=offset.tolist(),
        eye=eye.tolist(),
        matrix=matrix.tolist(),
        scan=0.0,
        tee=0.0,
    )
    v = 90 * 0.44704
    a = np.radians(17.0)
    velocity = v * np.array([np.cos(a), 0.0, np.sin(a)])
    track = []
    for frame in range(6, 12):
        t = (frame - 5.5) / 240
        xyz = np.array([0.0, 0.0, RADIUS - 4.903325 * t * t]) + velocity * t * (
            1 - 0.003 * v * t
        )
        x, y, z = matrix @ (xyz - eye)
        u, w = [269.5 + focal * x / z, 479.5 - focal * y / z] - offset
        track.append([frame, float(u), float(w), float(2 * RADIUS * focal / z), 0.95])
    track[2][2] += 1.0
    track[2][4] = 0.2
    station = [0.0] * 128
    station[38] = 1
    return dict(
        track=track,
        values=[85, 17.0, 0.0, 75.0, 24.0, 1.0, 2.0, -4.0, 1.0, 5.0, 5000.0, 3.0],
        station=station,
    ), meta


class BehindSpeedTests(unittest.TestCase):
    def test_only_speed_is_updated(self):
        raw, meta = example()
        initial = deepcopy(raw)
        updated = apply(raw, meta)
        # The weak point biases the unweighted fit down to about 85 mph.
        self.assertAlmostEqual(updated["values"][0], 90, delta=0.25)
        self.assertEqual(updated["values"][1:], initial["values"][1:])
        self.assertEqual(raw, initial)
        self.assertEqual(updated["track"], raw["track"])
        self.assertEqual(updated["station"], raw["station"])

    def test_interior_size_and_spin_cannot_move_depth(self):
        raw, meta = example()
        updated = apply(raw, meta)
        altered = deepcopy(raw)
        altered["values"][10:] = [11000, 12]
        for point in altered["track"]:
            point[3] *= 0.5
        self.assertEqual(apply(altered, meta)["values"][0], updated["values"][0])

    def test_inconsistent_impact_phase_preserves_native_estimate(self):
        raw, meta = example()
        for point in raw["track"]:
            point[0] += 3
        self.assertIs(apply(raw, meta), raw)

    def test_preserves_absent_and_unsupported_inputs(self):
        raw, meta = example()
        for change in (
            dict(mode="horizontal"),
            dict(foam=True),
            dict(eye=[-2.5, -0.48, 0.9]),
        ):
            self.assertIs(apply(raw, dict(meta, **change)), raw)
        for change in (
            dict(values=None),
            dict(track=raw["track"][:3]),
            dict(station=None),
            dict(station=[0.0] * 128),
        ):
            other = dict(raw, **change)
            self.assertIs(apply(other, meta), other)
        legacy = dict(raw, station=None, inferred=True)
        self.assertEqual(apply(legacy, meta)["values"], apply(raw, meta)["values"])
