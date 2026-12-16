import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision.dual_data import setup
from vision.portrait_score import panel, read_native
from vision.portrait_training import camera_noise, check_events


class PortraitTests(unittest.TestCase):
    def test_zone_offset_only_translates_the_portrait_camera(self):
        before = setup("portrait", np.random.default_rng(33), 0.002)
        after = setup("portrait", np.random.default_rng(33), 0.002, lateral=0.21)
        self.assertAlmostEqual(after.eye[1], -0.21)
        np.testing.assert_allclose(after.eye[[0, 2]], before.eye[[0, 2]])
        np.testing.assert_allclose(after.matrix, before.matrix)
        with self.assertRaisesRegex(ValueError, "portrait"):
            setup("horizontal", np.random.default_rng(33), 0.002, lateral=0.21)

    def test_camera_augmentation_preserves_correlated_errors_and_training_labels(self):
        x, y = np.zeros((8, 99)), np.zeros((8, 14))
        residuals = np.arange(8)[:, None] + np.arange(10)
        sim = np.ones((40, 13))
        adjusted = camera_noise(x, y, residuals, sim)
        self.assertEqual(adjusted.shape, (40, 10))
        self.assertTrue(
            all(any(np.array_equal(row - 1, r) for r in residuals) for row in adjusted)
        )
        np.testing.assert_equal(camera_noise(x, y, residuals, sim), adjusted)
        np.testing.assert_equal(sim, 1)

    def test_locked_training_partition(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "manifest.json").write_text(
                '{"train": {"count": 100000, "sha256": "bad"}}'
            )
            (root / "train.jsonl").write_text('{"split": "test"}')
            with self.assertRaisesRegex(ValueError, "lock"):
                list(check_events(root, "train"))

    def test_reports_all_attempts_and_axis_wrap(self):
        truth = {
            "ok": dict(miss=False, values=[0] * 11 + [179, 10, 1]),
            "skipped": dict(miss=False, values=[0] * 14),
            "whiff": dict(miss=True),
        }
        readings = {"ok": [0] * 11 + [-179, 12, 3], "skipped": None, "whiff": [1] * 14}
        result, good = panel(readings, truth)
        self.assertEqual(good, {"ok"})
        self.assertEqual(result["attempts"], 2)
        self.assertEqual(result["noReads"], 1)
        self.assertEqual(result["falseLaunches"], 1)
        self.assertEqual(result["mae"]["axis"], 2)
        self.assertEqual(result["mae"]["carry"], 2)
        self.assertEqual(
            panel({"skipped": None}, {"skipped": truth["skipped"]})[0]["mae"], {}
        )

    def test_replay_fails_on_missing_or_repeated_id(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "pred.jsonl"
            row = json.dumps(dict(id="x", values=None)) + "\n"
            for text in [row, row * 2]:
                path.write_text(text)
                with self.assertRaises(ValueError):
                    read_native(path, {"x": None, "y": None}, {})
