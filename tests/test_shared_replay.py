"""Frozen camera archives and independent shared-model scoring."""

import csv
import json
import unittest
from unittest.mock import patch

import numpy as np

from vision.shared_replay import (
    EXAMPLES,
    Attempt,
    archives,
    close_attempt,
    infer,
    replay_predictor,
    score_panel,
    trail_attempt,
)


def reject_all(views, *args):
    return np.full((len(views), 9), np.nan)


class SharedReplayTests(unittest.TestCase):
    def test_capture_schedule_survives_truth_edits_and_rejects_reordering(self):
        from iOS.Tools.impact_archive import panel

        for name in ("rows", "repeat-rows"):
            expected = panel(EXAMPLES, name)
            rows = json.loads((EXAMPLES / "impact-views" / f"{name}.json").read_bytes())
            for row in rows:
                row["truth"]["club"] = "altered reference"
                row["truth"]["shot"] = [0] * 5
            with patch(
                "pathlib.Path.read_bytes", return_value=json.dumps(rows).encode()
            ):
                actual = panel(EXAMPLES, name)
                self.assertEqual([r[:2] for r in actual], [r[:2] for r in expected])
            with patch(
                "pathlib.Path.read_bytes", return_value=json.dumps(rows[::-1]).encode()
            ):
                with self.assertRaisesRegex(ValueError, "reordered"):
                    panel(EXAMPLES, name)

    def test_frozen_panels_keep_every_attempt(self):
        panels = {
            name: score_panel(view, cases, reject_all)
            for name, view, cases in archives()
        }
        json.dumps(panels, allow_nan=False)
        for name, strikes, whiffs, baseline, passes, launches_only in [
            ("close", 288, 24, 255, 164, 2),
            ("trail_grid_proxy", 432, 36, 361, 18, 290),
            ("trail_repeat_proxy", 144, 12, 122, 7, 87),
        ]:
            panel = panels[name]
            self.assertEqual(panel["attempts"], strikes + whiffs)
            self.assertEqual(panel["strike_inputs"]["launch_only"], launches_only)
            spin = panel["spin"]
            self.assertEqual((spin["strikes"], spin["whiffs"]), (strikes, whiffs))
            self.assertEqual(spin["baseline"]["reads"], baseline)
            self.assertEqual(spin["baseline"]["passes"], passes)
            self.assertEqual(spin["baseline"]["pass_rate"], passes / strikes)
            self.assertEqual(spin["candidate"]["no_reads"], strikes)
            self.assertEqual(spin["common"]["reads"], 0)
            self.assertIsNone(spin["common"]["baseline"]["mae"]["rpm"])
        self.assertEqual(panels["close"]["contact"]["baseline"]["passes"], 242)
        self.assertNotIn("attack_deg", panels["close"]["delivery"])

    def test_v1_replay_preserves_legacy_prediction_arguments(self):
        def legacy(model, view, club, values, sigma, source):
            self.assertEqual(model["version"], 1)
            return reject_all(view)

        _, view, rows = next(archives())
        with patch("vision.shared_replay.predict", side_effect=legacy) as predictor:
            infer(replay_predictor({"version": 1}), view, rows)
        predictor.assert_called_once()

    def test_v2_replay_uses_camera_sources_and_available_errors_only(self):
        from vision.shared_confidence import confidence

        def capture(model, view, club, values, sigma, source, *, confidence):
            self.assertEqual(model["version"], 2)
            self.assertEqual(confidence.shape, values.shape)
            return reject_all(view)

        for panel, camera, rows in archives():
            with self.subTest(panel=panel):
                with patch(
                    "vision.shared_replay.predict", side_effect=capture
                ) as predictor:
                    infer(replay_predictor({"version": 2}), camera, rows)
                predictor.assert_called_once()
                _, view, _, values, sigma, source = predictor.call_args.args
                np.testing.assert_equal(
                    predictor.call_args.kwargs["confidence"],
                    confidence(view, source, sigma),
                )
                self.assertTrue(np.all(view == camera))
                available = np.zeros_like(values, dtype=bool)
                if camera == "trail":
                    self.assertTrue(np.isnan(values[:, 4:]).all())
                    available[:, 3] = np.isfinite(values[:, 3])
                np.testing.assert_array_equal(np.isfinite(sigma), available)

    def test_close_input_contract(self):
        with (EXAMPLES / "trail-impact/trials.csv").open() as stream:
            rows = list(csv.DictReader(stream))
        # The frozen archive uses a launch-only control and separately
        # selected motion regressions. Verify the six claimed motion fields
        # differ from the control without passing the control to the model.
        for field in (
            "club_mph",
            "path_deg",
            "face_deg",
            "loft_deg",
            "lateral_mm",
            "height_mm",
        ):
            for row in rows:
                if row["read_" + field]:
                    self.assertNotEqual(row["read_" + field], row["control_" + field])

        original = rows[0]
        unrelated = {
            k: "999"
            for k in original
            if k.startswith(("truth_", "control_", "previous_"))
        }
        altered = dict(
            original, **unrelated, read_spin_rpm="1", read_axis_deg="-1", whiff="1"
        )

        def check(view, club, values, sigma, source):
            np.testing.assert_array_equal(view, ["close", "close"])
            np.testing.assert_array_equal(club, ["Driver", "Driver"])
            np.testing.assert_equal(values[0], values[1])
            self.assertTrue(np.isnan(sigma).all())
            self.assertTrue(np.isnan(values[:, 5]).all())
            self.assertEqual(values[0, 0], float(original["read_ball_mph"]))
            self.assertEqual(values[0, 9], float(original["read_height_mm"]))
            self.assertEqual(
                source[0].tolist(),
                ["tracked"] * 3 + ["estimated"] * 2 + ["missing"] + ["estimated"] * 4,
            )
            return reject_all(view)

        infer(check, "close", [close_attempt(original), close_attempt(altered)])

    def test_trail_proxy_omits_unverified_angles_and_old_pose(self):
        truth = dict(
            miss=False,
            club="7i",
            shot=[1, 2, 3, 4, 5],
            speed=11,
            path=12,
            attack=13,
            face=14,
            loft=15,
            side=16,
            height=17,
        )
        reading = dict(
            launch=dict(mph=102, elevation=9, direction=-2),
            club=dict(speed=88, path=4, attack=-1, speedError=5, count=7),
            pose_mm=[1, 2],
            orientation=[3, 4],
            motion=[5, 6],
            spin=dict(rpm=7000, axisDegrees=4),
        )
        no_support = dict(reading, club=dict(reading["club"], count=4))

        def check(view, club, values, sigma, source):
            np.testing.assert_array_equal(club, ["Driver", "Driver"])
            np.testing.assert_equal(values[0, :4], [102, 9, -2, 88])
            self.assertTrue(np.isnan(values[0, 4:]).all())
            self.assertTrue(np.isnan(values[1, 3:]).all())
            self.assertEqual(sigma[0, 3], 5)
            self.assertEqual(np.isfinite(sigma).sum(), 1)
            self.assertEqual(
                source[0].tolist(), ["tracked"] * 3 + ["estimated"] + ["missing"] * 6
            )
            return reject_all(view)

        report = score_panel(
            "trail",
            [trail_attempt("Driver", r, truth) for r in [reading, no_support]],
            check,
        )
        self.assertEqual(report["strike_inputs"]["launch_only"], 1)

    def test_common_returns_wrap_axis_and_count_whiff_false_positives(self):
        missing = (np.nan,) * 2
        launch = (90, 18, 0) + (np.nan,) * 7
        ref = (np.nan,) * 7 + (4900, 179)
        attempts = [
            Attempt("Driver", launch, np.nan, (5200, -176), ref),
            Attempt("Driver", launch, np.nan, (4300, 179), ref),
            Attempt("Driver", launch, np.nan, missing, ref),
            Attempt("Driver", (np.nan,) * 10, np.nan, missing, ref),
            Attempt("Driver", launch, np.nan, missing, None),
        ]

        def predict(view, *args):
            # Every launch is presented, including a whiff with a false trigger.
            self.assertEqual(len(view), 4)
            result = reject_all(view)
            result[:, 7:] = [(5000, -179), missing, (5000, -170), (5000, 1)]
            return result

        report = score_panel("trail", attempts, predict)
        spin = report["spin"]
        self.assertEqual(spin["common"]["return_rate"], 1 / 4)
        self.assertEqual(spin["common"]["baseline"]["mae"], dict(rpm=300, axis_deg=5))
        self.assertEqual(spin["common"]["candidate"]["mae"], dict(rpm=100, axis_deg=2))
        self.assertEqual(spin["candidate"]["whiff_returns"], 1)
        self.assertEqual(spin["candidate"]["whiff_return_rate"], 1)
        self.assertEqual(spin["candidate"]["pass_rate_on_reads"], 0.5)
        self.assertEqual(spin["common"]["candidate"]["pass_rate_on_reads"], 1)
        self.assertEqual(report["whiffs_with_launch"], 1)
        self.assertEqual(spin["baseline"]["whiff_returns"], 0)
        self.assertEqual(spin["candidate"]["pass_rate"], 1 / 4)
        self.assertEqual(spin["baseline"]["pass_rate"], 1 / 4)
        self.assertEqual(report["strike_inputs"]["missing_launch"], 1)

    def test_abstain_without_launch_and_reject_misaligned_prediction(self):
        blank = Attempt("Driver", (np.nan,) * 10, np.nan, (np.nan, np.nan), None)
        report = score_panel("close", [blank], lambda *args: self.fail("No launch"))
        self.assertEqual(report["spin"]["whiffs"], 1)
        self.assertEqual(report["whiffs_with_launch"], 0)
        self.assertIsNone(report["spin"]["candidate"]["return_rate"])
        triggered = Attempt(
            "Driver", (100, 10, 0) + (np.nan,) * 7, np.nan, (np.nan, np.nan), None
        )
        with self.assertRaisesRegex(ValueError, "nine"):
            infer(lambda *args: np.zeros((1, 8)), "close", [triggered])
