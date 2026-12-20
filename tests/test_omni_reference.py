"""Synthetic timing and anatomy diagnostics, without HDF5 or private files."""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision.omni_reference import audit, measure, training_iron


def fixture():
    t = np.arange(-55, 6) / 50
    x = np.zeros((len(t), 21, 3))
    x[:, 12, 1] = 60
    x[:, 12, 0] = 3 * t
    x[:, 12, 2] = 4 * t
    x[:, 16, 0] = -6
    x[:, 20, 0] = 6
    x[:, [16, 20], 1] = (65 - 100 * (t + 0.4) ** 2)[:, None]
    # Hip motion must cancel from both the hand and head measurements.
    x += (20 * t)[:, None, None]
    return t, x.reshape(len(t), 63)


class MotionReferenceTests(unittest.TestCase):
    def test_peak_relative_to_impact_and_hip(self):
        t, x = fixture()
        row = measure((t + 2345)[:, None], x, 2345)
        self.assertEqual(
            row["metrics"],
            dict(
                hand_peak_before_ms=400,
                hand_peak_above_hip_cm=65,
                hand_vertical_range_cm=36,
                head_horizontal_span_cm=5,
                median_hand_separation_cm=12,
            ),
        )

    def test_discard_both_rows_with_the_same_clock_reading(self):
        t, x = fixture()
        i = 17
        times = np.insert(t, i, t[i])
        positions = np.insert(x, i, 1000, axis=0)
        result = measure(times, positions, 0)
        self.assertEqual(result["dropped_rows"], 2)
        self.assertEqual(result["max_gap_ms"], 40)
        self.assertEqual(result["metrics"], measure(t, x, 0)["metrics"])

    def test_bad_timing_missing_data_and_implausible_poses(self):
        t, x = fixture()
        keep = np.abs(t) > 0.05
        self.assertEqual(measure(t[keep], x[keep], 0)["rejected"], "clock_gap")
        self.assertEqual(measure(t, x, np.nan)["rejected"], "bad_clock")
        self.assertEqual(measure(t[::-1], x, 0)["rejected"], "bad_clock")
        self.assertEqual(measure(t, x[:, :-1], 0)["rejected"], "bad_shape")
        self.assertEqual(measure(t, x, 1)["rejected"], "short_window")
        self.assertEqual(measure(t, x * 0, 0)["rejected"], "implausible_pose")
        x[:, 16 * 3 : 17 * 3] = x[:, 20 * 3 :]
        self.assertEqual(measure(t, x, 0)["rejected"], "implausible_motion")

    def test_training_comparison_uses_z_up_metres_and_omits_controls_and_holdouts(self):
        class Rig:
            def body(self, t):
                h = 0.65 - (t + 0.4) ** 2
                return dict(
                    pelvis=[0, 0, 1],
                    head=[0.03 * t, 0.04 * t, 1.60],
                    leftWrist=[0, -0.06, 1 + h],
                    rightWrist=[0, 0.06, 1 + h],
                ), None

        strike = dict(split="train", club="7i", control=False, event="train-id")
        rows = [
            strike,
            dict(strike, control=True),
            dict(strike, club="Driver"),
            dict(strike, split="dev"),
            dict(strike, split="test"),
        ]
        with (
            patch("vision.engine_video.read_events", return_value=[{"id": "train-id"}]),
            patch("vision.omni_scenes.assignments", return_value=rows),
            patch("vision.omni_scenes.setup", return_value=(Rig(), None)) as setup,
        ):
            report = training_iron("schedule", "arc-root")
        setup.assert_called_once_with({"id": "train-id"}, strike, "arc-root")
        self.assertEqual(report["accepted"], 1)
        expected = measure(*fixture(), 0)["metrics"]
        for name, value in expected.items():
            self.assertEqual(report["p10_p50_p90"][name], [value] * 3)
        self.assertNotIn("train-id", json.dumps(report))

    def test_public_summary_excludes_identifiers_and_clock_values(self):
        with tempfile.TemporaryDirectory() as folder:
            manifest = Path(folder) / "source.csv"
            manifest.write_text(
                "shot,golfer,front_impact_unix_s\nshotA,golferX,987654321\nshotB,golferY,123456789\n"
            )
            with patch(
                "vision.omni_reference._record",
                side_effect=[measure(*fixture(), 0), {"rejected": "missing_source"}],
            ):
                summary, details = audit(manifest)
        self.assertEqual(summary["accepted"], 1)
        self.assertEqual(summary["attempts"], 2)
        self.assertEqual(summary["declined"], {"missing_source": 1})
        self.assertEqual(set(details), {"shotA", "shotB"})
        payload = json.dumps(summary, allow_nan=False)
        for private in (
            "shotA",
            "golferX",
            "987654321",
            "shotB",
            "golferY",
            "123456789",
        ):
            self.assertNotIn(private, payload)
