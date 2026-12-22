import importlib.util
import unittest

import numpy as np

from vision.launch_model import CAP, adjust, features
from vision.scene import Camera


class CorrectionTests(unittest.TestCase):
    def test_bounded_and_abstains(self):
        cam = Camera(
            np.array([-2.0, 1.0, 0.3]), np.array([0.3, 0.0, 0.4]), 850.0, readout=0.002
        )
        launch = [120, 15, -4, 5.2]
        track = [(i + 6, 300 + 40 * i, 400 - 15 * i, 16 - i) for i in range(7)]
        sample = features(cam, track, launch)
        self.assertEqual(sample.shape, (17,))
        self.assertIsNone(adjust({}, None, None))
        model = dict(
            center=sample,
            scale=np.ones_like(sample),
            w1=np.zeros((17, 16)),
            b1=np.zeros(16),
            w2=np.zeros((16, 3)),
            b2=np.array([100.0, -100.0, 100.0]),
        )
        result = adjust(model, sample, launch)
        np.testing.assert_allclose(np.abs(np.subtract(launch[:3], result[:3])), CAP)
        self.assertEqual(launch[3], result[3])
        low = [98.0, 0.2, 6.0, 5.0]
        self.assertEqual(adjust(model, sample, low), low)
        with self.assertRaises(ValueError):
            features(cam, track[::-1], launch)
        with self.assertRaises(ValueError):
            features(cam, track[:4], launch)


@unittest.skipUnless(
    all(importlib.util.find_spec(k) for k in ("torch", "cv2")), "Optional vision stack"
)
class LaunchStudyTests(unittest.TestCase):
    def test_reject_leakage_and_unpaired_views(self):
        from vision.launch_study import AUDIT, SEEDS, validate

        rows = [
            dict(
                seed=SEEDS["audit"],
                cm=h,
                angle=a,
                inside=True,
                target=[110, 17, 3],
                miss=False,
                empirical=False,
            )
            for h, a in AUDIT
        ]
        validate(rows, "audit")
        with self.assertRaises(ValueError):
            validate(rows, "residual")
        with self.assertRaises(ValueError):
            validate(rows[1:], "audit")
        with self.assertRaises(ValueError):
            validate(rows + rows[:1], "audit")
        rows[0]["target"] = [130, 14, 3]
        with self.assertRaises(ValueError):
            validate(rows, "audit")

    def test_learn_and_score_known_correction(self):
        from vision.launch_study import metrics
        from vision.models.experimental.launch_model import _fit_archived as fit

        x = np.zeros((64, 17))
        bias = np.array([4.0, -0.3, 0.15])
        model = fit(x, np.tile(bias, (64, 1)))
        rows = [
            dict(
                miss=False,
                nominal=([96.0, 16.0, 1.0, 5.0], x[0]),
                target=[100.0, 15.7, 1.15],
            )
        ]
        stats = metrics(rows, model, "nominal", bias)
        self.assertEqual(stats["geometry"]["passed"], 0)
        self.assertEqual(stats["corrected"]["passed"], 1)
        self.assertEqual(stats["constant"]["passed"], 1)

    def test_identical_coverage_and_miss_accounting(self):
        from vision.launch_study import metrics

        rows = [
            dict(miss=False, nominal=(None, None)),
            dict(miss=True, nominal=([95, 18, 1, 7], None)),
        ]
        stats = metrics(rows, {}, "nominal", np.zeros(3))
        self.assertEqual(stats["false_triggers"], 1)
        self.assertEqual(stats["read"], 0)
        self.assertEqual(stats["strikes"], 1)
        self.assertEqual(stats["geometry"], stats["corrected"])
