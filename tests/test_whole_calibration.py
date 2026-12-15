import unittest

import numpy as np

from vision.whole_calibration import geometry, timing, trial


class CalibrationTests(unittest.TestCase):
    def test_alignment_and_readout_recovery(self):
        for row in trial(8).values():
            self.assertEqual(row["accepted"], 8)
            self.assertLess(row["errors"]["headingDeg"]["mean"], 0.3)
            self.assertLess(row["errors"]["readoutUs"]["mean"], 5)
            self.assertLess(row["errors"]["positionMm"]["mean"], 20)

    def test_bad_or_shared_target(self):
        # Independently generated with a known level camera at [-2,0,1].
        def mark(x, y):
            return [x, y, 499.5 + 500 * y / (2 + x), 399.5 + 500 / (2 + x)]

        a = [mark(x, y) for x in (-0.5, 0, 0.5) for y in (-0.3, 0.3)]
        b = [mark(-0.45, 0), mark(0.45, 0)]
        result = geometry([1000, 800], 500, a, b)
        np.testing.assert_allclose(result["eyeMeters"], [-2, 0, 1], atol=1e-6)
        with self.assertRaises(ValueError):
            geometry([1000, 800], 500, a, [a[0], a[2]])
        b[-1][2] += 12
        with self.assertRaises(ValueError):
            geometry([1000, 800], 500, a, b)

    def test_require_known_light_and_consistency(self):
        t = np.arange(96) / 240

        def profiles(scan):
            return 120 + 45 * np.sin(
                2 * np.pi * 317 * (t[:, None] + np.arange(160) / 160 * scan)
            )

        for tau in [0, 0.0029, -0.0029]:
            r = timing(t, profiles(tau), 317, 240, True)
            self.assertAlmostEqual(r["scanSeconds"], tau)
            self.assertEqual(r["scanAxis"], "-x")
        for hz, data in [
            (317, np.zeros((96, 160))),
            (240, profiles(0.0025)),
            (317, profiles(0.008)),
            (317, profiles(np.where(t[:, None] < 0.2, 0.001, 0.003))),
        ]:
            with self.assertRaises(ValueError):
                timing(t, data, hz, 240, False)
