import importlib.util
import unittest

import numpy as np

from flight import RADIUS
from vision.scene import FPS, Camera, Swing
from vision.track import corrected, measure

CAM = Camera(np.array([-2.5, 0.0, 0.85]), np.array([0.0, 0.0, 0.38]), 900.0)
SHOT = [135, 11, 3, 2600, 5]


class GeometryTests(unittest.TestCase):
    def test_contact_and_miss(self):
        for shot in (SHOT, [99, 20, -3, 4700, -9], [66, 33, 6, 6500, 14]):
            hit = Swing(shot)
            pos, _, face, basis, _ = hit.pose(0)
            np.testing.assert_allclose(pos - face, basis[:, 0] * RADIUS, atol=1e-9)
            np.testing.assert_allclose(hit.pose(-0.01)[0], pos)
            self.assertGreater(hit.pose(0.01)[0][0], 0.1)
            miss = Swing(shot, miss=True)
            self.assertGreater(np.linalg.norm(miss.pose(0)[2] - pos), 0.1)
            np.testing.assert_allclose(miss.pose(0.01)[0], pos)

    def test_pinhole_projection(self):
        x, y, d = CAM.project(CAM.aim)
        np.testing.assert_allclose([x, y], [479.5, 269.5])
        self.assertGreater(d, 0)
        self.assertLess(CAM.project([1.0, 0.0, 0.38])[2], d)

    def test_abstention(self):
        still = CAM.project([0, 0, RADIUS])
        self.assertIsNone(measure(CAM, [[(*still, 1)]] * 30)[1])
        self.assertIsNone(measure(CAM, [[]] * 30)[1])
        self.assertIsNone(corrected([], None, {}))

    def test_late_track_and_impact_bound(self):
        swing = Swing([52, 17, -2.5, 1800, 1])
        det = [
            [(*CAM.project(swing.pose((i - 6.5) / FPS)[0]), 0.99)]
            if i < 6 or i >= 15
            else []
            for i in range(22)
        ]
        self.assertEqual(
            measure(CAM, det, True), measure(CAM, det, True, impact_lookback=5)
        )
        track, est = measure(CAM, det, True, impact_lookback=10)
        self.assertEqual(track[0][0], 15)
        self.assertAlmostEqual(est[3], 6.5, delta=0.25)
        self.assertAlmostEqual(est[0], 52, delta=3)
        with self.assertRaises(ValueError):
            measure(CAM, det, True, impact_lookback=0)

    def test_fitted_impact_time(self):
        swing = Swing(SHOT)
        det = [
            [(*CAM.project(swing.pose((i - 9.4) / FPS)[0]), 0.99)] for i in range(20)
        ]
        det[9] = []
        det[13] = []
        path, launch = measure(CAM, det)
        self.assertGreaterEqual(len(path), 8)
        self.assertLess(abs(launch[3] - 9.4), 0.1)
        self.assertLess(abs(launch[0] - SHOT[0]), 5)


@unittest.skipUnless(
    all(importlib.util.find_spec(k) for k in ("torch", "cv2", "moderngl")),
    "Optional vision stack",
)
class PixelTests(unittest.TestCase):
    def test_no_candidate_on_blank_frame(self):
        from vision.detect import BallNet, detect

        self.assertEqual(detect(BallNet(), [np.zeros((540, 960, 3), np.uint8)]), [[]])

    def test_rgb_projection_and_occlusion(self):
        from vision.scene import Renderer

        r = Renderer()
        s = Swing(SHOT)
        image, mask = r.frame(CAM, s, -0.025, False, 21.0)
        self.assertEqual(image.shape, (540, 960, 3))
        y, x = np.where(mask > 127)
        cx, cy, d = CAM.project(s.origin)
        np.testing.assert_allclose([x.mean(), y.mean()], [cx, cy], atol=0.35)
        self.assertAlmostEqual(len(y) / (np.pi * (d / 2) ** 2), 1, delta=0.05)
        _, occluded = r.frame(CAM, s, 0, False, 21.0)
        self.assertLess(occluded.sum(), mask.sum() * 0.92)
