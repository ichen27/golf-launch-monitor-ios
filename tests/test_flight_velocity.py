import copy
import json
import unittest

import numpy as np

from vision.flight_velocity import fit, predict


class VelocityTests(unittest.TestCase):
    def setUp(self):
        self.sensor = dict(
            focal=740, rest=[0, -0.9, 3], up=[0, 1, 0], forward=[0, 0, 1]
        )
        self.native = dict(
            result="tentative",
            count=5,
            impact=0,
            rms=0.45,
            velocity=[35, 2, 9],
            points=[[i / 240, 0, 0, 0] for i in range(1, 6)],
        )
        self.row = self.sensor, self.native, [35.25, 1.9, 9.2]

    def test_gate_and_portable_weights(self):
        missing = dict(result="noFit")
        with self.assertRaisesRegex(ValueError, "20 native"):
            fit([self.row] * 19 + [({}, missing, None)])
        model = json.loads(json.dumps(fit([self.row] * 20), allow_nan=False))
        self.assertIsNone(predict(model, {}, missing))
        before = copy.deepcopy(self.native)
        np.testing.assert_allclose(
            predict(model, self.sensor, self.native), self.row[2]
        )
        self.assertEqual(before, self.native)

    def test_learns_from_velocity_and_ignores_context(self):
        fast = dict(self.native, velocity=[49, 2, 9], result="resolved")
        model = fit([self.row, (self.sensor, fast, [48.6, 2, 9])] * 15)
        slow_prediction = predict(model, self.sensor, self.native)
        fast_prediction = predict(model, self.sensor, fast)
        self.assertGreater(slow_prediction[0], 35)
        self.assertLess(fast_prediction[0], 49)
        extra = dict(id="elsewhere", view="other", seed=58, light=1, truth=[20, 5, 7])
        np.testing.assert_array_equal(
            fast_prediction,
            predict(model, dict(self.sensor, **extra), dict(fast, **extra)),
        )

    def test_cap_and_bad_inputs(self):
        model = fit([self.row] * 20)
        model["bias"] = [1e5, 1e5, -1e5]
        for speed in [4, 50]:
            out = dict(self.native, velocity=[speed, 0, 0])
            change = predict(model, self.sensor, out) - out["velocity"]
            self.assertAlmostEqual(np.linalg.norm(change), min(1.25, speed * 0.05))
        with self.assertRaises(ValueError):
            predict(model, self.sensor, dict(self.native, rms=float("nan")))
        with self.assertRaises(ValueError):
            fit([(self.sensor, self.native, [0, 1, np.inf])] * 20)
        with self.assertRaises(ValueError):
            predict(dict(model, version="other"), self.sensor, self.native)
