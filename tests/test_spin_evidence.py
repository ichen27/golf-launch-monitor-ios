"""Public fixtures for the offline spin comparison. No private inputs needed."""

import csv
import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

from evaluate import CONTACT_FIELDS, contact_history
from vision.spin_evidence import (
    attribute_inputs,
    eight_inputs,
    estimate,
    features,
    landing_scores,
    paired,
    pilot,
    score,
    spin_flights,
)
from vision.spin_session import assemble


class SpinStudy(unittest.TestCase):
    def test_history_uses_earlier_complete_unflagged_contacts(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "history.csv"
            row = dict.fromkeys(CONTACT_FIELDS, "1")
            row.update(
                player_dexterity="Right",
                reduced_accuracy="",
                activity_date_et="2025-01-01",
                shot_key="a",
                measurement_kind="Measurement",
            )
            with path.open("w") as f:
                w = csv.DictWriter(f, fieldnames=list(row))
                w.writeheader()
                w.writerow(row)
                w.writerow(dict(row, shot_key="b", activity_date_et="2025-01-02"))
                w.writerow(dict(row, shot_key="c", activity_date_et="2025-01-03"))
                w.writerow(dict(row, shot_key="d", player_dexterity="Left"))
                w.writerow(dict(row, shot_key="e", reduced_accuracy="SpinRate"))
                w.writerow(dict(row, shot_key="f", impact_height_mm=""))
            days, x, y = contact_history(path, "2025-01-03")
            self.assertEqual(days.tolist(), ["2025-01-01", "2025-01-02"])
            self.assertEqual(x.shape, (2, 10))
            self.assertEqual(y.shape, (2, 2))
            with path.open("a") as f:
                w = csv.DictWriter(f, fieldnames=list(row))
                w.writerow(dict(row, shot_key="g", measurement_kind="Prediction"))
                w.writerow(dict(row, shot_key="h", measurement_kind=""))
            days, x, y = contact_history(path, "2025-01-03", require_measurement=True)
            self.assertEqual(days.tolist(), ["2025-01-01", "2025-01-02"])
            self.assertEqual(x.shape, (2, 10))
            self.assertEqual(y.shape, (2, 2))

    def test_feature_boundaries(self):
        x = np.tile(np.arange(1.0, 11), (8, 1))
        mask = x.copy()
        mask[:, 3:] = np.nan
        np.testing.assert_equal(features(x, "launch"), features(mask, "launch"))
        self.assertEqual(eight_inputs(x)[0, -1], 2)
        y = np.tile([4100.0, 5.0], (8, 1))
        self.assertTrue(np.isnan(estimate(x, y, "motion", mask)).all())
        np.testing.assert_allclose(estimate(x, y, "launch", mask), y)
        mask = x.copy()
        mask[:, 6:8] = np.nan
        np.testing.assert_equal(features(x, "strike"), features(mask, "strike"))

    def test_strict_joint_count_and_circular_axis(self):
        y = np.array([[2000.0, 179.0]] * 4)
        p = np.array(
            [[2099.0, -180.5], [2100.0, 179.0], [2000.0, 180.0], [np.nan, 0.0]]
        )
        s = score(p, y)
        self.assertEqual((s["joint"], s["reads"], s["total"]), (1, 3, 4))
        self.assertAlmostEqual(s["mae"][1], 0.5)
        p[1] = np.nan
        self.assertEqual(paired(p, y, y)["n"], 2)

    def test_attribution_conserves_difference_and_shares_interaction(self):
        x = np.zeros((5, 10))
        b = np.ones_like(x)
        truth = np.tile([10.0, 0.0], (5, 1))

        def predict(v):
            return np.c_[10 * v[:, 0] * v[:, 6], np.zeros(len(v))]

        report = attribute_inputs(x, b, truth, predict)
        self.assertEqual(report["dynamic_loft"]["alone"], [10.0, 0.0])
        self.assertAlmostEqual(report["dynamic_loft"]["average_reduction"][0], 5)
        self.assertAlmostEqual(
            sum(s["average_reduction"][0] for s in report.values()), 10
        )

    def test_landing_first_contact_and_missing_shot(self):
        x = np.array([[120.0, 17.0, 0.0], [np.nan, 17.0, 0.0]])
        p = spin_flights(x, {"center": np.array([[3000.0, 0.0], [3000.0, 0.0]])})[
            "center"
        ]
        self.assertGreater(p[0, 0], 100)
        self.assertAlmostEqual(p[0, 1], 0)
        self.assertTrue(np.isnan(p[1]).all())
        self.assertAlmostEqual(
            landing_scores(np.array([[5.0, 3.0]]), np.array([[4.0, 0.0]]))[
                "radial_miss"
            ],
            3,
        )

    def test_split_rejection(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            (root / "manifest.json").write_text(
                json.dumps(dict(version="spin-pilot-v1"))
            )
            (root / "train.jsonl").write_text('{"split":"test"}')
            with self.assertRaisesRegex(ValueError, "Wrong or repeated"):
                pilot(root, ["train"])

    def test_join_conversions_and_independence(self):
        x = [
            dict(
                trackman_no="1",
                dimple_no="6",
                match_status="Matched",
                tm_measurement_id="a",
            ),
            dict(
                trackman_no="2",
                dimple_no="",
                match_status="Unmatched",
                tm_measurement_id="b",
            ),
        ]
        row = dict(
            trackman_no="1",
            dimple_no="6",
            replay_ball_mph="100",
            replay_elevation_deg="25",
            replay_direction_deg="-1",
            replay_spin_rpm="6000",
            replay_axis_deg="2",
            replay_club_mph="",
            replay_attack_deg="",
            replay_path_deg="",
            trackman_ball_mph="100",
            trackman_elevation_deg="25",
            trackman_direction_deg="-1",
            trackman_spin_rpm="6300",
            trackman_axis_deg="2",
            trackman_carry_yd="100",
            trackman_carry_side_yd="10",
        )
        m = dict(
            id="a",
            ballSpeed=44.704,
            launchAngle=25,
            launchDirection=-1,
            clubSpeed=None,
            attackAngle=None,
            clubPath=2,
            dynamicLoft=30,
            faceAngle=2,
            impactOffset=0.002,
            impactHeight=-0.003,
            spinRate=6300,
            spinAxis=2,
            carry=91.44,
            carrySide=9.144,
        )
        strokes = [
            dict(time="2025-01-02T00:01:01Z", measurement=m),
            dict(time="2025-01-02T00:01:04Z", measurement=dict(id="b")),
        ]
        q = np.arange(18, dtype=float)[None, :]
        pose = dict(launch=np.array([[100.0, 25.0, -1.0]]), difference=q, pose=q + 0.1)

        def join():
            return assemble([row], x, strokes, pose)

        a = join()
        self.assertEqual((a["day"], a["attempts"]), ("2025-01-01", 2))
        np.testing.assert_allclose(a["reference"][0, 8:], [2, -3])
        np.testing.assert_allclose(
            a["phone"][0], [100, 25, -1, 5, 6, 7, 3, 2, 100, 1000]
        )
        m["dynamicLoft"] = 55
        m["spinRate"] = 9000
        row["trackman_spin_rpm"] = "9000"
        np.testing.assert_equal(join()["phone"], a["phone"])
        x[1]["tm_measurement_id"] = "a"
        with self.assertRaises(ValueError):
            join()
        x[1]["tm_measurement_id"] = "b"
        pose["launch"][0, 0] = 101
        with self.assertRaises(ValueError):
            join()
