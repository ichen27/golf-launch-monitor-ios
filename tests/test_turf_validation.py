import csv
import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision import turf_validation as turf


class GroundTests(unittest.TestCase):
    def test_incoming_only_and_signed_outgoing_spin(self):
        calls = []

        def rebound(v, w, surface):
            calls.append((v, w))
            return (
                dict(velocity=[-2, 0, 3], omega=[0, 10, 0]),
                {surface: [0.06, 0.8, 1.55]},
            )

        r = turf.RADIUS
        rows = np.array([[12 / r, -4 / r, 90, -2 / r, 3 / r, -10]])
        results = turf.evaluate_bounces(rows, rebound)
        self.assertEqual(len(calls), 2)
        for v, w in calls:
            np.testing.assert_allclose(v, [12, 0, -4])
            np.testing.assert_allclose(w, [0, -90, 0])
        for name in ("Fairway", "Green"):
            output = results[name]["rebound"]
            self.assertAlmostEqual(output["velocity_error_mps"], 0.0)
            self.assertAlmostEqual(output["backspin_rpm"]["mae"], 0.0)
            self.assertEqual(output["backward_correct"], 1)
            self.assertIsNone(results[name]["standard"]["backspin_rpm"])
            self.assertEqual(results[name]["standard"]["backward_correct"], 0)

    def test_bad_bounce_data(self):
        for rows in [np.zeros((1, 6)), np.zeros((1, 5)), np.full((1, 6), np.nan)]:
            with self.assertRaises(ValueError):
                turf.evaluate_bounces(rows, None)

    def test_resistance_scale(self):
        result = turf.rolling_check(1.22)
        self.assertAlmostEqual(result["initial_mps"], 1.837, places=3)
        self.assertAlmostEqual(result["simulated_ft"], 4.385, places=3)
        self.assertGreater(
            turf.rolling_check(0.6)["simulated_ft"], result["simulated_ft"]
        )

    @unittest.skipUnless(
        os.getenv("ARC_LAB_ROOT") and os.getenv("BIBER_DATA"),
        "External data and Arc Lab required",
    )
    def test_published_impacts(self):
        results = turf.outdoor(
            Path(os.environ["ARC_LAB_ROOT"]), Path(os.environ["BIBER_DATA"])
        )
        self.assertAlmostEqual(results["launcher"]["simulated_yd"], 33.98, places=2)
        self.assertEqual(results["A"]["n"], 330)
        self.assertEqual(results["B"]["n"], 693)
        current = results["B"]["Fairway"]["rebound"]
        self.assertAlmostEqual(current["velocity_error_mps"], 2.87, places=2)
        self.assertEqual(current["backward_correct"], 16)
        self.assertAlmostEqual(current["backspin_rpm"]["mae"], 740, places=0)


class FieldTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name) / "field"
        turf.templates(self.folder)

    def append(self, table, event, session="day", **values):
        with (self.folder / f"{table}.csv").open("a", newline="") as f:
            columns = (
                turf.IDENTITY if table == "roster" else turf.IDENTITY + turf.FIELDS
            )
            csv.DictWriter(f, fieldnames=columns).writerow(
                dict(event_id=event, session_id=session, **values)
            )

    def test_match_by_id_and_preserve_failures(self):
        for idx in ["a", "b", "c", "d"]:
            self.append("roster", idx)
        self.append("measured", "a", entry_ms=-1, depth_mm=5, out_spin_rpm=3200)
        self.append("measured", "b", depth_mm=0)
        self.append("measured", "c", depth_mm=10)
        self.append("predicted", "b", depth_mm=4)
        self.append("predicted", "a", entry_ms=-2, depth_mm=3)
        self.append("predicted", "d", depth_mm=8)
        report = turf.score(self.folder)
        self.assertEqual(report["attempts"], 4)
        fields = report["fields"]
        depth = fields["depth_mm"]
        self.assertEqual(depth["measured"], 3)
        self.assertEqual(depth["returned"], 3)
        self.assertEqual(depth["missing_predictions"], 1)
        self.assertEqual(depth["n"], 2)
        self.assertEqual(depth["bias"], 1)
        self.assertEqual(depth["mae"], 3)
        self.assertEqual(fields["entry_ms"]["bias"], -1)
        self.assertIsNone(fields["out_spin_rpm"]["mae"])
        self.assertIsNone(fields["runout_m"]["mae"])

    def test_reject_mismatched_or_duplicate_ids(self):
        self.append("roster", "a")
        self.append("measured", "a", session="other")
        with self.assertRaisesRegex(ValueError, "roster"):
            turf.score(self.folder)
        self.append("roster", "a")
        with self.assertRaisesRegex(ValueError, "unique"):
            turf.score(self.folder)

    def test_no_nonfinite_labels_or_negative_sizes(self):
        self.append("roster", "a")
        self.append("predicted", "a", length_mm=-1)
        with self.assertRaisesRegex(ValueError, "Negative"):
            turf.score(self.folder)
        self.append("measured", "a", depth_mm="nan")
        with self.assertRaisesRegex(ValueError, "empty"):
            turf.score(self.folder)

    def test_no_overwrite_or_unrostered_score(self):
        with self.assertRaises(FileExistsError):
            turf.templates(self.folder)
        with self.assertRaisesRegex(ValueError, "roster"):
            turf.score(self.folder)

    def test_monitor_withholds_outcomes_and_counts_incomplete_rows(self):
        for source in ("src/physics.js", "packages/physics/ground.js"):
            path = self.folder / source
            path.parent.mkdir(parents=True)
            path.touch()
        manifest = self.folder / "shots.csv"
        manifest.write_text(
            "shot,golfer,club,ball_mps,launch_deg,backspin_rpm,sidespin_rpm,carry_m,total_m\n"
            "1,A,7-iron,32,18,4000,-110,80,95\n"
            "2,B,7-iron,36,17,4500,90,84,\n"
        )
        with patch.object(turf.subprocess, "run") as worker:
            worker.return_value.stdout = "[[82,92,99]]"
            results = turf.monitor(self.folder, manifest)
        self.assertEqual(
            json.loads(worker.call_args.kwargs["input"]), [[32, 18, 4000, -110]]
        )
        self.assertEqual(results["attempts"], 2)
        self.assertEqual(results["scored"], 1)
        self.assertAlmostEqual(results["standard"]["runout_yd"]["bias"], -5 / turf.YARD)
        self.assertAlmostEqual(results["rebound"]["runout_yd"]["bias"], 2 / turf.YARD)

    def test_publisher_checksum(self):
        (self.folder / "data_campaignA.csv").write_text("1,2,3,4,5,6")
        with (
            patch.object(turf, "_arc_solver"),
            self.assertRaisesRegex(ValueError, "campaign A"),
        ):
            turf.outdoor(self.folder, self.folder)
