import importlib.util
import unittest

import numpy as np

from vision.scene import FPS, Camera, Swing
from vision.track import measure


class PlacementTests(unittest.TestCase):
    def test_diagonal_and_side_motion_with_false_highlight(self):
        s = Swing([142, 13, 5, 2300, -7], detailed=True)
        for angle in (0, 30, 60, 90):
            a = np.deg2rad(angle)
            c = Camera(
                np.array([-2.5 * np.cos(a), 2.5 * np.sin(a), 0.3]),
                np.array([0.72 * np.sin(a), 0, 0.4]),
                865.0,
                k1=-0.05,
                readout=0.0025,
            )
            x, y, d = c.project(s.origin)
            detections = []
            for i in range(15):
                t = (i - 6.25) / FPS
                now = t
                for _ in range(6):
                    point = c.project(s.pose(now)[0])
                    now = t + c.readout * ((point[1] + 0.5) / c.height - 0.5)
                detections.append([(*point, 0.99)] if point[0] < 960 else [])
            detections[5] = [(x - 63, y - 52, d, 0.98)]
            track, estimate = measure(c, detections, wide=True)
            self.assertIsNotNone(estimate)
            self.assertGreaterEqual(track[0][0], 7)
            self.assertLess(abs(estimate[0] - s.shot[0]), 3.0)
            np.testing.assert_allclose(estimate[1:3], s.shot[1:3], atol=1.5)
            self.assertAlmostEqual(estimate[3], 6.25, delta=0.05)

    def test_static_clutter_does_not_launch(self):
        c = Camera(np.array([0.0, 2.5, 0.1]), np.array([0.72, 0, 0.33]), 865.0)
        rest = c.project([0, 0, 0.025])
        items = [(*rest, 0.98), (rest[0] + 121, rest[1] - 20, 13, 0.97)]
        self.assertIsNone(measure(c, [items] * 20, wide=True)[1])


@unittest.skipUnless(
    all(importlib.util.find_spec(k) for k in ("torch", "cv2", "moderngl")),
    "Optional vision stack",
)
class PlacementPixelTests(unittest.TestCase):
    def test_rolling_distorted_camera_centers(self):
        from vision.placement import camera, observation
        from vision.scene import Renderer

        r = Renderer(detailed=True)
        for shot in [
            [136, 11, 3, 2400, 0],
            [95, 18, -4, 4000, 7],
            [65, 34, 2, 6500, 11],
        ]:
            s = Swing(shot, detailed=True)
            for h, a in [(5, 0), (30, 45), (90, 90)]:
                c = camera(h, a, np.random.default_rng(18))
                for t in (-0.028, 0.012):
                    rgb, m = r.frame(
                        c, s, t, a == 45, 902003, exposure=0.0004, samples=5
                    )
                    x, y, _, _ = observation(c, s, t)
                    yy, xx = np.indices(m.shape)
                    self.assertGreater(m.sum(), 1000)
                    np.testing.assert_allclose(
                        [np.average(xx, weights=m), np.average(yy, weights=m)],
                        [x, y],
                        atol=0.55,
                    )
                    self.assertEqual(rgb.shape, (540, 960, 3))

    def test_reject_unpaired_grid(self):
        from vision.compare import aggregate

        row = dict(
            cm=5,
            angle=0,
            miss=False,
            inside=True,
            actual=[110, 12, 3, 5],
            seed=1,
            estimate=None,
            error=None,
            base=None,
            scaled=None,
            visible=4,
            correct=0,
        )
        with self.assertRaisesRegex(ValueError, "Unmatched"):
            aggregate([row, dict(row, angle=30, seed=2)])
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            aggregate([row, row])
        stats = aggregate([row, dict(row, angle=30)])
        self.assertEqual(stats[0]["all"]["within_all"], 0)
