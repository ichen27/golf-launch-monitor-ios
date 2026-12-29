"""Physical invariants and training boundaries for normalized air responses."""

import json
import unittest

import numpy as np

import flight
from vision.hybrid import air


class HybridAirTests(unittest.TestCase):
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
        # Synthetic perturbed public profile, never device evidence.
        cls.y = flight.simulate(cls.x, [0.17, 0.32, 0.07, 1.9, 4])
        cls.y[::3, 2:] = np.nan
        cls.states = {
            name: air.fit(name, cls.x, cls.y, np.zeros(len(cls.x)))
            for name in air.NAMES
        }

    def test_control_matches_flight_and_unsupported_stays_missing(self):
        x = np.vstack((self.x, [96, -1, 0, 3600, 0], [100, 15, 0, np.nan, 0]))
        out = air.predict(self.states["physics"], x)
        np.testing.assert_allclose(out[:-2], flight.simulate(self.x))
        self.assertTrue(np.isnan(out[-2:]).all())
        np.testing.assert_array_equal(flight.valid_launch(x), np.isfinite(out).all(1))

    def test_speed_is_optional_and_matches_vacuum_solution(self):
        # Level ground, no drag or lift. Speed at contact equals initial speed.
        x = self.x[:3]

        def vacuum(speed, ratio):
            return 0, 0

        a = flight.simulate(x, vacuum, include_speed=True)
        b = flight.simulate(x, vacuum, include_forward=True, include_speed=True)
        self.assertEqual(a.shape, (3, 6))
        self.assertEqual(b.shape, (3, 7))
        np.testing.assert_allclose(a, b[:, [0, 1, 2, 3, 4, 6]])
        np.testing.assert_allclose(a[:, -1], x[:, 0] * 0.44704, atol=1e-9)
        self.assertTrue(
            np.all(flight.simulate(x, include_speed=True)[:, -1] < a[:, -1])
        )

    def test_json_roundtrip_and_learning(self):
        def miss(state):
            replay = json.loads(json.dumps(state, allow_nan=False))
            pred = air.predict(replay, self.x)
            self.assertTrue(np.isfinite(pred).all())
            return np.mean(np.abs(pred[:, :2] - self.y[:, :2]))

        reference = miss(self.states["physics"])
        for name in air.NAMES[1:]:
            with self.subTest(model=name):
                self.assertLess(miss(self.states[name]), reference)

    def test_symmetry_and_zero_spin(self):
        x = [
            [110, 15, -8, 3100, -24],
            [110, 15, 8, 3100, 24],
            [120, 15, 0, 0, 0],
            [120, 15, 0, 0, 84],
        ]
        for state in self.states.values():
            left, right, flat, tilted = air.predict(state, x)
            np.testing.assert_allclose(flat, tilted, atol=1e-10)
            np.testing.assert_allclose(left, right * [1, -1, 1, 1, 1], atol=1e-10)
            self.assertAlmostEqual(flat[1], 0)

    def test_bounded_dynamic_modifiers_and_dissipation(self):
        spin = np.linspace(0, 0.6, 11)
        speed = np.linspace(10, 85, 11)
        p = self.states["rbf_dynamic"]["profile"]
        coeff = air._dynamic(p, np.full((4, len(speed)), 1e4))
        cd, cl = coeff(speed, spin)
        base_drag, base_lift = air._forces(p)(speed, spin)
        self.assertTrue(np.all(cd > 0))
        self.assertTrue(np.all(cl >= 0))
        self.assertEqual(cl[0], 0)
        self.assertTrue(np.all(cd <= np.exp(0.06) * base_drag))
        self.assertTrue(np.all(cl <= np.exp(0.06) * base_lift))
        v, axis, rim = flight.launch(self.x[: len(speed)])
        acc = flight.acceleration(v, 0, axis, rim, coeff)
        acc[2] += 9.80665
        self.assertTrue(np.all(np.sum(v * acc, axis=0) < 0))

    def test_invalid_models_and_empty_training(self):
        with self.assertRaises(ValueError):
            air.predict(dict(name="global", profile=[-1] * 7), self.x)
        with self.assertRaises(ValueError):
            air.fit("unknown", self.x, self.y, [])
        with self.assertRaises(ValueError):
            air.fit("global", self.x, np.full_like(self.y, np.nan), [])
