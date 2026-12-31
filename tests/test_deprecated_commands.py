"""Archived modules can supply helpers but cannot launch a legacy model."""

import runpy
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]

# Exercise standalone script execution too. Several of these launchers used
# to be copied alone to a render host without the rest of the vision package.
RETIRED = """
bag_flight benchmark_pack benchmark_render benchmark_run calibrate camera_study
club_approach clubnet color_scenes color_score color_train compare contact_replay
contact_sensitivity contact_transfer dataset detect dual_ball dual_data dual_features
dual_session dual_study engine_training engine_video field_demo field_render
field_timing field_train flight_field flight_study foam horizontal_views impact_views
indoor_replay indoor_samples indoor_study infer ios_dual ios_export ios_fixture
ios_practice ios_trajectory launch_latency launch_study lead_recovery markers
matched_capture matched_export matched_stage models/deprecated/foam
models/deprecated/fusion models/experimental/club_study models/experimental/clubnet
models/experimental/delivery_audit models/experimental/export_club
models/experimental/spinnet motion_data motion_frames motion_infer motion_study
multiview native_benchmark omni_comparison omni_cycles omni_ground_audit
omni_library_check omni_pathtrace omni_pilot omni_render omni_scenes paired_render
paired_spin_review placement portrait_boost portrait_club portrait_club_adapt
portrait_club_data portrait_club_delivery portrait_club_replay portrait_detector
portrait_detector_export portrait_export portrait_history portrait_native/run
portrait_optical_train portrait_residual portrait_stations portrait_training
pose_synthetic range_camera range_capture range_labels range_stage range_views
rear_height replay report room_blender rtx_ball rtx_ball_export rtx_control rtx_data
rtx_edition rtx_full_export rtx_joint rtx_measurement_export rtx_metrics rtx_register
rtx_replay_fixtures rtx_run rtx_setup rtx_shared rtx_temporal rtx_trigger_export
scale_data scale_score scale_study scale_train score shared_coreml shared_replay
shared_train shortlist shot_bundle shot_replays shot_scenes shot_score shot_train
spin_evidence spinnet stress strike_ball_ml strike_benchmark strike_club_ml
strike_delivery strike_location strike_optical_ml strike_panel strike_spin_trial
strike_twins swing_stage tee_capture tee_registration tee_score tee_study
temporal_cache temporal_capture temporal_data temporal_infer temporal_model
temporal_plan temporal_predict temporal_sequences temporal_stream temporal_train
trail_audit trail_fit trail_room trail_score trail_study trajectory trajectory_data
trajectory_detail trajectory_detect trajectory_net trajectory_precision transfer_study
view_replay whole_ball whole_swing
""".split()


class DeprecatedCommandsTests(unittest.TestCase):
    def test_standalone_launchers_stop_before_optional_imports_or_arguments(self):
        paths = [
            ROOT / (name + ".py")
            for name in ("analytics_export", "camera", "spin_transfer")
        ]
        paths += [ROOT / "vision" / (name + ".py") for name in RETIRED]
        for path in paths:
            with self.subTest(path=path.relative_to(ROOT)):
                with self.assertRaisesRegex(SystemExit, "Deprecated.*coupled-7i-1"):
                    runpy.run_path(str(path), run_name="__main__")

    def test_module_command_stops_and_archived_helpers_are_importable(self):
        command = subprocess.run(
            [sys.executable, "-S", "-m", "vision.dataset", "--help"],
            cwd=ROOT,
            capture_output=True,
            text=True,
        )
        self.assertNotEqual(command.returncode, 0)
        self.assertRegex(command.stderr, "Deprecated.*coupled-7i-1")
        from vision import flight_score, rtx_metrics

        self.assertIn("Deprecated archive", flight_score.__doc__)
        self.assertTrue(callable(flight_score.summary))
        with self.assertRaisesRegex(ValueError, "Deprecated.*rtx_metrics"):
            rtx_metrics.train(None)

    def test_retired_trainer_and_comparison_calls_stop_before_input(self):
        from vision import (
            bag_flight,
            coverage_report,
            dual_model,
            flight_field,
            flight_observations,
            flight_study,
            native_benchmark,
            rtx_control,
            rtx_register,
            shared_train,
            trail_study,
            transfer_detector,
        )
        from vision.models.deprecated import foam

        for function, count in (
            (bag_flight.train, 2),
            (coverage_report.compare_transfer, 1),
            (coverage_report.report, 1),
            (dual_model.train, 4),
            (flight_field.predict, 5),
            (flight_observations.fit, 1),
            (flight_study.train, 3),
            (native_benchmark.compare, 6),
            (rtx_control.train, 1),
            (rtx_register.train, 1),
            (shared_train.train, 3),
            (trail_study.fit, 1),
            (transfer_detector.learn, 2),
            (foam.train, 2),
        ):
            with self.subTest(module=function.__module__):
                with self.assertRaisesRegex(ValueError, "Deprecated.*coupled-7i-1"):
                    function(*([None] * count))

    def test_legacy_coverage_cannot_regenerate_examples_or_compare_weights(self):
        with tempfile.TemporaryDirectory() as folder:
            out = Path(folder) / "coverage"
            for option in ([], ["--compare-transfer", "legacy.json"]):
                with patch.object(sys, "argv", ["coverage_report", str(out), *option]):
                    with self.assertRaisesRegex(ValueError, "Deprecated.*foam"):
                        runpy.run_path(
                            str(ROOT / "vision/coverage_report.py"), run_name="__main__"
                        )
                self.assertFalse(out.exists())
