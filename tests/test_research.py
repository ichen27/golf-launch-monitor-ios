import csv
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from camera import _train_archived as train
from camera import predict, project, sample
from evaluate import INPUTS, estimate_spin, read_records
from flight import INITIAL, OUTPUTS, simulate

SHOT = [125, 15, 0, 3200, 8]


class SimulationTests(unittest.TestCase):
    def test_matches_vacuum_solution(self):
        with patch("flight.FORCE_SCALE", 0):
            result = simulate(SHOT)[0]
        v = 125 * 0.44704
        self.assertAlmostEqual(
            result[0], v * v * np.sin(np.deg2rad(30)) / 9.80665 / 0.9144, places=6
        )
        self.assertAlmostEqual(
            result[3], 2 * v * np.sin(np.deg2rad(15)) / 9.80665, places=6
        )
        self.assertAlmostEqual(result[4], 15, places=6)

    def test_symmetry_and_batch(self):
        results = simulate([SHOT, SHOT[:4] + [-8], SHOT[:4] + [0]])
        self.assertGreater(results[0, 1], 0)
        np.testing.assert_allclose(results[0], results[1] * [1, -1, 1, 1, 1])
        self.assertEqual(results[2, 1], 0)
        np.testing.assert_allclose(results[:1], simulate(SHOT))

    def test_trace_and_convergence(self):
        path = []
        a = simulate(SHOT, dt=1 / 240, trajectory=path)
        b = simulate(SHOT, dt=0.05)
        self.assertLess(abs(a - b).max(), 0.05)
        self.assertEqual(path[-1][3], 0)
        self.assertAlmostEqual(path[-1][0], a[0, 3])
        self.assertAlmostEqual(np.hypot(*path[-1][1:3]) / 0.9144, a[0, 0])
        self.assertTrue(np.all(np.diff(np.array(path)[:, 0]) > 0))

    def test_low_launch(self):
        a = simulate([25, 0.1, 0, 0, 0])[0]
        self.assertTrue(0 < a[3] < 0.01)
        self.assertGreater(a[0], 0)

    def test_invalid(self):
        for shot in [
            [1, 2, 3],
            [120, 0, 0, 100, 0],
            [np.nan, 10, 0, 0, 0],
            [100, 5, 0, -5, 2],
        ]:
            with self.assertRaises(ValueError):
                simulate(shot)

    def test_track_learning_and_saved_weights(self):
        rng = np.random.default_rng(71)
        x = sample(np.array([SHOT]), rng, 500)
        tracks, valid = project(x, INITIAL, rng, 7)
        self.assertTrue(valid.all())
        self.assertTrue(np.all(np.diff(tracks[:, :, 2], axis=1) < 0))
        model = train(tracks[:400], x[:400, :3])
        with tempfile.TemporaryDirectory() as tmp:
            file = Path(tmp) / "demo.npz"
            np.savez(file, **model)
            with np.load(file, allow_pickle=False) as loaded:
                out = predict(loaded, tracks[400:])
                self.assertLess(np.mean(abs(out - x[400:, :3])), 1)
                with self.assertRaises(ValueError):
                    predict(loaded, tracks[:1, :6])

    def test_spin_predictions_do_not_use_target_spin(self):
        inputs = np.tile(SHOT, (20, 1))
        a = estimate_spin(inputs, inputs[:1])
        np.testing.assert_allclose(
            a, estimate_spin(inputs, np.array([[125, 15, 0, 0, 0]]))
        )
        np.testing.assert_allclose(a, inputs[:1])

    def test_screening_and_duplicate_detection(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "data.csv"
            with path.open("w") as f:
                writer = csv.writer(f)
                writer.writerow(
                    ["activity", "shot_key", "activity_date_et", "reduced_accuracy"]
                    + ["normalized_" + k for k in INPUTS + OUTPUTS]
                )
                for i in range(5):
                    writer.writerow(
                        [
                            "Virtual range" if i != 4 else "Course play",
                            i,
                            f"2026-01-0{i + 1}",
                            "" if i != 3 else '["SpinRate"]',
                            *SHOT,
                            180,
                            5,
                            50,
                            5,
                            32,
                        ]
                    )
            self.assertEqual(len(read_records(path)[0]), 3)
            with path.open("a") as f:
                f.write("Virtual range,1,2026-01-01,\n")
            with self.assertRaises(ValueError):
                read_records(path)
