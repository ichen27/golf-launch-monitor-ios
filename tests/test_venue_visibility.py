import unittest
from importlib.util import find_spec

import numpy as np

from vision.venue_visibility import (
    ALBEDO,
    controlled,
    expose,
    measure,
    paired,
    sphere_coverage,
    summarize,
)


class VisibilityTests(unittest.TestCase):
    def test_exposure_changes_the_entire_signal_and_adds_noise(self):
        luma = np.full((25, 50), 180, dtype=np.uint8)
        day = expose(luma, 1.0, np.random.default_rng(31), 3)
        dim = expose(luma, 0.25, np.random.default_rng(31), 3)
        self.assertGreater(day.std(), 0)
        self.assertGreater(dim.std(), 0)
        self.assertAlmostEqual(day.mean(), 180, delta=1)
        self.assertAlmostEqual(dim.mean(), 95, delta=1)
        np.testing.assert_array_equal(
            dim, expose(luma, 0.25, np.random.default_rng(31), 3)
        )

    def test_unmodified_centre_and_independent_control_readings(self):
        frame = np.full((25, 145), 100, dtype=np.uint8)
        frame[12, 72] = 180
        frame[12, 72 - 16] = 70
        original = frame.copy()
        report = paired(frame, np.array([72, 12]), 0.4, np.random.default_rng(4))
        self.assertAlmostEqual(report["original"]["contrast"], 80)
        self.assertEqual(report["original"]["control_hits"], 1)
        self.assertEqual(report["original"]["control_trials"], 24)
        self.assertEqual(report["original"]["hit_fraction"], 1)
        np.testing.assert_array_equal(frame, original)
        with self.assertRaises(ValueError):
            paired(frame, np.array([10, 12]), 1.0, np.random.default_rng(4))

    def test_robust_noise_uses_only_alternate_calibration_sites(self):
        patches = np.full((1, 49, 25, 25), 120.0)
        patches[0, 0, 12, 12] += 10
        patches[0, 2::2, 12, 12] += 40
        self.assertEqual(measure(patches, 0, 0, 0.4)["hit_fraction"], 1)
        patches[0, 1::4, 12, 12] += 5
        patches[0, 3::4, 12, 12] -= 5
        self.assertEqual(measure(patches, 0, 0, 0.4)["hit_fraction"], 0)

    def test_occlusion_breaks_the_run_without_dropping_the_frame(self):
        rows = [
            dict(
                ms=ms,
                club_overlap=overlap,
                signal=dict(hit_fraction=fraction, control_hits=1, control_trials=24),
            )
            for ms, overlap, fraction in [
                (33, False, 1),
                (67, True, 1),
                (500, False, 0.5),
                (533, False, 0.75),
            ]
        ]
        summary = summarize(rows, "signal")
        self.assertEqual(summary["frames"], 4)
        self.assertEqual(summary["hits"], 2)
        self.assertEqual(summary["continuous_from_launch_ms"], 33)
        self.assertEqual(summary["late_frames"], 2)
        self.assertEqual(summary["late_hits"], 1)
        self.assertEqual(summary["control_hits"], 4)
        self.assertEqual(summary["control_trials"], 96)

    def test_projected_area_and_shutter_integral(self):
        path = np.array([[-1.2, 0.08], [0.0, -0.24], [1.2, 0.31]])
        for radius in (0.39, 3.7):
            alpha, light = sphere_coverage(path, np.full(len(path), radius))
            self.assertAlmostEqual(alpha.sum(), np.pi * radius**2, delta=0.04)
            self.assertTrue((light >= 0).all())
            self.assertTrue((light <= ALBEDO * alpha).all())
            self.assertLessEqual(alpha.max(), 1)
        with self.assertRaises(ValueError):
            sphere_coverage(path, np.array([7.8, 7.8, 7.8]))

    @unittest.skipUnless(find_spec("cv2"), "Requires OpenCV")
    def test_separate_lighting_keeps_background_unchanged(self):
        image = np.full((25, 145), 210, dtype=np.uint8)
        path = np.tile([72.33, 12.1], (5, 1))
        result = controlled(image, path, np.full(5, 0.5), np.random.default_rng(51))
        self.assertEqual(result["lit"]["hit_fraction"], 1)
        self.assertLess(result["dim_blank"]["hit_fraction"], 0.25)
        self.assertGreater(result["lit"]["contrast"], result["dim"]["contrast"])
        self.assertTrue((image == 210).all())
