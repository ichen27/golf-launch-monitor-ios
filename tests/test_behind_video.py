import json
import math
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from vision.behind_video import fit, predict


def sample(key, value, strike, day="2000-01-01"):
    x = None if value is None else [value] + [0.0] * 7
    return {"id": key, "day": day, "features": x, "strike": strike}


def lines(rows):
    return [json.dumps(row) for row in rows]


class BehindVideoTests(unittest.TestCase):
    def setUp(self):
        self.rows = [
            sample("a", 2, False),
            sample("b", 4, True),
            sample("c", None, False),
        ]

    def test_training_only_standardization_regularization_and_clipping(self):
        model, counts = fit(lines(self.rows))
        self.assertEqual(counts, {"fitted": 2, "unavailable": 1, "total": 3})
        self.assertEqual(set(model), {"version", "mean", "scale", "weights", "bias"})
        self.assertEqual(model["version"], 1)
        self.assertEqual(model["mean"], [3.0] + [0.0] * 7)
        self.assertEqual(model["scale"], [1.0] + [0.05] * 7)
        self.assertEqual(model["weights"][1:], [0.0] * 7)
        self.assertAlmostEqual(model["bias"], 0.0)
        weight = model["weights"][0]
        self.assertGreater(weight, 0)
        self.assertAlmostEqual(3 * weight, 2 / (1 + math.exp(weight)))
        for sign in [-1, 1]:
            score = predict(model, [3 + sign * 1000] + [0] * 7)
            self.assertAlmostEqual(score, 1 / (1 + math.exp(-sign * 3 * weight)))
        self.assertEqual(fit(lines(self.rows[:2]))[0], model)

    def test_unverified_rendered_input_is_retired(self):
        rows = [sample(str(i), 1, i == 0, "rendered") for i in range(4)]
        with self.assertRaisesRegex(ValueError, "Deprecated"):
            fit(lines(rows))

    def test_unpenalized_bias(self):
        rows = [sample(str(i), 1, i == 0) for i in range(4)]
        model, _ = fit(lines(rows))
        self.assertAlmostEqual(model["bias"], math.log(1 / 3))
        self.assertAlmostEqual(predict(model, [1] * 8), 0.25)

    def test_invalid_or_mixed_rows_never_enter_fit(self):
        for change in [
            {"id": "a"},
            {"id": " "},
            {"id": 3},
            {"day": "rendered"},
            {"day": "2000-01-02"},
            {"day": "2000-02-31"},
            {"strike": 1},
            {"split": "train"},
            {"features": [1.0] * 7},
            {"features": ["2"] * 8},
            {"features": [False] * 8},
            {"features": [math.nan] * 8},
            {"features": [math.inf] * 8},
        ]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                fit(lines([*self.rows[:2], self.rows[2] | change]))
        for bad in [
            [],
            lines(self.rows[1:]),
            lines(self.rows) + ["{}"],
            lines(self.rows)
            + ['{"id":"a","id":"d","day":"2000-01-01","features":null,"strike":true}'],
        ]:
            with self.assertRaises(ValueError):
                fit(bad)

    def test_cli_exports_only_coefficients_and_never_replaces_files(self):
        with tempfile.TemporaryDirectory() as scratch:
            source = Path(scratch, "train.jsonl")
            output = Path(scratch, "BehindVideo.json")
            command = [
                sys.executable,
                "-m",
                "vision.behind_video",
                str(source),
                str(output),
            ]
            source.write_text("\n".join(lines(self.rows)))
            run = subprocess.run(command, capture_output=True, check=True, text=True)
            model, counts = fit(lines(self.rows))
            self.assertEqual(json.loads(run.stdout), counts)
            self.assertEqual(json.loads(output.read_text()), model)
            output.write_text("keep me")
            self.assertNotEqual(
                subprocess.run(command, capture_output=True).returncode, 0
            )
            self.assertEqual(output.read_text(), "keep me")

    def test_staging_checks_both_heads_and_excludes_private_metadata(self):
        from iOS.Tools.stage_behind_video import stage

        head, _ = fit(lines(self.rows))
        with tempfile.TemporaryDirectory() as scratch:
            source = Path(scratch, "export.json")
            folder = Path(scratch, "Portrait")
            folder.mkdir()
            staged = folder / "BehindVideo.json"
            for bad in [
                {"crop": head},
                {"crop": head, "fusion": head | {"weights": [1]}},
                {"crop": head, "fusion": head | {"bias": math.inf}},
                {"crop": head | {"version": 2}, "fusion": head},
                {"crop": head | {"scale": [0] * 8}, "fusion": head},
                {"crop": head, "fusion": head, "training": ["private"]},
            ]:
                source.write_text(json.dumps(bad))
                with self.assertRaises(ValueError):
                    stage(source, folder)
                self.assertFalse(staged.exists())
            source.write_text(json.dumps({"crop": head, "fusion": head}))
            stage(source, folder)
            self.assertEqual(staged.read_bytes(), source.read_bytes())
