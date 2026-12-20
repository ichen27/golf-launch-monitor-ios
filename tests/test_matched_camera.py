"""Synthetic checks of the portrait ball-centred view estimator."""

import unittest

import numpy as np

from vision.matched_camera import (
    BALL_RADIUS,
    apparent_diameter,
    camera,
    fit,
    ground,
    project,
    rays,
)
from vision.omni_stage import camera_transform


class MatchedCameraTests(unittest.TestCase):
    def setUp(self):
        self.size = [540, 960]
        self.ball = [395, 775]
        self.c = camera(self.size, self.ball, [0.05, 0.06, -0.01], 720, 2.85)
        self.landmarks = [
            [0, -0.6, 1.6],
            [0, -0.28, 0.84],
            [0.2, -0.8, 0.06],
            [-0.24, -0.8, 0.06],
        ]
        self.marks = [[xyz, project(self.c, xyz), 1] for xyz in self.landmarks]
        self.edges = []
        for axis, a, b in [
            (0, [-0.6, 0, 0], [0.65, 0, 0]),
            (0, [-0.6, -0.85, 0], [0.65, -0.85, 0]),
            (1, [0.65, -0.85, 0], [0.65, 0, 0]),
        ]:
            self.edges.append([axis, *project(self.c, [a, b]), 1.0])
        self.diameter = apparent_diameter(self.size, self.ball, 720, 2.85)
        self.inputs = dict(
            size=self.size,
            ball=self.ball,
            diameter=self.diameter,
            marks=self.marks,
            edges=self.edges,
        )

    def test_known_view_from_mat_and_pose(self):
        fitted = fit(**self.inputs)
        np.testing.assert_allclose(fitted["eye"], self.c["eye"], atol=0.01)
        self.assertAlmostEqual(fitted["focal"], 720, delta=2)
        np.testing.assert_allclose(
            project(fitted, self.landmarks), project(self.c, self.landmarks), atol=0.35
        )
        np.testing.assert_allclose(project(fitted, [0, 0, BALL_RADIUS]), self.ball)
        self.assertAlmostEqual(np.linalg.det(fitted["matrix"]), 1)

    def test_floor_intersection_and_usd_for_both_aspects(self):
        pts = np.array([[-0.15, 0.25, 0], [0.32, 0.1, 0], [0, 0, 0]])
        for width in (540, 720):
            c = camera([width, 960], self.ball, [-0.13, 0.03, 0.044], 650, 2.7)
            uv = project(c, pts)
            np.testing.assert_allclose(ground(c, uv), pts, atol=1e-12)
            matrix = camera_transform(c)
            local = (pts * [1, -1, 1] - matrix[3, :3]) @ matrix[:3, :3].T
            check = local[:, :2] / (-local[:, 2:]) * [650, -650] + [
                (width - 1) / 2,
                479.5,
            ]
            np.testing.assert_allclose(uv, check)
            self.assertAlmostEqual(np.linalg.det(matrix[:3, :3]), 1)

    def test_scale_and_horizon(self):
        centre = [269.5, 479.5]
        d = apparent_diameter(self.size, centre, 720, 2.85)
        self.assertAlmostEqual(d, 2 * BALL_RADIUS * 720 / 2.85)
        self.assertGreater(self.diameter, d)
        self.assertAlmostEqual(rays(self.ball, self.size, 720)[2], 1.0)
        with self.assertRaisesRegex(ValueError, "ground"):
            ground(self.c, [72, 18])
        with self.assertRaisesRegex(ValueError, "front"):
            project(self.c, [-9, 0, 0])

    def test_decline_degenerate_landmarks(self):
        for changed in [
            dict(ball=[-1, 100]),
            dict(size=[960, 540]),
            dict(diameter=np.nan),
            dict(marks=[]),
            dict(edges=[]),
            dict(focal_prior=0),
            dict(marks=[[[0, 0, 0], [70, 80], [2, 0]]]),
            dict(edges=[[2, [0, 3], [2, 7], 1]]),
            dict(edges=[[0, [2, 7], [2, 7], 1]]),
        ]:
            with self.subTest(changed=changed), self.assertRaises(ValueError):
                fit(**dict(self.inputs, **changed))
