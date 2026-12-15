import unittest

import numpy as np

from spin_transfer import Hybrid, MotionSpin, geometry, simulated, summary


class SpinTransferTests(unittest.TestCase):
    def test_centered_contacts_and_exceptional_strikes(self):
        x, y, kinds = simulated(870, 74101)
        rpm, axis, _ = geometry(x)
        centered = ~np.isin(kinds, ["thin", "shank"])
        np.testing.assert_allclose(rpm[centered], y[centered, 0], atol=1e-6)
        np.testing.assert_allclose(axis, y[:, 1], atol=1e-6)
        self.assertGreater(np.mean(abs(rpm[~centered] - y[~centered, 0])), 100)
        model = Hybrid().fit(x, y)
        test, _, _ = simulated(435, 74151)
        answer = model.predict(test)
        self.assertEqual(answer.shape, (435, 2))
        self.assertTrue(np.isfinite(answer).all())
        self.assertTrue((answer[:, 0] >= 0).all())

    def test_frame_invariance(self):
        x, _, _ = simulated(435, 74101)
        rotated = x.copy()
        rotated[:, [2, 5]] += 8
        for a, b in zip(geometry(x)[:2], geometry(rotated)[:2]):
            np.testing.assert_allclose(a, b, atol=1e-6)

    def test_strict_limits_and_wrap(self):
        y = np.array([[3000, 179.9], [5000, 0], [4500, -2]])
        pred = np.array([[3040, -179.9], [4900, 0.5], [4500, -1]])
        result = summary(pred, y)
        self.assertEqual(result["both"], 1)
        np.testing.assert_allclose(result["mae"], [140 / 3, 1.7 / 3])
        with self.assertRaises(ValueError):
            summary(pred[:1], y)
        with self.assertRaises(ValueError):
            geometry(np.zeros((3, 8)))
        with self.assertRaises(ValueError):
            geometry(np.ones((5, 7)))

    def test_motion_uses_only_six_measurements(self):
        train, y, _ = simulated(435, 74101)
        test, truth, _ = simulated(435, 74151)
        model = MotionSpin().fit(train[:, :6], y)
        p = model.predict(test[:, :6])
        self.assertEqual(summary(p, truth)["n"], 435)
        self.assertTrue((p[:, 0] >= 0).all())
        with self.assertRaises(ValueError):
            model.predict(test)
        with self.assertRaises(ValueError):
            model.predict(np.zeros((1, 6)))
