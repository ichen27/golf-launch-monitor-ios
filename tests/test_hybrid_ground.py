"""Synthetic contact invariants and fit checks. No private launch records."""

import json
import unittest

import numpy as np

from vision.hybrid import ground


def examples():
    return np.array(
        [
            [150, 12, 0, 2700, 2, 235, 4, 85, 6, 32],
            [100, 22, 3, 5400, -10, 130, 10, 69, 5, 41],
            [80, 34, -2, 8800, 0, 78, -2, 56, 4, 53],
            [70, 8, 0, 500, 20, 48, 0, 5, 1, 12],
        ],
        float,
    )


class GroundTest(unittest.TestCase):
    def test_arc_lab_planar_fairway_reference(self):
        # Arc Lab 36376b4 packages/physics/ground.js, rebound([u, 0, -d],
        # [0, rim / radius, 0]). Includes reverse exit and residual slip.
        src = np.array([[24, 17, -9], [4, 27, -12], [44, 3, -7]], float)
        want = np.array(
            [
                [9.649952696310311, 5.403973509933775, 9.649952696310315],
                [-0.3157063930544597, 7.160220994475138, -0.315706393054459],
                [38.81137614678899, 1.3211009174311925, -2.5330275229357784],
            ]
        )
        got = ground._rebound(*src.T, *ground._PRIOR[:2])
        np.testing.assert_allclose(np.column_stack(got), want, atol=1e-12, rtol=0)
        self.assertLess(ground._rollout(src, ground._PRIOR)[1], 0)

    def test_contact_impulses_share_linear_and_angular_budget(self):
        rng = np.random.default_rng(431)
        u, down, rim, damping, mu = rng.uniform(
            [-50, 0, -35, 0.001, 0.15], [50, 50, 35, 0.18, 0.95], (1024, 5)
        ).T
        v, up, wheel = ground._rebound(u, down, rim, damping, mu)
        # Energy per mass times two for a uniform sphere.
        before = u**2 + down**2 + 0.4 * rim**2
        after = v**2 + up**2 + 0.4 * wheel**2
        self.assertTrue(np.all(after <= before + 1e-11))
        retention = 1 / (1 + damping * down)
        impulse = v - u * retention
        np.testing.assert_allclose(
            impulse, -0.4 * (wheel - rim * retention), atol=1e-12
        )
        self.assertTrue(np.all(abs(impulse) <= mu * (up + down) + 1e-12))
        self.assertTrue(np.all((v - wheel) * (u - rim) >= -1e-11))

    def test_analytic_roll_and_skid_to_rest(self):
        # Zero vertical speed. First row rolls immediately, second skids.
        state = np.array([[10, 0, 10], [14, 0, 0], [0, 0, 0]], float)
        rolling = np.log1p(0.025 * 100 / 1.55) / 0.05
        # 4 m/s change over a skid at constant deceleration mu*g.
        skid = 12 * 4 / (0.36 * 9.80665)
        distances = ground._rollout(state, ground._PRIOR)
        np.testing.assert_allclose(distances * 0.9144, [rolling, rolling + skid, 0])

    def test_training_round_trip_and_target_isolation(self):
        x = examples()
        dates = np.arange(len(x)).astype(str)
        base = ground.fit("fairway", x, None, dates)
        control = ground.predict(base, x)
        y = 0.7 * control
        for name in ground.NAMES[1:]:
            with self.subTest(model=name):
                state = ground.fit(name, x, y, dates)
                p = ground.predict(state, x)
                self.assertEqual(p.shape, (4, 1))
                self.assertLess(np.mean(abs(p - y)), np.mean(abs(control - y)))
                varied = x.copy()
                varied[:, 5:8] += 100  # carry and apex must not enter the fit.
                restored = json.loads(json.dumps(state, allow_nan=False))
                np.testing.assert_allclose(p, ground.predict(restored, varied))

    def test_conditioned_roll_sensitivity(self):
        name = "conditioned_roll"
        x = examples()
        _, landing = ground._landing(x)
        features = ground._features(name, landing, x)
        w = np.linspace(-0.1, 0.1, 44)
        jac = ground._jacobian(name, landing, features, w)
        step = np.linspace(0.1, 1, len(w)) * 1e-7
        initial = ground._model(name, landing, features, w)
        shifted = ground._model(name, landing, features, w + step)
        np.testing.assert_allclose(jac @ step, shifted - initial, rtol=1e-4, atol=1e-10)

    def test_invalid_input_isolated(self):
        x = examples()
        state = ground.fit("fairway", x, None, None)
        expected = ground.predict(state, x[:1])
        x[1, 0], x[2, 8], x[3, 9] = np.nan, 0, -30
        p = ground.predict(state, x)
        np.testing.assert_allclose(p[:1], expected)
        self.assertTrue(np.isnan(p[1:]).all())
        with self.assertRaises(ValueError):
            ground.predict(state, np.zeros((1, 12)))
        with self.assertRaises(ValueError):
            ground.fit("global_l2", x, np.zeros((3, 1)), None)
        with self.assertRaises(ValueError):
            ground.fit("global_robust", x, np.full((4, 1), np.nan), None)
        with self.assertRaises(ValueError):
            ground.predict(dict(state, weights=[np.nan] * 4), x)
