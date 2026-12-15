"""Public fixtures for the delivery and spin consistency checks."""

import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision.delivery_calibration import (
    candidates,
    coefficient,
    coupling,
    denoise,
    forward,
    inferred_orientation,
    plane,
    read_hybrid,
    study,
    transverse,
)


def fixture():
    x = np.tile([100.0, 20.0, 0.0, 80.0, -3.0, 0.0, 26.0, 0.0, 0.0, 0.0], (12, 1))
    x[:, 0] += np.arange(len(x))
    x[:, 8] = np.arange(len(x)) - 6
    y = np.c_[480 * transverse(x), -0.2 * x[:, 8]]
    return x, y


class Delivery(unittest.TestCase):
    def test_face_normal_and_signed_motion_plane(self):
        x, y = fixture()
        np.testing.assert_allclose(transverse(x), x[:, 0] * np.sin(np.deg2rad(6)))
        self.assertAlmostEqual(coefficient(x, y), 480)
        np.testing.assert_allclose(plane(x), plane(x, face=True), atol=1e-9)
        x[1, 5], x[2, 5] = -4, 4
        self.assertGreater(plane(x)[1], 0)
        self.assertAlmostEqual(plane(x)[1], -plane(x)[2])
        x[3, 4:6] = x[3, 1:3]
        self.assertTrue(np.isnan(plane(x)[3]))

    def test_inverse_is_circular_and_rejects_unphysical_input(self):
        x, y = fixture()
        observed = x.copy()
        observed[:, 6:8] = np.nan
        implied = inferred_orientation(observed, y[:, 0], 480)
        np.testing.assert_allclose(implied, x, atol=1e-9)
        np.testing.assert_allclose(480 * transverse(implied), y[:, 0])
        y[:3, 0] = [np.nan, -1, 1e6]
        observed[3, 4:6] = observed[3, 1:3]
        result = inferred_orientation(observed, y[:, 0], 480)
        self.assertTrue(np.isnan(result[:4, 6:8]).all())

    def test_filter_and_no_reads(self):
        x, y = fixture()
        obs = x.copy()
        obs[:, 6] += 2
        obs[0, 6] = np.nan
        obs[1, 0] = np.nan
        out, predictions = candidates(x, y, obs)
        np.testing.assert_array_equal(out[:, :3], obs[:, :3])
        np.testing.assert_array_equal(out[:, 8:], obs[:, 8:])
        self.assertEqual(out[2, 6], 26)
        self.assertTrue(np.isnan(out[0, 6]))
        self.assertTrue(np.isnan(predictions["filtered"][0, 0]))
        self.assertTrue(np.isfinite(predictions["raw"][0, 1]))
        for guess in predictions.values():
            self.assertTrue(np.isnan(guess[1]).all())
        with self.assertRaises(ValueError):
            denoise(x, obs, np.zeros(10))

    def test_coupling_uses_common_rows_only(self):
        x, y = fixture()
        obs = x.copy()
        x[0, 6] = np.nan
        obs[1, 7] = np.nan
        x[2, 4] = np.nan
        obs[2, 0] += 5
        report, rows = coupling(obs, x, y, 480)
        self.assertEqual(report["rate_pairs"], 10)
        self.assertEqual(report["axis_pairs"], 10)
        self.assertEqual(report["reference_rate_mae"], 0)
        self.assertGreater(report["phone_rate_mae"], 0)
        self.assertAlmostEqual(report["phone_rate_mae"], report["phone_speed_only_mae"])
        self.assertAlmostEqual(report["phone_angle_only_mae"], 0)
        self.assertAlmostEqual(report["separation_mae"], 0)
        self.assertGreater(report["median_degrees_per_100_rpm"], 0)
        self.assertTrue(np.isnan(rows[:2]).all())
        self.assertTrue(np.isfinite(rows[2:]).all())

    def test_forward_uses_only_prior_dates(self):
        x, y = fixture()
        dates = np.tile(["2026-04-01", "2026-02-01", "2026-03-01"], 4)
        y[dates == "2026-04-01", 0] *= 10
        report = forward(dates, x, y)["measured"]
        folds = report["dates"]
        self.assertEqual(folds["2026-03-01"]["train"], 4)
        self.assertEqual(folds["2026-04-01"]["train"], 8)
        self.assertAlmostEqual(folds["2026-03-01"]["spin"]["raw"]["mae"][0], 0)
        self.assertGreater(folds["2026-04-01"]["spin"]["raw"]["mae"][0], 1000)
        self.assertEqual(report["pooled"]["raw"]["total"], 8)

    def test_session_labels_and_backward_pose_never_feed_spin(self):
        x, y = fixture()
        day = np.repeat(["2026-01-01", "2026-01-02"], 6)
        data = dict(phone=x, replay=y, reference=x, truth=y)
        _, original = study(day, x, y, data)
        data.update(reference=x + 2, truth=y + 10, replay=y + 50)
        result, changed = study(day, x, y, data)
        json.dumps(result, allow_nan=False)
        for key in ["raw", "filtered", "forest", "constant", "filtered_inputs"]:
            np.testing.assert_array_equal(original[key], changed[key])
        self.assertFalse(
            np.array_equal(original["implied_inputs"], changed["implied_inputs"])
        )
        np.testing.assert_array_equal(changed["split"][:, 1], original["raw"][:, 1])
        np.testing.assert_array_equal(changed["split"][:, 0], data["replay"][:, 0])

    def test_archive_rejects_wrong_order_or_replay(self):
        _, y = fixture()
        ids = np.arange(len(y))
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "archive.npz"
            np.savez(path, id=ids, hybrid=y, replay=y + 1)
            np.testing.assert_array_equal(read_hybrid(path, ids, y + 1), y)
            with self.assertRaises(ValueError):
                read_hybrid(path, ids[::-1], y + 1)
            with self.assertRaises(ValueError):
                read_hybrid(path, ids, y)
