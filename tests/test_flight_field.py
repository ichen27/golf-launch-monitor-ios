"""Field replay exercises using tiny local fixtures, without private labels or video."""

import io
import json
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision import flight_field as field
from vision.flight_optics import RADIUS, TICKS, make_camera


class FieldTests(unittest.TestCase):
    def setUp(self):
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.root = Path(root.name)
        self.marker = dict(id=2, view="trail", file="swing.mov", marker=2, x=470, y=328)

    def test_inventory_has_no_inputs_from_monitor(self):
        path = self.root / "markers.json"
        field.write(path, [dict(self.marker, club="Driver", tm_ball_mph=123)])
        self.assertEqual(field.roster(path), [self.marker])
        target = self.root / "inventory.jsonl"
        report = field.inventory(path, "2026-01-10", target)
        self.assertEqual(report["splits"], {"train": 0, "test": 0, "dev": 1})
        row = json.loads(target.read_text())
        self.assertEqual(row["modality"], "phone")
        self.assertFalse({"club", "tm_ball_mph", "file", "x", "y"} & row.keys())
        path.write_text(json.dumps([self.marker, dict(self.marker, id=3)]))
        with self.assertRaisesRegex(ValueError, "unique"):
            field.roster(path)
        with self.assertRaisesRegex(ValueError, "original MOV"):
            field.setup(self.root, dict(self.marker, file="../other.mov"))

    def test_resting_center_uses_tee_and_timing_uses_movie_clock(self):
        camera = make_camera(np.random.default_rng(223), "behind")
        camera.update(width=1920, height=1080, focal=camera["focal"] * 2)
        pts = TICKS * 251
        with (
            patch.object(field.detector, "candidates", return_value=([], "mixed")),
            patch.object(
                field.detector, "observe", return_value=[[3 / 240, 440, 310, 8, 0.8]]
            ),
        ):
            result = field.observe(camera, 65, pts, None, {"mixed": object()}, "one")
        request = result["input"]
        self.assertEqual(request["focal"], camera["focal"] / 2)
        self.assertEqual(request["height"], camera["eye"][2])
        self.assertAlmostEqual(
            request["height"] + np.dot(request["up"], request["rest"]), RADIUS + 0.065
        )
        self.assertEqual(result["ticks"], [3])
        self.assertAlmostEqual(request["observations"][0][0], 753 / 60000)

    def test_matching_requires_complete_unique_time_aligned_panel(self):
        a = dict(
            camera="Trail", measurement_id="a", video="swing.mov", movie_seconds="2"
        )
        rows = [dict(camera=""), a]
        self.assertEqual(list(field.paired([self.marker], rows)), [(self.marker, a)])
        other = dict(self.marker, id=3, marker=4)
        for b in [
            dict(a, measurement_id="a", movie_seconds="4"),
            dict(a, measurement_id="b", movie_seconds="4.04"),
            dict(a, measurement_id="b", movie_seconds="4", camera="Lead"),
        ]:
            with self.assertRaises(ValueError):
                list(field.paired([self.marker, other], rows + [b]))
        with self.assertRaises(ValueError):
            list(field.paired([self.marker], rows + [a]))
        with self.assertRaises(ValueError):
            list(field.paired([self.marker, other], rows))

    def test_no_reads_and_incomplete_references_stay_in_denominator(self):
        reference = dict(tm_ball_mph="100", tm_launch_deg="", tm_direction_deg="-1")
        velocity = [44.704, 0, 0]
        rows = []
        for status in ("clockGap", "noFit", "tentative", "resolved"):
            row = dict(
                self.marker,
                native=dict(result=status, velocity=velocity),
                corrected=velocity,
            )
            rows.append(field.detail(row, reference, {}))
        summary = field.summarize(rows)
        self.assertEqual(summary["attempts"], 4)
        for k in ("clock_gap", "no_fit", "tentative", "resolved"):
            self.assertEqual(summary[k], 1)
        self.assertEqual(summary["native"]["speed_mph"]["n"], 1)
        self.assertIsNone(summary["native"]["elevation_deg"]["mae"])
        self.assertEqual(summary["native"]["direction_deg"]["bias"], 1)
        self.assertEqual(summary["native"]["within_all_limits"], 0)

    def test_score_uses_sealed_predictions_and_reviewed_centers_only_after_fit(self):
        row = dict(
            self.marker,
            native=dict(result="noFit"),
            ticks=[1, 2],
            input=dict(
                observations=[[0.004, 10, 10, 8, 0.99], [0.008, 20, 20, 8, 0.98]]
            ),
        )
        predictions = self.root / "predictions.json"
        field.write(predictions, [row])
        field.write(
            self.root / "freeze.json", dict(predictions=field.digest(predictions))
        )
        matches = self.root / "matches.csv"
        matches.write_text(
            "camera,measurement_id,video,movie_seconds\n,u,,\nTrail,t,swing.mov,2\n"
        )
        centers = self.root / "centers.csv"
        centers.write_text(
            "sim_index,angle,after_marker_frames,x_960,y_540\n2,Trail,1,13,10\n2,Trail,2,16,20\n"
        )
        with redirect_stdout(io.StringIO()):
            field.score(matches, self.root, centers)
        summary = json.loads((self.root / "score.json").read_text())
        self.assertEqual(summary["unfilmed"], 1)
        self.assertEqual(summary["combined"]["matched_within_three_px"], 1)
        self.assertEqual(summary["combined"]["reviewed_centers"], 2)
        self.assertEqual(summary["combined"]["resolved"], 0)
        predictions.write_text("[]")
        with self.assertRaisesRegex(ValueError, "changed"):
            field.score(matches, self.root, centers)
