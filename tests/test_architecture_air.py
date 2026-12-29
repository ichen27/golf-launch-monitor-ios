"""Synthetic aerodynamic checks. These do not assess outdoor performance."""

import json
import unittest

import numpy as np

import flight
from vision.architecture import air


class ArchitectureAirTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.x = np.array(
            [
                [speed, up, 2, rpm, tilt]
                for speed in (70, 115, 150)
                for up, rpm in ((11, 1800), (18, 3900), (32, 6800))
                for tilt in (-32, 8, 21)
            ],
            float,
        )
        cls.y = flight.simulate(cls.x, [0.17, 0.32, 0.07, 1.9, 4])
        cls.y[::3, 2:] = np.nan
        cls.models = {
            name: air.fit(name, cls.x, cls.y, np.arange(len(cls.x)), 11)
            for name in air.NAMES
        }

    def test_variable_projection_gradient(self):
        # Re-solve the ridge coefficients on both sides of the perturbation.
        rng = np.random.default_rng(12)
        coords = air._coordinates(self.x)
        local = rng.normal(0, 40, (len(self.x), 5, 4))
        rhs = rng.normal(size=self.y.shape)
        theta = rng.normal(0, 0.2, (sum(z.shape[1] for z in coords), 6))
        direction = rng.normal(size=theta.shape)
        prior = theta / 2
        for name in ("neural_ode", "gated_ode"):
            with self.subTest(model=name):
                args = (name, coords, rhs, local, prior)
                _, grad = air._objective(theta, *args)
                delta = 1e-6 * direction
                lo = air._objective(theta - delta, *args)[0]
                hi = air._objective(theta + delta, *args)[0]
                np.testing.assert_allclose(
                    (hi - lo) / 2e-6, np.sum(grad * direction), rtol=2e-5, atol=1e-6
                )

    def test_replay_and_optional_speed(self):
        x = np.vstack([self.x[:3], [120, -1, 0, 3000, 0], [100, 10, 0, np.nan, 0]])
        for name, model in self.models.items():
            with self.subTest(model=name):
                restored = json.loads(json.dumps(model, allow_nan=False))
                out = air.predict(restored, x, include_speed=True)
                self.assertEqual(out.shape, (5, 6))
                self.assertTrue(np.isnan(out[3:]).all())
                self.assertTrue(np.isfinite(out[:3]).all())
                self.assertTrue(
                    np.all((out[:3, 5] > 0) & (out[:3, 5] < x[:3, 0] * 0.44704))
                )
                np.testing.assert_allclose(out[:3, :5], air.predict(model, self.x[:3]))
                self.assertTrue(np.isnan(air.predict(model, x[3:])).all())

    def test_seeds_and_date_independence(self):
        for name, model in self.models.items():
            with self.subTest(model=name):
                repeat = air.fit(name, self.x, self.y, None, 11)
                change = air.fit(name, self.x, self.y, None, 29)
                np.testing.assert_allclose(repeat["weights"], model["weights"])
                if name in air.DETERMINISTIC:
                    np.testing.assert_allclose(change["weights"], model["weights"])
                else:
                    self.assertFalse(np.allclose(model["hidden"], change["hidden"]))

    def test_mirror_and_zero_spin(self):
        x = [
            [110, 15, 8, 3100, 24],
            [110, 15, -8, 3100, -24],
            [120, 15, 0, 0, 0],
            [120, 15, 0, 0, 84],
        ]
        for model in self.models.values():
            right, left, flat, tilted = air.predict(model, x)
            np.testing.assert_allclose(left, right * [1, -1, 1, 1, 1], atol=1e-10)
            np.testing.assert_allclose(flat, tilted, atol=1e-10)
            self.assertAlmostEqual(flat[1], 0)

    def test_spin_axis_vanishes_continuously(self):
        x = [[170, 22, 0, 0, 0], [170, 22, 0, 1e-6, 80]]
        for model in self.models.values():
            flat, tilted = air.predict(model, x)
            np.testing.assert_allclose(flat, tilted, atol=1e-5, rtol=0)

    def test_invalid_input(self):
        with self.assertRaises(ValueError):
            air.fit("unknown", self.x, self.y, None, 11)
        with self.assertRaises(ValueError):
            air.fit("neural_ode", self.x, np.full_like(self.y, np.nan), None, 11)
        with self.assertRaises(ValueError):
            air.predict(dict(name="spline_dynamic", profile=[-1] * 7), self.x)
