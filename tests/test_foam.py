import unittest

import numpy as np

from flight import RADIUS
from vision.foam import features, impact, pairs
from vision.impact import collide


class FoamTests(unittest.TestCase):
    def test_regulation_agrees_with_independent_collision(self):
        v = np.array([46.0, 1.5, 0.25])
        n = np.array([0.96, 0, 0.28])
        expected = collide(v, n, 0.203, 0.76, 0.18)
        velocity, omega = impact(
            v[None],
            n[None],
            np.array([0.203]),
            np.array([0.04593]),
            RADIUS,
            np.array([0.76]),
            np.array([0.18]),
            np.ones(1),
        )
        np.testing.assert_allclose(velocity[0], expected[0])
        np.testing.assert_allclose(omega[0], expected[1])

    def test_extended_deliveries_cover_low_and_wide_shots(self):
        foam, regulation, *_ = pairs(4000, 905, extended=True)
        self.assertTrue(np.isfinite(regulation).all())
        self.assertGreater(np.count_nonzero((foam[:, 1] < 5) & (foam[:, 1] > 0)), 30)
        self.assertGreater(np.count_nonzero(foam[:, 2] < -16), 50)
        self.assertGreater(np.count_nonzero(foam[:, 2] > 16), 50)
        self.assertTrue(np.all(regulation[:, 1] > 0))

    def test_rebound_changes_only_foam(self):
        a, goal, g, mm, m = pairs(100, 159)
        b, other, *_ = pairs(100, 159, 0.15)
        np.testing.assert_array_equal(goal, other)
        self.assertTrue(np.all(b[:, 0] > a[:, 0]))
        self.assertTrue(np.all((3 <= g) & (g <= 14)))
        self.assertTrue(np.all((40 <= mm) & (mm <= 45)))
        self.assertEqual(set(m), {0, 1, 2, 3})

    def test_spin_unavailable_has_no_privileged_inputs(self):
        obs, _, g, mm, m = pairs(100, 515)
        mask = np.zeros(100, dtype=bool)
        x = features(obs, g, mm, m, mask)
        self.assertEqual(x.shape, (100, 12))
        obs[:, 3:] += 300
        np.testing.assert_array_equal(x, features(obs, g, mm, m, mask))
        np.testing.assert_array_equal(x[:, 9:], 0)
        self.assertFalse(np.array_equal(x, features(obs, g, mm, m, ~mask)))
