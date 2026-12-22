"""Private export contract using toy values, never device weights."""

import csv
import json
import tempfile
import unittest
from pathlib import Path

from evaluate import INPUTS
from flight import OUTPUTS
from vision.ios_spin import export
from vision.spin_source import RECEIPT, SOURCE, verify_spin


class SpinSourceTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.shots = self.root / "range.csv"
        self.model = self.root / "SpinModels.json"
        self.receipt = self.root / RECEIPT

    def records(self, last_speed=140):
        with self.shots.open("w", newline="") as f:
            w = csv.writer(f)
            w.writerow(
                ["shot_key", "activity_date_et", "activity", "reduced_accuracy"]
                + ["normalized_" + k for k in INPUTS + OUTPUTS]
            )
            for i, (speed, day, warning) in enumerate(
                [(80, 1, ""), (92, 2, ""), (170, 2, "SpinRate"), (last_speed, 3, "")]
            ):
                w.writerow(
                    [
                        i,
                        f"2026-01-0{day}",
                        "Virtual range",
                        warning,
                        speed,
                        15,
                        1,
                        3500,
                        0,
                        *([1] * len(OUTPUTS)),
                    ]
                )

    def test_export_real_only_holds_last_date_and_excludes_flagged_rows(self):
        self.records()
        export(self.shots, self.model)
        p = verify_spin(self.model)
        self.assertEqual((p["version"], p["training_source"]), (2, SOURCE))
        self.assertNotIn("optical", p)
        self.assertEqual(p["upper"], [92, 15, 1])
        self.assertEqual(
            json.loads(self.receipt.read_text())["train_counts"],
            {"2026-01-01": 1, "2026-01-02": 1},
        )
        self.records(170)
        other = self.root / "other" / "SpinModels.json"
        export(self.shots, other)
        self.assertEqual(p, verify_spin(other))
        with self.assertRaisesRegex(ValueError, "fresh"):
            export(self.shots, self.model)

    def test_deprecated_mixed_and_unbound_models_rejected(self):
        self.records()
        export(self.shots, self.model)
        p = verify_spin(self.model)
        for extra in [
            dict(version=1),
            dict(optical={}),
            dict(curriculum="old"),
            dict(training_source="other"),
            dict(upper=[190, 20, 5]),
        ]:
            with self.subTest(extra=extra):
                self.model.write_text(json.dumps({**p, **extra}, separators=(",", ":")))
                with self.assertRaises(ValueError):
                    verify_spin(self.model)
        self.model.write_text(json.dumps(p, separators=(",", ":")))
        self.receipt.unlink()
        with self.assertRaises(ValueError):
            verify_spin(self.model)

    def test_invalid_tree_and_overlapping_dates_rejected(self):
        self.records()
        export(self.shots, self.model)
        p = verify_spin(self.model)
        receipt = json.loads(self.receipt.read_text())
        self.receipt.write_text(json.dumps({**receipt, "holdout": "2026-01-02"}))
        with self.assertRaises(ValueError):
            verify_spin(self.model)
        self.receipt.write_text(json.dumps(receipt))
        p["trees"][0][0]["feature"] = 0
        self.model.write_text(json.dumps(p))
        with self.assertRaisesRegex(ValueError, "invalid prior tree"):
            verify_spin(self.model)
