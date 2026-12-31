"""Synthetic checks of the shape, training and deployment of contact heads."""

import json
import unittest

import numpy as np

from vision.architecture import impact
from vision.hybrid import impact as law


def _sample(index):
    return {
        "hand": "Right",
        "club": "Driver" if index % 2 else "7Iron",
        "delivery": {
            "club_mph": 65 + index,
            "attack_deg": index % 5 - 3,
            "path_deg": index % 9 - 4,
            "face_deg": index % 7 - 2,
            "loft_deg": 22 - index % 8,
            "toe_mm": (index % 8 - 3) * 5,
            "high_mm": (index % 9 - 3) * 2,
        },
    }


class ImpactArchitectureTests(unittest.TestCase):
    def setUp(self):
        self.x = [_sample(i) for i in range(24)]
        self.y = law.predict({"name": "unfit"}, self.x)
        self.y[:, 0] *= 0.94
        self.y[:, 3] *= 0.85
        self.days = np.repeat(["A", "B", "C"], 8)

    def test_reverse_mode_matches_directional_derivative(self):
        rng = np.random.default_rng(91)
        x = rng.normal(size=(7, 6))
        tangent = rng.normal(size=(7, 5))
        for name in ("impulse_mlp", "impulse_resnet", "impulse_experts"):
            dims = (
                [(6, 4), (6, 20), (6, 5)]
                if name == "impulse_experts"
                else [(6, 8), (9, 8), (9, 5)]
            )
            weights = [rng.normal(size=d) * 0.2 for d in dims]
            _, back = impact._forward(name, weights, x)
            for i, gradient in enumerate(back(tangent)):
                vec = rng.normal(size=dims[i])

                def step(scale):
                    moved = weights.copy()
                    moved[i] = weights[i] + scale * vec
                    y, _ = impact._forward(name, moved, x)
                    return np.sum(y * tangent)

                actual = (step(1e-6) - step(-1e-6)) / 2e-6
                self.assertAlmostEqual(actual, np.sum(gradient * vec), places=7)

    def test_fit_mask_and_json_inference(self):
        y = self.y.copy()
        y[:6, 3] = np.nan
        masked = y.copy()
        masked[:6, 4] = 170
        for name in impact.NAMES:
            with self.subTest(name=name):
                state = impact.fit(name, self.x, y, self.days, 11)
                second = impact.fit(name, self.x, masked, self.days, 11)
                self.assertEqual(state, second)
                model = json.loads(json.dumps(state, allow_nan=False))
                unsupported = [self.x[0] | {"hand": h} for h in [None, "Left"]]
                no_data = [self.x[0] | {"delivery": {}}]
                clean = impact.predict(model, self.x)
                altered = [
                    r | {"launch": {"axis_deg": -180}, "date": "hidden"} for r in self.x
                ]
                mixed = impact.predict(model, altered + unsupported + no_data)
                self.assertEqual(clean.shape, self.y.shape)
                self.assertTrue(np.isfinite(clean).all())
                np.testing.assert_allclose(clean, mixed[:-3], atol=1e-10)
                self.assertTrue(np.isnan(mixed[-3:]).all())
                self.assertEqual(impact.predict(model, []).shape, (0, 5))
                # Learned correction should reduce a known systematic error.
                self.assertLess(np.mean(abs(clean[:, 0] - self.y[:, 0])), 2.0)

    def test_forest_replay_matches_library(self):
        from sklearn.ensemble import ExtraTreesRegressor

        rng = np.random.default_rng(4)
        x = rng.normal(size=(48, 6))
        y = rng.normal(size=(48, 5))
        test = rng.normal(size=(12, 6))
        heads = impact._forest(x, y, 29)
        expected = np.column_stack(
            [
                ExtraTreesRegressor(
                    n_estimators=40,
                    min_samples_leaf=4,
                    max_features=0.8,
                    max_depth=8,
                    random_state=29,
                    n_jobs=1,
                )
                .fit(x, t)
                .predict(test)
                for t in [y[:, :3], y[:, 3:]]
            ]
        )
        np.testing.assert_allclose(impact._apply_forest(heads, test), expected)
        heads[0][0][2] = heads[0][0][3] = [0] * len(heads[0][0][0])
        with self.assertRaises(ValueError):
            impact._apply_forest(heads, test)

    def test_multiscale_seed_independence_and_maximum_knots(self):
        x = [_sample(i) for i in range(24)]
        for k in range(24):
            x[k]["delivery"]["toe_mm"] = k + 27
        s = impact.fit("impulse_multiscale", x, self.y, self.days, 11)
        self.assertEqual(s, impact.fit("impulse_multiscale", x, self.y, self.days, 47))
        self.assertTrue(np.isfinite(impact.predict(s, x)).all())
        from unittest.mock import patch

        with patch.object(impact, "_KNOTS", 10):
            tiny = impact.fit("impulse_multiscale", x, self.y, self.days, 11)
            self.assertEqual([len(h[0]) for h in tiny["weights"]], [10, 10, 10])
            self.assertTrue(np.isfinite(impact.predict(tiny, x)).all())

    def test_reject_incomplete_training(self):
        for name in impact.NAMES:
            with self.assertRaises(ValueError):
                impact.fit(name, self.x, np.full_like(self.y, np.nan), self.days, 11)
            with self.assertRaises(ValueError):
                impact.fit(name, self.x, self.y, self.days[1:], 11)


if __name__ == "__main__":
    unittest.main()
