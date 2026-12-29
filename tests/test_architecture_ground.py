"""Synthetic experiments for the learned ground contact architectures."""

import json
import unittest
from unittest.mock import patch

import numpy as np

from tests.test_hybrid_ground import examples
from vision.architecture import ground as models
from vision.hybrid import ground


def flights():
    return np.column_stack([examples(), [34, 29, 25, 22]])


class ArchitectureGroundTest(unittest.TestCase):
    def test_train_replay_and_reflection(self):
        x = flights()
        y = 0.75 * ground.predict({"name": "fairway", "weights": [0.0] * 4}, x)
        for name in models.NAMES:
            with self.subTest(name=name):
                state = models.fit(name, x, y, np.arange(len(x)), 11)
                restored = json.loads(json.dumps(state, allow_nan=False))
                pred = models.predict(restored, x)
                self.assertEqual(pred.shape, y.shape)
                self.assertLess(np.mean(abs(pred - y)), np.mean(abs(y)) / 3)
                other = x.copy()
                other[:, [2, 4, 6]] *= -1
                other[:, 5:8] += 10
                np.testing.assert_allclose(pred, models.predict(state, other))
                # Neither batch composition nor an unsupported row changes a prediction.
                other[0, 10] = np.nan
                value = models.predict(state, other)
                self.assertTrue(np.isnan(value[0, 0]))
                np.testing.assert_allclose(value[1:], pred[1:])
                np.testing.assert_allclose(models.predict(state, x[:1]), pred[:1])
                if name in models.DETERMINISTIC:
                    self.assertEqual(
                        state, models.fit(name, x, y, np.arange(len(x)) + 1, 47)
                    )

    def test_parameter_jacobian(self):
        x = flights()
        rng = np.random.default_rng(25)
        for name in models.NAMES:
            with self.subTest(name=name):
                _, landing, z = models._read(name, x)
                f = models._basis(name, z, models._centers(z))
                shape = models._initial(name, f.shape[1], 11).shape
                weights = rng.normal(0, 0.12, shape)
                step = rng.normal(0, 1e-7, shape)
                jac = models._model(name, landing, f, weights, jac=True)
                base = models._model(name, landing, f, weights)
                moved = models._model(name, landing, f, weights + step)
                np.testing.assert_allclose(
                    jac @ step, moved - base, atol=1e-10, rtol=2e-4
                )

    def test_shared_contact_bounds_and_prior(self):
        # Large network logits can approach the engineering bounds but must
        # never bypass the shared bounce, skid or roll computation.
        x = flights()
        _, landing, _ = models._read("turf_mlp", x)
        logits = np.array([[-1e5, 1e5, -1e5, 1e5]] * len(landing))
        with patch.object(ground, "_rollout", wraps=ground._rollout) as shared:
            models._response(landing, logits)
            params = shared.call_args.args[1].T
            self.assertTrue(np.all((params >= ground._LOW) & (params <= ground._HIGH)))
        prior = ground.predict({"name": "fairway", "weights": [0.0] * 4}, x)
        for name in models.NAMES:
            _, _, z = models._read(name, x)
            f = models._basis(name, z, models._centers(z))
            w = models._initial(name, f.shape[1], 11)
            np.testing.assert_allclose(models._model(name, landing, f, w), prior[:, 0])

    def test_continuous_axis_feature_preserves_the_physical_input(self):
        x = flights()
        y = ground.predict({"name": "fairway", "weights": [0.0] * 4}, x)
        state = ground.fit("conditioned_turf_soft", x, y * 0.7, None)
        np.testing.assert_array_equal(
            models.smooth_control(state, x), ground.predict(state, x)
        )
        test = np.repeat(x[:1], 3, axis=0)
        test[:, 3] = [0, 1e-6, 50]
        test[:, 4] = 85
        copy = test.copy()
        _, landing = ground._landing(test)
        with patch.object(ground, "_model", wraps=ground._model) as actual:
            a, b, _ = models.smooth_control(state, test)
            np.testing.assert_allclose(a, b, atol=1e-5, rtol=0)
            np.testing.assert_array_equal(actual.call_args.args[1], landing)
        np.testing.assert_array_equal(test, copy)
        for name in models.NAMES:
            _, _, z = models._read(name, test)
            np.testing.assert_allclose(z[0], z[1], atol=1e-8)

    def test_invalid_inputs_and_states(self):
        x = flights()
        y = np.ones((len(x), 1))
        with self.assertRaises(ValueError):
            models.fit("turf_mlp", x[:, :10], y, None, 11)
        with self.assertRaises(ValueError):
            models.fit("turf_mlp", x, y[:, 0], None, 11)
        with self.assertRaises(ValueError):
            models.fit("unknown", x, y, None, 11)
        bad = {"name": "turf_kernel", "weights": [], "centers": [[1.0]]}
        with self.assertRaises(ValueError):
            models.predict(bad, x)
        with self.assertRaises(ValueError):
            models.predict(dict(bad, name="turf_experts"), x)
