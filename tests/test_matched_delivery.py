"""Synthetic checks of paired capture timing, setup measurements and labels."""

import unittest

import numpy as np

from vision.matched_capture import schedule
from vision.matched_export import validate
from vision.matched_measure import appearance, foot_error
from vision.matched_reference import window
from vision.range_labels import project
from vision.swing_stage import ball_position


class MatchedDeliveryTests(unittest.TestCase):
    def setUp(self):
        self.shot = dict(fps=240, impact=375)
        self.camera = dict(
            width=540, height=960, eye=[0, 0, 0], matrix=np.eye(3).tolist(), focal=500
        )

    def test_measures_distance_per_foot_landmark(self):
        landmarks = [([0, 0, 1], [272.5, 483.5], 1)] * 4
        self.assertAlmostEqual(foot_error(self.camera, landmarks), 5)
        with self.assertRaises(ValueError):
            foot_error(self.camera, landmarks[:2])

    def test_ball_stays_in_the_scene_after_the_impact_window(self):
        shot = dict(self.shot, ball_m=[0, 0.021335, 0], velocity_mps=[36, 12, 2])
        last = shot["impact"] + 160
        self.assertIsNone(ball_position(shot, last))
        np.testing.assert_allclose(
            ball_position(shot, last, flight_seconds=None),
            [24, 0.021335 + 8 - 4.905 * 4 / 9, 4 / 3],
        )
        for key in [0, shot["impact"], shot["impact"] + 12]:
            np.testing.assert_array_equal(
                ball_position(shot, key), ball_position(shot, key, flight_seconds=None)
            )

    def test_dual_clock_includes_contact_and_centred_exposures(self):
        frames = list(schedule(self.shot, "dusk"))
        self.assertEqual(len(frames), 86)
        for fps, keys, hit, exposure in [
            (30, range(55, 536, 8), 40, 5),
            (240, range(363, 388), 12, 1),
        ]:
            group = [r for r in frames if r["fps"] == fps]
            self.assertEqual([r["key"] for r in group], list(keys))
            self.assertEqual([r["index"] for r in group], list(range(len(keys))))
            self.assertEqual(group[hit]["key"], self.shot["impact"])
            for r in group:
                self.assertEqual(r["exposure_ms"], exposure)
                t = np.array(r["times"])
                self.assertAlmostEqual(t.mean(), r["key"])
                np.testing.assert_allclose(np.diff(t), exposure * 0.24 / len(t))
                self.assertLess(max(abs(t - r["key"])), exposure * 0.12)
        self.assertEqual(len(frames[40]["times"]), 8)
        self.assertEqual(len(frames[-1]["times"]), 4)

    def test_probe_keeps_source_indices_and_rejects_invalid_shots(self):
        probe = list(schedule(self.shot, "daylight", probe=True))
        self.assertEqual([r["index"] for r in probe], [0, 31, 38, 40, 41, 50])
        self.assertTrue(all(r["fps"] == 30 for r in probe))
        for change in [
            dict(fps=30),
            dict(impact=320),
            dict(impact=432),
            dict(impact=float("nan")),
        ]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                list(schedule(dict(self.shot, **change), "daylight"))
        with self.assertRaises(ValueError):
            list(schedule(self.shot, "unknown"))

    def test_validate_rejects_incomplete_or_mismatched_captures(self):
        frames = list(schedule(self.shot, "daylight"))
        info = dict(
            camera=self.camera,
            shot=self.shot,
            style="daylight",
            frames=frames,
            flight_end_key=592,
        )
        validate(info, self.camera, self.shot, "daylight")
        for change in [
            dict(flight_end_key=352),
            dict(camera=dict(self.camera, focal=510)),
            dict(shot=dict(self.shot, impact=376)),
            dict(style="dusk"),
            dict(frames=frames[:-1]),
            dict(frames=[dict(frames[0], times=[55]), *frames[1:]]),
        ]:
            with self.assertRaises(ValueError):
                validate(dict(info, **change), self.camera, self.shot, "daylight")

    def test_nearest_real_pts_keeps_drift_relative_to_hit(self):
        times = 2.5 + np.arange(100) * 1001 / 30000
        selected, residual = window(times, times[50] - 0.01)
        np.testing.assert_array_equal(selected, times[10:71])
        np.testing.assert_allclose(residual, np.arange(-40, 21) / 30000, atol=1e-12)

    def test_incomplete_skipped_duplicate_and_drifting_pts_fail(self):
        times = np.arange(100) / 30
        for pts, marker in [
            (times, times[39]),
            (times, times[80]),
            (times, np.nan),
            (times[::-1], times[50]),
            (np.delete(times, 60), times[50]),
            (np.insert(times, 54, times[54]), times[50]),
            (times * 1.02, times[50] * 1.02),
        ]:
            with self.subTest(marker=marker), self.assertRaises(ValueError):
                window(pts, marker)

    def test_white_and_yellow_ball_area_ignores_one_occlusion(self):
        y, x = np.indices((100, 120))
        disk = (x - 63) ** 2 + (y - 48) ** 2 <= 25
        for yellow in [True, False]:
            rgb = np.full((5, 100, 120, 3), [30, 90, 40], dtype=np.uint8)
            rgb[:4, disk] = [245, 240, 15 if yellow else 235]
            value = appearance(rgb, [61, 49], yellow)
            self.assertEqual((value["u"], value["v"]), (63, 48))
            self.assertAlmostEqual(value["diameter_px"], 2 * np.sqrt(81 / np.pi))
            self.assertEqual(value["mat_rgb"], [30, 90, 40])
            self.assertEqual((value["coverage"], value["observations"]), (4, 5))

    def test_rejects_low_contrast_clipped_and_oversized_patches(self):
        frames = np.zeros((3, 100, 100, 3), np.uint8)
        with self.assertRaisesRegex(ValueError, "contrast"):
            appearance(frames, [50, 50], False)
        with self.assertRaisesRegex(ValueError, "interior"):
            appearance(frames, [39, 50], False)
        frames[:, 38:62, 38:62] = 255
        with self.assertRaisesRegex(ValueError, "coverage"):
            appearance(frames, [50, 50], False)

    def test_portrait_pixel_centres_depth_and_offscreen_labels(self):
        for width in [540, 720]:
            camera = dict(self.camera, width=width)
            xy, depth = project(camera, [[0, 0, 1], [2, 1, 2]])
            cx = (width - 1) / 2
            np.testing.assert_allclose(xy, [[cx, 479.5], [cx + 500, 229.5]])
            np.testing.assert_array_equal(depth, [1, 2])
        with self.assertRaises(ValueError):
            project(self.camera, [0, 0, -1])
        with self.assertRaises(ValueError):
            project(dict(self.camera, width=600), [0, 0, 1])
