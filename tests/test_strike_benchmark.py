import unittest

from vision.strike_benchmark import _fit_archived as fit
from vision.strike_benchmark import scores


class StrikeEvaluationTests(unittest.TestCase):
    def test_training_does_not_accept_development_or_test_labels(self):
        for split in ("dev", "test"):
            with self.assertRaisesRegex(ValueError, "training strikes"):
                fit([{"split": split, "ref": {"panel": "core"}}])

    def test_missing_club_does_not_create_a_club_regression(self):
        rows = [
            {
                "split": "train",
                "ref": {
                    "panel": "core",
                    "speed_mps": 50,
                    "spin_rpm": 3000,
                    "axis_deg": 3,
                },
                "pred": {
                    "scale": [1, 1, 0, 0, 0, 1],
                    "speed_mps": 51,
                    "ballPx": 16,
                    "features": [1, 1, 1, 0, 1, 1, 1, 0, 0],
                },
            }
            for _ in range(100)
        ]
        result = fit(rows)
        self.assertEqual([b["count"] for b in result["branches"]], [9])
        self.assertEqual(result["clubWeights"], {})
        self.assertEqual(len(result["scaleWeights"]), 6)

    def test_pass_requires_all_metrics_and_keeps_no_reads_in_denominator(self):
        reference = dict(speed_mps=45, elevation_deg=17, azimuth_deg=-2, marked=False)
        rows = [
            {"ref": dict(reference, panel="foam"), "pred": dict(pred, processing_ms=2)}
            for pred in ({}, reference, dict(reference, azimuth_deg=2))
        ]
        rows.append(
            {"ref": {"panel": "whiff"}, "pred": {"positions": 0, "processing_ms": 2}}
        )
        report = scores(rows)
        self.assertEqual(report["foam"]["attempts"], 3)
        self.assertEqual(report["foam"]["reads"], 2)
        self.assertEqual(report["foam"]["passes"], 1)
        self.assertEqual(report["foam"]["wrong_side"], 1)
        self.assertEqual(report["whiff"]["false_launches"], 0)
