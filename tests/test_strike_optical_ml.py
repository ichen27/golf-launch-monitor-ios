import json
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path

from vision.strike_optical_ml import eligible, good, inputs, load, scores


class OpticalConfidenceTests(unittest.TestCase):
    def setUp(self):
        # 17 diagnostics in the order emitted by StrikeRotation.features.
        self.obs = [
            3500,
            5,
            0,
            14,
            12,
            24,
            7,
            21,
            1.1,
            4,
            1,
            1.4,
            0.78,
            0.72,
            7,
            14400,
            0.25,
        ]
        self.row = {
            "split": "train",
            "tilt": 58,
            "shutter": 6000,
            "ref": {
                "panel": "core",
                "seed": 30_100_000,
                "spin_rpm": 3450,
                "axis_deg": 2,
                "marked": True,
            },
            "pred": {"optical_features": self.obs},
        }

    def test_model_has_no_label_inputs(self):
        before = inputs(self.obs)
        self.assertEqual(len(before), 13)
        self.assertAlmostEqual(before[1], 14 / 24)
        self.assertTrue(good(self.row))
        self.row["ref"].update(marked=False, spin_rpm=0)
        self.assertFalse(good(self.row))
        self.assertEqual(inputs(self.obs), before)
        report = scores([self.row, self.row], [True, False])
        self.assertEqual(report["unmarked_reads"], 1)
        self.assertEqual(report["large_error"], 1)
        self.assertEqual(report["no_read"], 1)

    def test_rejects_undersampled_or_ambiguous_candidate(self):
        self.assertTrue(eligible(self.obs))
        for index, value in [
            (0, 7100),
            (6, 3),
            (7, 10),
            (8, 0.4),
            (11, 0.9),
            (13, 0.88),
        ]:
            x = list(self.obs)
            x[index] = value
            self.assertFalse(eligible(x))
        self.obs[10] = 0
        self.assertTrue(eligible(self.obs))
        self.obs[9] = 3
        self.assertFalse(eligible(self.obs))

    def test_split_seed_and_duplicate_checks(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "observations.jsonl"
            line = json.dumps(self.row) + "\n"
            path.write_text(line)
            self.assertEqual(load(path, "train"), [self.row])
            with self.assertRaises(ValueError):
                load(path, "dev")
            path.write_text(2 * line)
            with self.assertRaises(ValueError):
                load(path, "train")
            self.row["ref"]["seed"] = 30_200_000
            path.write_text(json.dumps(self.row))
            with self.assertRaises(ValueError):
                load(path, "train")

    @unittest.skipUnless(find_spec("torch"), "Optional PyTorch trainer")
    def test_training_excludes_development(self):
        from vision.strike_optical_ml import _train_archived as train

        self.row["split"] = "dev"
        with self.assertRaisesRegex(ValueError, "training shots only"):
            train([self.row], 0)
