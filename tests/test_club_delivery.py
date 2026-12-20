import unittest

import numpy as np

from vision.club_delivery import measure
from vision.video_club_assets import _face


class DeliveryTests(unittest.TestCase):
    def setUp(self):
        center, basis = _face("7i", False)
        corners = np.array([[-40, -20], [40, -20], [40, 30], [-40, 30]]) / 1000
        self.vertices = center + corners @ basis[1:]
        self.vertices = np.vstack((self.vertices, center - 0.014 * basis[0]))
        self.frames = np.tile(np.eye(4), (3, 1, 1))
        self.frames[:, :3, :3] = basis.T
        self.frames[:, 3, :3] = np.outer([-1, 0, 1], [27, -2, -1]) / 240
        self.radius = 0.021335
        self.ball = center @ basis.T + [self.radius, -0.007, 0.004]

    def measure(self):
        return measure(self.vertices, self.frames, self.ball, self.radius, 240)

    def test_signed_contact(self):
        result = self.measure()
        self.assertAlmostEqual(result["toe_mm"], 7)
        self.assertAlmostEqual(result["high_mm"], 4)
        self.assertAlmostEqual(result["face_deg"], 0)
        self.assertAlmostEqual(result["dynamic_loft_deg"], 0)
        self.assertAlmostEqual(result["club_speed_mps"], np.sqrt(734))
        self.assertAlmostEqual(result["path_deg"], np.rad2deg(np.arctan2(2, 27)))
        self.assertAlmostEqual(
            result["attack_deg"], np.rad2deg(np.arctan2(-1, np.sqrt(733)))
        )
        self.assertAlmostEqual(result["contact_residual_mm"], 0)

    def test_off_face_and_gap_are_misses(self):
        for delta in ([0, 0.08, 0], [0.002, 0, 0]):
            self.ball += delta
            with self.assertRaisesRegex(ValueError, "tangent"):
                self.measure()
            self.ball -= delta

    def test_moving_away(self):
        self.frames = self.frames[::-1]
        with self.assertRaisesRegex(ValueError, "approaching"):
            self.measure()

    def test_angular_motion_is_included(self):
        center = self.measure()["contact_world_m"]
        for frame, angle in zip(self.frames, [-0.02, 0, 0.02]):
            c, s = np.cos(angle), np.sin(angle)
            frame[:3, :3] = frame[:3, :3] @ np.array([[c, s, 0], [-s, c, 0], [0, 0, 1]])
        v = self.measure()["club_velocity_world_mps"]
        expected = [27, -2, -1] + 240 * np.sin(0.02) * np.array(
            [-center[1], center[0], 0]
        )
        np.testing.assert_allclose(v, expected)
