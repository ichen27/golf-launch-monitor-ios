import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision import camera_calibration as calibration
from vision import camera_study
from vision.camera_intervals import compare
from vision.measurement_score import FIELDS
from vision.measurement_splits import paired_panel, paired_rows


def value(x, source="image"):
    return dict(value=x, source=source)


class CameraCalibrationTests(unittest.TestCase):
    def test_panel_assignment_and_mixed_roster(self):
        panel = [
            dict(
                split="train",
                version="camera-accuracy-v1",
                family=str(i),
                id=str(i),
                seed=11_500_000 + i,
            )
            for i in range(550)
        ]
        self.assertEqual(paired_panel(panel), ("camera-accuracy-v1", "train"))
        self.assertEqual(next(paired_rows(panel))["split"], "train")
        panel[-1]["split"] = "test"
        with self.assertRaisesRegex(ValueError, "mixed"):
            paired_panel(panel)
        with self.assertRaises(ValueError):
            paired_panel([dict(split="test")] * 550)

    def test_robust_residual_and_identity(self):
        x = np.array([0.0, 1.0])
        # One gross training error should have negligible leverage on a stable offset.
        train = [
            (x, dict(ball_mph=value(95)), dict(ball_mph=100 if i else 15))
            for i in range(120)
        ]
        dev = [(x, dict(ball_mph=value(75)), dict(ball_mph=80))] * 100
        heads = calibration.fit(train, dev)
        corrected = calibration.correct(heads, x, dev[0][1])
        self.assertAlmostEqual(corrected["ball_mph"]["value"], 80, places=3)
        self.assertEqual(dev[0][1]["ball_mph"]["value"], 75)
        self.assertEqual(
            calibration.fit(
                train, [(x, dict(ball_mph=value(80)), dict(ball_mph=80))] * 100
            ),
            {},
        )
        self.assertEqual(calibration.fit(train[:50], dev), {})

    def test_abstention_source_and_limits(self):
        x = np.array([1.0])
        model = dict(center=[0.0], spread=[1.0], beta=[2000.0, 0.0], scale=1)
        heads = {k: model for k in FIELDS}
        values = dict(
            ball_mph=value(90),
            club_mph=value(64, "inferred"),
            spin_rpm=value(5000, "optical"),
            path_deg=value(2, "unknown"),
        )
        self.assertEqual(calibration.correct(heads, x, {}), {})
        self.assertEqual(calibration.correct(heads, None, values), values)
        applied = calibration.correct(heads, x, values)
        self.assertEqual(set(applied), set(values))
        self.assertEqual(applied["ball_mph"], value(98))
        self.assertEqual(applied["path_deg"]["source"], "unknown")
        for k in ("club_mph", "spin_rpm"):
            self.assertEqual(applied[k], values[k])
        self.assertEqual(calibration._difference("axis_deg", 179, -179), -2)

    def test_off_station_and_unavailable_behind_support(self):
        for idx in (38, 39):
            station = [0] * 128
            station[idx] = 1
            self.assertIsNone(
                calibration.features("behind", "7i", dict(station=station), {})
            )
        self.assertIsNone(calibration.features("behind", "7i", {}, {}))

    def test_blind_inputs_and_camera_matching(self):
        a = calibration.features("trail", "7i", {"track": [1, 2]}, {})
        b = calibration.features(
            "trail", "7i", {"track": [1, 2], "id": "other", "truth": 20, "seed": 5}, {}
        )
        np.testing.assert_array_equal(a, b)
        with (
            patch("vision.camera_study.read", side_effect=[{}, dict(id="005")]),
            self.assertRaisesRegex(ValueError, "response"),
        ):
            next(camera_study.observed(Path("data"), Path("refit")))
        with (
            patch(
                "vision.camera_study.read",
                side_effect=[{}, dict(track=[1]), dict(track=[2])],
            ),
            self.assertRaisesRegex(ValueError, "observations"),
        ):
            next(camera_study.observed(Path("data"), Path("refit")))

    def test_guard_joint_pass_on_development(self):
        values = dict(
            ball_mph=value(100), elevation_deg=value(15), direction_deg=value(0)
        )
        ref = {k: v["value"] for k, v in values.items()}
        head = dict(center=[0.0], spread=[1.0], beta=[7.0, 0.0], scale=1.0)
        with patch("vision.camera_calibration.fit", return_value=dict(ball_mph=head)):
            self.assertEqual(camera_study.choose([], [(np.zeros(1), values, ref)]), {})

    def test_paired_intervals_count_missed_strikes(self):
        roster, base, run = (dict(rows=[]) for _ in range(3))
        for idx in range(4):
            key = dict(view="trail", event_id=str(idx))
            ref = {k: 1 for k in FIELDS}
            roster["rows"].append(
                dict(
                    key,
                    reference=ref,
                    family_id=str(idx),
                    ball="regulation",
                    kind="strike",
                )
            )
            base["rows"].append(
                dict(key, values={} if idx == 0 else {"ball_mph": value(5)})
            )
            run["rows"].append(dict(key, values={k: value(1) for k in FIELDS}))
        run["rows"].reverse()
        out = compare(roster, base, run)["trail"]
        launch = out["joint_percentage_points"]["launch"]
        self.assertEqual(launch, dict(n=4, change=100, ci95=[100.0, 100.0]))
        self.assertEqual(out["mae_on_common"]["ball_mph"]["n"], 3)
        self.assertEqual(out["mae_on_common"]["ball_mph"]["change"], -4)
        roster["rows"][-1]["family_id"] = "0"
        with self.assertRaises(ValueError):
            compare(roster, base, run)
