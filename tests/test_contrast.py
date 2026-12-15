import unittest
from importlib.util import find_spec

import numpy as np

from vision.burst_spin import BurstSpin, tilt
from vision.contrast import BurstCamera, candidates, estimate, link
from vision.contrast_benchmark import combine
from vision.scene import Camera


class ContrastTest(unittest.TestCase):
    def test_calibrated_burst_with_gaps_and_inverted_contrast(self):
        cam = Camera(
            eye=np.array([-2.0, -0.6, 0.9]),
            aim=np.array([0.5, 0, 0.42]),
            focal=705.0,
            readout=0.004,
        )
        calibration = BurstCamera(cam.focal, cam.matrix.T, 0.9, cam.readout)
        at_rest = np.array([0.0, 0.0, 0.021335])
        origin = cam.project(at_rest)[:2]
        times = np.delete(np.arange(15) / 240, [4, 9])
        frames = []
        # Independent constant-acceleration path. Solve the row exposure time
        # for each projected center, while keeping the frame times untouched.
        for t in times:
            dt = t
            for _ in range(6):
                a = max(dt - 0.002, 0)
                pt = cam.project(
                    at_rest
                    + np.array([43.0, 2.0, 14.0]) * a
                    + np.array([-5.0, 0.0, -2.0]) * a * a
                )
                dt = t + cam.readout * ((pt[1] + 0.5) / 540 - 0.5)
            p = [
                *pt[:2],
                10,
                13,
                90 if t < 0.028 else -90,
                190 if t < 0.028 else 48,
                23,
            ]
            frames.append([p, [*origin, 10, 10, 70, 170, 23]])
        path = link(frames, times, origin)
        self.assertGreaterEqual(len(path), 9)
        self.assertLess(path[-1, 5], 0)
        result = estimate(calibration, origin, path, times)
        self.assertIsNotNone(result)
        np.testing.assert_allclose(result[:3], [101.26, 18.02, 2.66], atol=1)
        self.assertAlmostEqual(result[3], 0.002, delta=0.0003)
        uncal = estimate(
            BurstCamera(cam.focal, cam.matrix.T, 0.9, 0), origin, path, times
        )
        self.assertGreater(abs(uncal[0] - 101.26), 3.0)

    def test_no_synthetic_read(self):
        self.assertFalse(len(link([[]] * 9, np.arange(9) / 240, [100, 100])))
        with self.assertRaises(ValueError):
            link([[], []], [1.0, 1.0], [100, 100])
        with self.assertRaises(ValueError):
            BurstCamera(500.0, np.eye(3), 0.9, 1.0)
        self.assertIsNone(estimate(None, None, [], None))

    @unittest.skipUnless(find_spec("cv2"), "optional image dependencies")
    def test_both_contrast_signs(self):
        for scale in [1, 2]:
            b = np.full((90 * scale, 90 * scale, 3), 140, np.uint8)
            a = b.copy()
            y, x = np.indices(a.shape[:2])
            for i, color in [(25, 235), (65, 30)]:
                a[(x - i * scale) ** 2 + (y - 30 * scale) ** 2 < (6 * scale) ** 2] = (
                    color
                )
            p = candidates(a, b, scale=scale)
            self.assertTrue(any(v[4] < 0 and abs(v[0] - 65) < 1 for v in p))
            self.assertTrue(any(v[4] > 0 and abs(v[0] - 25) < 1 for v in p))

    def test_fallback_preserves_reads_and_foam(self):
        estimates = {str(j): [85.0, 9.0, -3.0] for j in range(3)}
        detail = {k: {"grams": 4 if k == "1" else 45.93} for k in estimates}
        baseline = {
            "inputs_sha256": "a",
            "predictions": {"0": [90.0, 11.0, 0.0], "1": None, "2": None},
        }
        proposed = {"inputs_sha256": "a", "predictions": estimates}
        out = combine(proposed, baseline, detail)
        self.assertEqual(
            out["predictions"],
            {"0": [90.0, 11.0, 0.0], "1": None, "2": [85.0, 9.0, -3.0]},
        )
        self.assertIsNone(baseline["predictions"]["2"])
        with self.assertRaises(ValueError):
            combine(proposed, {**baseline, "inputs_sha256": "b"}, detail)


class BurstSpinTest(unittest.TestCase):
    def test_asof_delivery(self):
        rng = np.random.default_rng(142)
        x = rng.uniform([60, 10, -5, 60, -5, -5], [105, 30, 5, 85, 5, 5], size=(64, 6))
        y = rng.uniform([1500, -30], [6500, 30], size=(64, 2))
        model = BurstSpin().fit(x[:, :3], y, x, y)
        delivery = x[:10, 3:].copy()
        delivery[5] = np.nan
        p = model.predict(x[:10, :3], delivery)
        self.assertTrue(np.isfinite(p).all())
        self.assertTrue(np.all(p[:, 0] >= 0))
        np.testing.assert_allclose(p[:6], model.predict(x[:6, :3], delivery[:6]))
        mirrored = x[:10, :3] * [1, 1, -1]
        q = model.predict(mirrored, delivery * [1, 1, -1])
        np.testing.assert_allclose(p[:, 1], -q[:, 1], atol=1e-9)
        np.testing.assert_allclose(tilt(x[:, :3], x[:, 1], x[:, 2]), 0)


@unittest.skipUnless(find_spec("cv2"), "optional video dependencies")
class ReplayTest(unittest.TestCase):
    def test_reject_mismatched_and_low_rate_recordings(self):
        from vision.burst_replay import replay

        for t in (np.arange(110) / 120, np.arange(50) / 240, np.zeros(110)):
            with self.assertRaises(ValueError):
                replay(None, t, None, None, None, 90)
        with self.assertRaises(ValueError):
            replay(
                None,
                np.arange(110) / 240,
                None,
                None,
                None,
                90,
                crop=(200, 0, 180, 180),
            )
