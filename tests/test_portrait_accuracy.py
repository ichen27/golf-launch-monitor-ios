"""Upright model checks with no private data or device dependencies."""

import csv
import json
import unittest
from datetime import date
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace

import numpy as np

from vision.portrait_history import COLUMNS, FIELDS, history, session
from vision.portrait_residual import _fit_archived as fit
from vision.portrait_residual import choose, dataset, residual
from vision.portrait_stations import frame_pose, pose


class PortraitAccuracyTests(unittest.TestCase):
    def test_framing_changes_pitch_or_height_without_changing_tee(self):
        for view in ("normal", "level", "high", "lower"):
            eye = np.array([-2.5, -0.48, 0.90])
            aim = eye + [1, 0, -np.tan(np.deg2rad(3))]
            camera, tee = frame_pose(SimpleNamespace(eye=eye, aim=aim), 0.035, view)
            self.assertEqual(tee, 0.035)
            self.assertAlmostEqual(camera.eye[2], 1.1 if view == "high" else 0.9)
            self.assertAlmostEqual(camera.aim[1], -0.48)
            pitch = np.degrees(np.arctan(camera.aim[2] - camera.eye[2]))
            self.assertAlmostEqual(
                pitch, {"level": 0, "lower": 3.67}.get(view, -3), delta=0.02
            )

    def test_inward_preset_keeps_pose_jitter_and_matches_low_ring(self):
        from vision.dual_data import setup

        for name, tilt in (("inward-level", 0), ("inward-low", 7.49528628)):
            rng = np.random.default_rng(24)
            camera = setup("portrait", rng, 0)
            forward = camera.matrix[2]
            pitch = np.degrees(np.arcsin(forward[2]))
            yaw = np.degrees(np.arctan2(forward[1], forward[0]))
            distance = -camera.eye[:2] @ forward[:2] / np.linalg.norm(forward[:2])
            camera, tee = frame_pose(camera, 0.035, name)
            f = camera.matrix[2]
            self.assertEqual(tee, 0.035)
            self.assertAlmostEqual(camera.eye[0], -distance)
            self.assertEqual(camera.eye[1], 0.15)
            self.assertAlmostEqual(np.degrees(np.arcsin(f[2])), pitch + 3 + tilt)
            self.assertAlmostEqual(np.degrees(np.arctan2(f[1], f[0])), yaw - 12.1)

    def test_pose_seed_and_limits(self):
        def make(seed):
            cam = SimpleNamespace(eye=np.zeros(3))
            return pose(cam, 0.035, seed)

        for seed in range(64):
            cam, t = make(seed)
            self.assertTrue(
                1.5 <= -cam.eye[0] <= 3.5
                and abs(cam.eye[1]) <= 1
                and 0.5 <= cam.eye[2] <= 1.3
            )
            direction = cam.aim - cam.eye
            self.assertLessEqual(
                abs(np.degrees(np.arctan2(direction[1], direction[0]))), 35.00001
            )
            self.assertTrue(0 <= t <= 0.06)
            np.testing.assert_array_equal(cam.eye, make(seed)[0].eye)
            self.assertEqual(t, make(seed)[1])

    def test_retain_base_and_wrap_axis(self):
        x = np.ones((2, 128))
        x[:, 11] = [179, -179]
        y = x[:, :12].copy()
        y[:, 11] = [-179, 179]
        np.testing.assert_array_equal(residual(x, y)[:, 11], [2, -2])
        self.assertEqual(choose(np.ones(22), np.zeros(22)), 0)
        self.assertEqual(choose(np.ones(22), np.full(22, 2.0)), 0.5)
        with self.assertRaisesRegex(ValueError, "overlaps"):
            fit((x, y, {"one"}), (x, y, {"one"}), None)

    def test_reject_reused_or_corrected_predictions(self):
        with TemporaryDirectory() as tmp:
            d = Path(tmp)
            f = d / "native.jsonl"
            (d / "one.json").write_text(
                json.dumps(dict(family="a", miss=False, values=[0] * 14))
            )
            r = dict(id="one", station=[0] * 128, values=[0] * 12)
            f.write_text((json.dumps(r) + "\n") * 2)
            with self.assertRaisesRegex(ValueError, "duplicate"):
                dataset(f, d)
            r["values"][0] = 1
            f.write_text(json.dumps(r))
            with self.assertRaisesRegex(ValueError, "frozen"):
                dataset(f, d)

    def test_date_split_and_missing_truth(self):
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "train.csv"
            row = dict.fromkeys(COLUMNS, 10)
            row.update(
                club="7Iron",
                activity="Virtual range",
                reduced_accuracy="",
                activity_date_et="2025-01-02",
                shot_key="one",
                attack_angle_deg="",
            )

            def records(extra):
                with path.open("w", newline="") as f:
                    w = csv.DictWriter(f, fieldnames=row)
                    w.writeheader()
                    w.writerows([row] + extra)
                return history(path, date(2025, 1, 3), [date(2025, 1, 1)])

            y = records(
                [
                    row | dict(activity_date_et="2025-01-03"),
                    row | dict(activity_date_et="2025-01-01"),
                    row | dict(reduced_accuracy="flagged"),
                ]
            )
            self.assertEqual(y.shape, (1, 13))
            self.assertTrue(np.isnan(y[0, 7]))
            with self.assertRaisesRegex(ValueError, "identity"):
                records([row])

    def test_development_time_and_metric_units(self):
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "dev.json"
            measurement = dict.fromkeys(FIELDS, 1)
            measurement.update(ballSpeed=44.704, impactOffset=-0.008)
            row = dict(
                time="2025-01-04T01:00:00Z", club="Driver", measurement=measurement
            )
            path.write_text(json.dumps({"strokes": [row]}))
            a = session(path, date(2025, 1, 3))
            self.assertAlmostEqual(a[0, 0], 100)
            self.assertAlmostEqual(a[0, 8], -8)
            with self.assertRaisesRegex(ValueError, "date"):
                session(path, date(2025, 1, 4))
