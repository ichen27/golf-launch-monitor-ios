import unittest
from importlib.util import find_spec

import numpy as np

from vision.club_template import FEATURES, _features, _match, estimate


class ClubTemplateTests(unittest.TestCase):
    def test_center_and_change_use_different_sign_conventions(self):
        rows = [[t, -7 + t, 3 - t, 10 + 0.5 * t, 0.8] for t in (-9, -5, 0, 4, 8)]
        rows.append([10, 57, -41, 20, 0.1])
        values = _features(rows)
        np.testing.assert_allclose(values[:6], [7, 3, 10, 1, -1, 0.5])
        np.testing.assert_allclose(values[-3:], [12, -12, 6])
        self.assertEqual(len(values), len(FEATURES))

    def test_missing_side_stays_missing(self):
        rows = [[t, 1, 0, 0, 0.6] for t in (-6, -2, 3)]
        values = _features(rows)
        self.assertTrue(np.isfinite(values[:9]).all())
        self.assertTrue(np.isnan(values[9:]).all())
        self.assertTrue(np.isnan(_features(rows[:2])).all())

    @unittest.skipUnless(find_spec("cv2"), "requires vision dependencies")
    def test_shifted_iron_lip_in_rectified_plane(self):
        y, x = np.mgrid[-75:76, -125:126]
        bg = np.full(x.shape, 134, np.uint8)
        for degrees in (-25, 0, 12):
            t = np.radians(degrees)
            u = (x - 18) * np.cos(t) + (y + 10) * np.sin(t)
            v = (y + 10) * np.cos(t) - (x - 18) * np.sin(t)
            im = bg.copy()
            im[(abs(u) < 34) & (v >= -17) & (v < -10)] = 220
            im[(abs(u) < 35) & (v >= -10) & (v < 14)] = 65
            dx, dy, angle, score = _match(im, bg, False)
            self.assertAlmostEqual(dx, 18, delta=5)
            self.assertAlmostEqual(dy, -10, delta=3)
            self.assertAlmostEqual(angle, degrees, delta=2)
            self.assertGreater(score, 0.5)

    @unittest.skipUnless(find_spec("cv2"), "requires vision dependencies")
    def test_static_crop_and_invalid_inputs(self):
        p = np.radians(20)
        up = np.array([0, np.cos(p), -np.sin(p)])
        forward = np.array([0, np.sin(p), np.cos(p)])
        cfg = dict(
            focal=700,
            rotation=[forward, np.cross(up, forward), up],
            height_above_tee=0.9,
            readout=0.002,
            club_mph=80,
            ball=[479.5, 269.5],
        )
        times = np.arange(-3, 4) / 240
        frames = np.full((7, 440, 480), 160, np.uint8)
        for wood in (True, False):
            result = estimate(frames, times, dict(cfg, wood=wood), (720, 320))
            self.assertTrue(np.isnan(result).all())
        with self.assertRaises(ValueError):
            estimate(frames, times, cfg)
        with self.assertRaises(ValueError):
            estimate(frames, times[::-1], cfg, (720, 320))
