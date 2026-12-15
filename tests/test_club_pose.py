import unittest
from dataclasses import replace
from importlib.util import find_spec

import numpy as np
from scipy.spatial.transform import Rotation

from flight import RADIUS
from vision.club_pose import fit, forward, project, setup
from vision.contrast import BurstCamera


class ClubPoseTests(unittest.TestCase):
    def setUp(self):
        pitch = np.radians(20)
        up = np.array([0, np.cos(pitch), -np.sin(pitch)])
        aim = np.array([0, np.sin(pitch), np.cos(pitch)])
        across = np.cross(up, aim)
        yaw = np.radians(30)
        self.cam = BurstCamera(
            690,
            np.stack(
                (
                    aim * np.cos(yaw) + across * np.sin(yaw),
                    across * np.cos(yaw) - aim * np.sin(yaw),
                    up,
                )
            ),
            0.9,
            0.004,
        )
        self.ball = [479.5, 269.5]
        self.launch = [108, 20, 1]
        self.ctx = setup(self.cam, self.ball, self.launch, 84, False)
        self.t = np.arange(-4, 5) / 240
        self.origin = np.array([500, 250])

    def test_contact_anchor_and_positive_toe_offset(self):
        q = self.ctx.prior.copy()
        q[:2] = [0.015, -0.006]
        q[4] = 8
        # Extend the landmark set to include the ball center at impact.
        ctx = self.ctx._replace(points=np.array([[RADIUS, *q[:2]], [0, 0, 0]]))
        pix = forward(self.cam, ctx, np.array([0.0]), q)
        np.testing.assert_allclose(pix[0, 0], [959.5, 539.5])
        center = (
            ctx.ball
            - Rotation.from_euler("ZYX", [q[2], -q[3], q[4]], degrees=True).apply(
                [RADIUS, *q[:2]]
            )
            @ self.cam.rotation
        )
        np.testing.assert_allclose(
            pix[0, 1], center[:2] / center[2] * [1380, -1380] + [959.5, 539.5]
        )

    def test_readout_tracks_each_landmark_even_across_impact(self):
        q = self.ctx.prior.copy()
        q[11:14] = [7, -11, 23]
        ts = np.array([-0.012, -0.00008, 0.00012, 0.011])
        for duration in [-0.004, 0, 0.004]:
            cam = replace(self.cam, readout=duration)
            result = project(cam, self.ctx, ts, q)
            for k in [0, 22, 48, len(self.ctx.points) - 1]:
                t = ts.copy()
                for _ in range(8):
                    uv = forward(cam, self.ctx, t, q)[:, k]
                    t = ts + duration * ((uv[:, 1] + 0.5) / 1080 - 0.5)
                np.testing.assert_allclose(result[:, k], uv, atol=0.04)

    @unittest.skipUnless(find_spec("cv2"), "requires vision dependencies")
    def test_requires_motion_on_both_sides(self):
        import cv2

        images = np.full((9, 560, 920), 115, np.uint8)
        bg = images.copy()
        pix = project(self.cam, self.ctx, self.t, self.ctx.prior) - self.origin
        for im, points in zip(images, np.rint(pix).astype(np.int32)):
            for part, color, r in [
                (2, 30, 7),
                (3, 37, 4),
                (4, 25, 4),
                (1, 38, 3),
                (0, 251, 3),
            ]:
                for pt in points[self.ctx.part == part]:
                    cv2.circle(im, tuple(pt), r, color, -1)

        def run(im, seconds=self.t, **kwargs):
            return fit(
                self.cam,
                self.ball,
                im,
                seconds,
                self.origin,
                self.launch,
                84,
                False,
                **kwargs,
            )

        pose = run(images)
        self.assertIsNotNone(pose)
        self.assertLess(abs(pose.parameters[0]), 0.006)
        self.assertIsNone(run(bg))
        self.assertIsNone(run(images[:5], self.t[:5]))
        for mask in [self.t < 0, self.t > 0]:
            single = images.copy()
            single[mask] = bg[mask]
            self.assertIsNone(run(single))
        with self.assertRaises(ValueError):
            run(images, self.t[::-1])
        with self.assertRaises(ValueError):
            run(images, scale=0)
        with self.assertRaises(ValueError):
            run(images, only=[])
        with self.assertRaises(ValueError):
            run(images, difference="false")
        with self.assertRaisesRegex(ValueError, "crop"):
            run(images[:, :, :320])
