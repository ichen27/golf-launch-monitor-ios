"""Numerical checks for constrained swings and source image comparison."""

import unittest

import numpy as np
from scipy.spatial.transform import Rotation

from vision.video_club_projection import errors, paired_marks, project
from vision.video_club_refine import (
    fit_spans,
    smooth_hinge,
    smooth_samples,
    smooth_twist,
)

VIEW = dict(
    right=[1, 0, 0],
    up=[0, 1, 0],
    toward=[0, 0, 1],
    scale=100,
    center=[280.0, 310.0],
    crop_center=[320.0, 300.0],
    side_px=600,
    distance_m=10.0,
)


class SmoothMotion(unittest.TestCase):
    def test_temporal_penalty_respects_moving_pins(self):
        x = np.arange(10.0)
        samples = np.column_stack([x, x % 2, x**2])
        fixed = (x < 2) | (x == 7)
        out = smooth_samples(samples, fixed, 2.0)
        np.testing.assert_allclose(out[fixed], samples[fixed], atol=1e-12)
        np.testing.assert_allclose(out[:, 0], x, atol=1e-12)
        self.assertLess(
            np.linalg.norm(np.diff(out, 2, axis=0)),
            np.linalg.norm(np.diff(samples, 2, axis=0)),
        )
        for mask, strength in ((fixed[:-1], 1.0), (fixed, -1.0), (fixed, np.nan)):
            with self.assertRaises(ValueError):
                smooth_samples(samples, mask, strength)

    def test_twist_crosses_wrap_with_shaft_and_pins_intact(self):
        # Sweep shaft forward and back while the shaft roll crosses 180 degrees.
        motion = Rotation.from_euler("y", [0, 10, 20, 12, 4], degrees=True)
        frames = (
            motion
            * Rotation.from_euler("z", [160, 169, -163, -179, -160], degrees=True)
        ).as_matrix()
        mask = np.array([True, False, True, False, False])
        out = smooth_twist(frames, mask, 2.0)
        np.testing.assert_allclose(out[mask], frames[mask], atol=1e-12)
        np.testing.assert_allclose(out[:, :, 2], frames[:, :, 2], atol=1e-12)
        np.testing.assert_allclose(np.linalg.det(out), 1.0)
        local = motion.inv() * Rotation.from_matrix(out)
        phase = np.unwrap(local.as_rotvec()[:, 2])
        self.assertLess(abs(np.diff(phase)).max(), np.deg2rad(26))
        with self.assertRaisesRegex(ValueError, "Antipodal"):
            smooth_twist(
                Rotation.from_euler("x", [0, 180], degrees=True).as_matrix(),
                [True, False],
                1.0,
            )

    def test_hinge_swivel_preserves_both_endpoints(self):
        turn = Rotation.from_euler("x", [0.0, 0.06, 0.07, 1.55, 0.05, 0.04, 0.03])
        a, b, normal = [
            turn.apply(v)
            for v in ([0.25, 0.10, 0.0], [0.20, -0.10, 0.0], [0.0, 0.0, 1.0])
        ]
        x, y, n = smooth_hinge(a, b, normal, 2.0)
        np.testing.assert_allclose(x + y, a + b, atol=1e-12)
        for old, new in [(a, x), (b, y), (normal, n)]:
            np.testing.assert_allclose(
                np.linalg.norm(new, axis=1), np.linalg.norm(old, axis=1)
            )
        delta = np.linalg.norm(x - a, axis=1)
        self.assertGreater(delta[3], 0.04)
        self.assertLessEqual(delta.max(), 0.065)
        self.assertLess(
            np.linalg.norm(np.diff(x, axis=0)), np.linalg.norm(np.diff(a, axis=0))
        )

    def test_span_guard_setup_and_strike(self):
        axes = np.tile(np.eye(3), (10, 1, 1))
        rays = [
            dict(
                key=i,
                source="manual",
                dx=1.0,
                dy=0.0,
                hand_x=25.0,
                hand_y=0.0,
                head_x=95.0,
                head_y=0.0,
            )
            for i in range(10)
        ]
        for few in (rays[:5], rays[:7]):
            np.testing.assert_array_equal(fit_spans(axes, VIEW, few, 1.0, 6, 1), axes)
        out = fit_spans(axes, VIEW, rays, 1.0, 6, 1)
        np.testing.assert_allclose(out[[0, 1, 6]], axes[[0, 1, 6]], atol=1e-12)
        np.testing.assert_allclose(np.linalg.det(out), 1.0)
        self.assertGreater(-out[4, 0, 2], 0.5)
        self.assertLess(-out[4, 2, 2], 0.0)
        with self.assertRaises(ValueError):
            fit_spans(axes, dict(VIEW, scale=0.0), rays, 1.0, 6, 1)


class SourceProjection(unittest.TestCase):
    def test_off_axis_camera_and_depth(self):
        p = np.array([[1.0, 1.0, 0.0], [1.0, 1.0, 5.0]])
        np.testing.assert_allclose(
            project(p, VIEW, False), [[380.0, 210.0], [380.0, 210.0]]
        )
        np.testing.assert_allclose(
            project(p, VIEW, True), [[380.0, 210.0], [440.0, 120.0]]
        )
        with self.assertRaises(ValueError):
            project(np.array([[0, 0, 11.0]]), VIEW, True)

    def test_separate_head_and_direction_coverage(self):
        uv = np.array([[0.0, 0.0], [1.0, 0.0], [5.0, 4.0], [1.0, 2.0], [5.0, 6.0]])
        mark = dict(hand_x=3.0, hand_y=4.0, dx=0.0, dy=-1.0)
        line = errors(uv, mark)
        self.assertIsNone(line["head_px"])
        self.assertIsNone(line["groove_px"])
        self.assertEqual(line["grip_px"], 5.0)
        self.assertEqual(line["shaft_deg"], -90.0)
        head = errors(uv, dict(mark, head_x=3.0, head_y=4.0))
        self.assertEqual(head["head_px"], 0.0)
        self.assertEqual(head["groove_px"], 2.0)
        with self.assertRaises(ValueError):
            errors(np.zeros_like(uv), mark)

    def test_disallow_fit_reuse_and_duplicate_check_keys(self):
        samples = {"G001": [dict(key=7)]}
        others = {"G001": [dict(key=2)]}
        paired_marks(samples, [others, others])
        with self.assertRaisesRegex(ValueError, "overlap"):
            paired_marks(samples, [others, samples])
        with self.assertRaisesRegex(ValueError, "repeated"):
            paired_marks({"G001": [dict(key=7)] * 2}, [others])
