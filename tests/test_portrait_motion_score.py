"""Synthetic fixtures for the paired portrait motion comparison."""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision.portrait_motion_score import score


def shot(i, status="Paired", **extra):
    actual = dict(
        kind="Measurement",
        time="2026-06-22T01:15:00Z",
        id=f"private-{i}",
        ballSpeed=90 * 0.44704,
        launchAngle=20,
        launchDirection=2,
        clubSpeed=70 * 0.44704,
        impactOffset=-0.002,
        attackAngle=-4,
        spinRate=4000,
        spinAxisActual=-179,
        carryActual=130 * 0.9144,
        carrySideActual=-50 * 0.9144,
    )
    return dict(
        shot=i,
        status=status,
        trackman=dict(
            measurement=actual | extra, normalizedMeasurement=dict(spinRate=10)
        ),
        dimple=None if status == "No clip" else dict(clip=i, trackman_shot=i),
    )


class MotionScoreTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.answers = Path(tmp.name) / "pairs.json"
        self.pred = self.answers.with_suffix(".jsonl")
        self.profile = self.answers.with_name("Flight.json")
        self.profile.write_text('{"drag":110,"lift":120}')
        self.base = [90, 20, 2, 68, 24, 2, 1, -1, 0, 4, 3000, 179]
        self.motion = self.base.copy()
        self.motion[7:9] = [-3, 2]
        self.alt = self.motion.copy()
        self.alt[3], self.alt[10] = 69, 4000
        self.change = dict(values=self.motion, support=2, rangeEstimate=self.alt)
        self.row = dict(id="01-0", base=self.base, prediction=self.change)

    def run_score(self, shots, predictions, flight=None):
        self.answers.write_text(json.dumps(dict(date="2026-06-21", shots=shots)))
        self.pred.write_text("".join(json.dumps(x) + "\n" for x in predictions))
        return score(self.answers, self.pred, flight)

    def test_fallbacks_and_per_metric_denominators(self):
        report = self.run_score(
            [
                shot(1),
                shot(2, "Clip estimate", attackAngle=None),
                shot(3, reducedAccuracy=["BallSpeed"], clubSpeed=None),
                shot(4),
                shot(5, "No clip"),
                dict(status="After session"),
            ],
            [
                dict(id="04-0"),
                dict(
                    id="3-0",
                    base=self.base,
                    prediction=dict(values=self.motion, support=5),
                ),
                self.row,
                dict(id="2-0", base=self.base),
            ],
        )
        self.assertEqual(
            report["coverage"],
            dict(attempts=5, noClip=1, noRead=1, readings=3, flaggedReadings=2),
        )
        self.assertEqual(report["all"]["motionAvailable"], 2)
        self.assertEqual(report["all"]["rangeAvailable"], 1)
        self.assertEqual(report["unflagged"]["n"], 1)
        metrics = report["all"]["mae"]
        self.assertEqual(metrics["attack_angle_deg"]["n"], 2)
        self.assertEqual(metrics["attack_angle_deg"]["rangeWins"], 2)
        self.assertEqual(metrics["impact_offset_mm"]["motionLosses"], 2)
        self.assertEqual(metrics["impact_offset_mm"]["baseline"], 2)
        self.assertAlmostEqual(metrics["club_speed_mph"]["range"], 1.5)
        self.assertEqual(metrics["club_speed_mph"]["rangeWins"], 1)
        self.assertEqual(metrics["spin_axis_actual_deg"]["motion"], 2)
        self.assertAlmostEqual(metrics["spin_rate_rpm"]["range"], 2000 / 3)
        self.assertEqual(metrics["impact_height_mm"], {"n": 0})
        self.assertNotIn("private-", json.dumps(report, allow_nan=False))
        self.assertNotIn("carry_yd", metrics)

    def test_flight_ignores_stored_values_and_uses_forward_coordinates(self):
        # Reference forward=120, side=-50. A 3x4 yd miss is 5 yd.
        predictions = [[125, 117, -46], [125, 117, -46], [130, 120, -50]]
        with patch(
            "vision.portrait_attribution.engine", return_value=np.array(predictions)
        ) as engine:
            report = self.run_score(
                [shot(1)], [self.row | dict(flight=[0, 0, 0])], self.profile
            )
        np.testing.assert_array_equal(
            engine.call_args.args[0][:, 3], [3000, 3000, 4000]
        )
        metrics = report["all"]["mae"]
        self.assertAlmostEqual(metrics["landing_miss_yd"]["motion"], 5)
        self.assertEqual(metrics["landing_miss_yd"]["rangeWins"], 1)
        self.assertAlmostEqual(metrics["lateral_yd"]["baseline"], 4)

    def test_rejects_malformed_records_and_changes_to_protected_fields(self):
        cases = [
            ([shot(1, kind="Normalized")], [self.row]),
            ([shot(1, time="2026-06-21T02:30:00Z")], [self.row]),
            ([shot(1), shot(2)], [self.row]),
            ([shot(1)], [self.row, self.row]),
            ([shot(1)], [self.row | dict(base=None)]),
            ([shot(1)], [self.row | dict(base=[float("nan")] * 12)]),
        ]
        for change in [dict(support=x) for x in [1, 6, 2.0, True]] + [
            dict(values=self.alt),
            dict(rangeEstimate=self.base),
            dict(values=[1] + self.motion[1:]),
            dict(rangeEstimate=self.alt[:-1]),
        ]:
            cases.append(
                ([shot(1)], [self.row | dict(prediction=self.change | change)])
            )
        for shots, rows in cases:
            with self.subTest(rows=rows), self.assertRaises(ValueError):
                self.run_score(shots, rows)

    def test_partial_spin_and_no_camera_reading(self):
        data = self.run_score([shot(1, spinRate=None)], [self.row])
        self.assertEqual(data["all"]["mae"]["spin_rate_rpm"]["n"], 0)
        self.assertEqual(data["all"]["mae"]["attack_angle_deg"]["n"], 1)
        empty = self.run_score([shot(1)], [dict(id="1-0")])
        self.assertEqual(empty["coverage"]["noRead"], 1)
        self.assertNotIn("all", empty)


if __name__ == "__main__":
    unittest.main()
