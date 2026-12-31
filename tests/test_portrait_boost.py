"""Check trail-arm boosting without private weights, frames or event files."""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np
from sklearn.ensemble import HistGradientBoostingRegressor

from vision.dual_model import apply, load, save, sha
from vision.portrait_boost import PARAMETERS, boosted, pack, shuffle_clubs
from vision.portrait_boost import _fit_archived as fit
from vision.portrait_export import HEADS, _forest


class PortraitBoostTests(unittest.TestCase):
    def test_scalar_and_axis_predictions_round_trip(self):
        rng = np.random.default_rng(17)
        x = rng.normal(size=(320, 19)).astype(np.float32)
        angle = np.arctan2(x[:, 1], x[:, 0])
        targets = [3000 + x[:, 0] * 800, np.sin(angle), np.cos(angle)]
        models = [
            HistGradientBoostingRegressor(max_iter=8, random_state=82).fit(
                x[:240], y[:240]
            )
            for y in targets
        ]
        for selected in (models[:1], models[1:]):
            forest = pack(selected)
            _forest(*forest, 19, len(selected) == 2)
            expected = np.column_stack([m.predict(x[240:]) for m in selected])
            np.testing.assert_allclose(
                apply(forest, x[240:]), expected, atol=1e-9, rtol=0
            )

    def test_shuffling_preserves_club_tuples_and_pixels(self):
        x = np.arange(100 * 99, dtype=float).reshape(100, 99)
        before = x.copy()
        mixed = shuffle_clubs(x)
        np.testing.assert_equal(shuffle_clubs(x), mixed)
        np.testing.assert_equal(x, before)
        np.testing.assert_equal(mixed[:, :13], x[:, :13])
        np.testing.assert_equal(mixed[:, 16:], x[:, 16:])
        self.assertEqual((mixed[:, 13] != x[:, 13]).sum(), 20)
        self.assertCountEqual(map(tuple, mixed[:, 13:16]), map(tuple, x[:, 13:16]))

    def test_nonfinite_data_cannot_enter_native_model(self):
        with self.assertRaisesRegex(ValueError, "Non-finite"):
            boosted(np.full((60, 19), np.nan), np.ones(60), 105)

    @patch.dict(PARAMETERS, max_iter=2)
    def test_training_uses_only_train_rows_and_freezes_all_native_heads(self):
        rng = np.random.default_rng(17)
        x = rng.normal(size=(99, 99))
        y = rng.uniform(1, 20, size=(99, 14))
        y[:, 0] = x[:, 0] + 90
        sim = rng.uniform(1, 20, size=(320, 13))
        sim[:, 3] = 2 * sim[:, 12]  # Force a split on club loft in the fixture.
        before = sim.copy()
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            folder = root / "models"
            (folder / "ball").mkdir(parents=True)
            for file in ("precision.pt", "dense-15.pt"):
                (folder / "ball" / file).write_bytes(b"fixture")
            save(folder, {}, np.zeros(3), "portrait", {})
            (root / "train.jsonl").write_text("fixture")
            output = root / "boost"
            with (
                patch("vision.portrait_boost.examples", return_value=(x, y)) as rows,
                patch("vision.portrait_boost.simulation", return_value=sim),
            ):
                fit(root, root, output)
                rows.assert_called_once_with(root, "train")
            models, blend, _ = load(output, "portrait")
            self.assertEqual(set(models), set(HEADS))
            np.testing.assert_equal(blend, np.ones(3))
            binary = output / "PortraitSolver.bin"
            info = json.loads((output / "training.json").read_text())
            self.assertEqual(binary.read_bytes()[:8], b"DTPS0001")
            self.assertEqual(info["solverSha256"], sha(binary))
            self.assertEqual(info["camera"], 99)
            self.assertEqual(info["simulated"], len(sim))
            np.testing.assert_array_equal(sim, before)

            zone, blend, _ = load(output / "zone", "portrait")
            np.testing.assert_array_equal(blend, [0, 0, 1])
            self.assertEqual(set(zone), set(models))
            for key in ("target0", "target1", "target2", "contactRate", "contactAxis"):
                for a, b in zip(zone[key], models[key], strict=True):
                    np.testing.assert_array_equal(a, b)
            for i in range(3, 10):
                nodes, _ = zone[f"target{i}"]
                self.assertTrue(set(nodes[:, 0]) <= {-1, 0, 1, 2, 13})
            self.assertIn(13, zone["target3"][0][:, 0])
            zone_binary = output / "PortraitZone.bin"
            self.assertEqual(zone_binary.read_bytes()[:8], b"DTPS0001")
            self.assertEqual(info["zoneSha256"], sha(zone_binary))
            self.assertNotEqual(info["solverSha256"], info["zoneSha256"])
