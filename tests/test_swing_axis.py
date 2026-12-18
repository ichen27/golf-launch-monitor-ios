import unittest

import numpy as np

from vision.swing_axis import RADIUS, ball_center, landmarks, shaft_frame, solve
from vision.swing_fingers import CORE_MM, WRISTS_MM, frame, layout
from vision.swing_grip import hands


class AxisTests(unittest.TestCase):
    def setUp(self):
        self.t = np.arange(-324, 269) / 240

    def test_release_has_orthonormal_continuous_axes_and_ordered_events(self):
        r, degrees = shaft_frame(self.t)
        self.assertTrue(np.allclose(r @ r.transpose(0, 2, 1), np.eye(3)))
        np.testing.assert_allclose(np.linalg.det(r), 1)
        self.assertLess(np.linalg.norm(np.diff(r, axis=0), axis=(1, 2)).max(), 0.3)
        p = np.zeros((len(r), 21, 3))
        p[:, 8, 1] = np.interp(
            self.t,
            [-1.35, -0.6, -0.31, -0.16, 0, 0.23, 0.65],
            [-0.6, 0, 0.4, 0, -0.6, 0, 0.4],
        )
        events = landmarks(self.t, p, r, degrees)
        self.assertEqual(events["P7"], 324)
        self.assertTrue(np.all(np.diff(list(events.values())) > 0))
        self.assertLess(abs(self.t[events["P4"]] + 0.3), 0.02)
        for k in ["P2", "P6", "P8"]:
            self.assertLess(abs(r[events[k], 1, 2]), 0.04)

    def test_face_on_shaft_matches_takeaway_and_wraps_past_the_player(self):
        axes, phase = shaft_frame(self.t)
        shaft = -axes[:, :, 2]
        # A single camera constrains the projection, not depth. Match broad
        # windows around the recorded frames rather than exact spline knots.
        angle = np.rad2deg(np.arctan2(shaft[:, 1], shaft[:, 0])) % 360
        for ms, expected in [
            (-867, 151),
            (-300, 45),
            (400, 180),
            (567, 270),
            (800, 347),
            (1100, 351),
        ]:
            k = np.argmin(abs(self.t - ms / 1000))
            self.assertAlmostEqual(angle[k], expected, delta=8)
        self.assertGreater(phase[-1], 390)
        self.assertLess(shaft[-1, 1], 0)
        self.assertGreater(shaft[-1, 0], 0.5)

    def test_contact_is_tangent_to_face_and_ground(self):
        v = np.array([0.91, 0.38, 0.03])
        n = v / np.linalg.norm(v)
        face = np.array([0, 0.012, 0.71])
        ball = ball_center(face, n)
        self.assertAlmostEqual(ball[1], RADIUS)
        self.assertAlmostEqual((ball - face) @ n, RADIUS)
        self.assertGreater(ball[0], face[0])

    def test_wrong_clock_rejected(self):
        with self.assertRaisesRegex(ValueError, "240 Hz"):
            solve(2 * self.t, np.ones((len(self.t), 21, 3)), np.ones((20, 3)))


class FingerTests(unittest.TestCase):
    def test_handedness_and_link_vectors(self):
        f = frame()
        names = f["names"]
        parent = np.array(f["parents"])
        p = np.array(f["xyz_m"])
        self.assertEqual(len(set(names)), 50)
        np.testing.assert_allclose(p[parent == -1], WRISTS_MM * 0.001)
        self.assertEqual(names.count("LeftThumbIP"), 1)
        idx = np.array(f["child"])
        self.assertEqual(len(idx), 48)
        np.testing.assert_allclose(
            np.array(f["unit_vector"]) * np.array(f["length_m"])[:, None],
            p[idx] - p[parent[idx]],
            atol=1e-9,
        )
        # A mirrored grip passes the wrist test but reverses thumb and fingers.
        for side in ["Left", "Right"]:
            self.assertLess(p[names.index(side + "ThumbTip"), 1], 0)
            self.assertGreater(p[names.index(side + "IndexDIP"), 1], 0)
        small = p[names.index("RightLittleDIP")]
        index = p[names.index("LeftIndexDIP")]
        middle = p[names.index("LeftMiddleDIP")]
        self.assertTrue(index[2] < small[2] < middle[2])
        self.assertGreater(small[1], max(index[1], middle[1]))

    def test_all_inspection_poses_keep_lengths_and_clear_handle(self):
        f = frame()
        poses = np.array(f["open_xyz_m"]) * 1000
        np.testing.assert_allclose(poses[0], layout()[3], atol=1e-5)
        parent = np.array(f["parents"])
        idx = np.array(f["child"])
        base = poses[:, parent[idx]]
        ray = poses[:, idx] - base
        lengths = np.linalg.norm(ray, axis=2)
        self.assertLess(np.ptp(lengths, axis=0).max(), 0.00001)
        # Closest point on each continuous segment, including inner bends.
        b = base[:, :, :2]
        d = ray[:, :, :2]
        u = np.clip(-(b * d).sum(2) / (d * d).sum(2), 0, 1)
        self.assertGreater(
            np.min(np.linalg.norm(b + d * u[:, :, None], axis=2)) - CORE_MM, 7
        )
        tips = np.array(f["role"]) == "tip"
        self.assertGreater(
            np.linalg.norm(poses[0, tips] - poses[-1, tips], axis=1).min(), 25
        )

    def test_sculpt_follows_the_same_joint_axes(self):
        _, _, _, p, _ = layout()
        for side, group in enumerate(hands()):
            for digit, path in enumerate(group[:5]):
                j = 25 * side + (1 if digit == 0 else 6 + (digit - 1) * 5)
                centers = path[[0, 4, 9, 14]].mean(1)
                np.testing.assert_allclose(centers, p[j : j + 4], atol=1e-8)


class PelvisTests(unittest.TestCase):
    def test_forward_bend_preserves_yaw_through_the_full_finish(self):
        from vision.swing_axis import torso, turn

        t = np.arange(-324, 269) / 240.0
        samples = np.zeros((len(t), 21, 3))
        yaw = np.deg2rad(
            np.interp(
                t,
                [-1.35, -1.25, -0.55, -0.42, -0.08, 0.08, 0.48, 0.78],
                [0, 0, -53, -53, 49, 49, 137, 137],
            )
        )
        samples[:, 13, 0] = np.cos(yaw) * 0.2
        samples[:, 13, 2] = -np.sin(yaw) * 0.2
        samples[:, 6, 0] = 0.39
        _, world = torso(t, samples)
        hips = turn(world[:, 0, :, 0])
        self.assertAlmostEqual(hips[210], -53, delta=0.2)
        self.assertAlmostEqual(hips[324], 49, delta=0.2)
        self.assertAlmostEqual(hips[-1], 137, delta=0.2)
