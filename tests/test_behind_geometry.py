import unittest
from copy import deepcopy

import numpy as np

from flight import INITIAL, RADIUS, launch, step
from vision.behind_geometry import apply


def example(tee=0.035, scan=0.003):
    """Project a short, curved 240 fps burst with a rolling upright sensor."""
    eye = np.array([-2.5, -0.48, 0.9])
    matrix = np.array([[0, 1, 0], [0, 0, 1], [1, 0, 0]])
    focal = 677
    offset = np.array([76, 575])
    meta = dict(
        mode="portrait",
        focal=focal,
        offset=offset.tolist(),
        scan=scan,
        eye=eye.tolist(),
        matrix=matrix.tolist(),
    )
    velocity, axis, surface = launch([90, 17, -4, 5200, -12])
    track = []
    for frame in range(6, 12):
        time = (frame - 5.5) / 240
        dt = time
        for _ in range(5):
            delta, _ = step(np.zeros((3, 1)), velocity, 0, dt, axis, surface, INITIAL)
            x, y, z = matrix @ ([0, 0, RADIUS + tee] + delta[:, 0] - eye)
            u, v = [269.5 + focal * x / z, 479.5 - focal * y / z] - offset
            dt = time - scan * (u + offset[0] - 269.5) / 540
        track.append([frame, float(u), float(v), float(2 * RADIUS * focal / z), 0.95])
    values = [89, 17.3, -3.9, 73, 23, 2, -1, -3, 7, 2, 5200, -12]
    station = [0.0] * 128
    station[:12] = values
    station[15], station[36], station[37] = 5.6, 1000 * tee, -0.48
    return dict(values=values, station=station, track=track), meta


class BehindGeometryTests(unittest.TestCase):
    def test_signed_launch_and_timing(self):
        for tee, scan in ((0.035, 0.003), (0, 0), (0.102, 0.003)):
            raw, meta = example(tee, scan)
            initial = deepcopy(raw)
            candidate = apply(raw, meta)
            self.assertEqual(raw, initial)
            self.assertEqual(candidate["values"][3:], initial["values"][3:])
            self.assertEqual(candidate["station"], initial["station"])
            self.assertEqual(candidate["track"], initial["track"])
            speed, loft, direction = candidate["values"][:3]
            self.assertAlmostEqual(speed, 90, delta=0.1)
            self.assertAlmostEqual(loft, 17, delta=0.05)
            self.assertAlmostEqual(direction, -4, delta=0.03)

    def test_low_confidence_outlier(self):
        raw, meta = example()
        raw["track"][2][1] += 2
        raw["track"][2][4] = 0.2
        updated = apply(raw, meta)
        self.assertAlmostEqual(updated["values"][0], 90, delta=0.25)

    def test_unsupported_and_no_read_are_unchanged(self):
        raw, meta = example()
        for change in (
            dict(mode="horizontal"),
            dict(foam=True),
            dict(k1=0.2),
            dict(scan=-0.1),
            dict(focal=0),
            dict(matrix=np.zeros((3, 3))),
        ):
            self.assertIs(apply(raw, dict(meta, **change)), raw)
        for change in (
            dict(values=None),
            dict(station=[]),
            dict(track=raw["track"][:3]),
            dict(track=list(reversed(raw["track"]))),
        ):
            other = dict(raw, **change)
            self.assertIs(apply(other, meta), other)
        for index in (38, 39):
            other = deepcopy(raw)
            other["station"][index] = 1
            self.assertIs(apply(other, meta), other)

    def test_discards_inconsistent_tracks_and_extreme_changes(self):
        raw, meta = example()
        raw["values"][0] = 55
        self.assertIs(apply(raw, meta), raw)
        raw, meta = example()
        raw["track"][1][2] += 20
        self.assertIs(apply(raw, meta), raw)
