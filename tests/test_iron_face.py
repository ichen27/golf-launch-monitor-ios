import unittest
from importlib.util import find_spec

import numpy as np

from vision.club_pose import project, setup
from vision.contrast import BurstCamera
from vision.iron_face import _solve, refine


class IronFaceTest(unittest.TestCase):
    def setUp(self):
        up = np.array([0, 0.96, -0.28])
        forward = np.array([0.28, 0.28 * 0.96, 0.96**2])
        self.camera = BurstCamera(
            690, np.array([forward, np.cross(up, forward), up]), 0.9, 0
        )
        self.ball = np.array([479.5, 320.5])
        self.times = np.arange(-5, 6) / 240
        self.origin = np.array([530, 340])
        self.launch = [98, 17, 2]
        self.delivery = dict(
            club="7 Iron",
            clubSpeed=78,
            attack=-3,
            face=1,
            path=-1,
            dynamicLoft=21,
            side=0,
            height=0,
        )
        self.images = np.full((len(self.times), 540, 920), 140, np.uint8)

    def estimate(self):
        return refine(
            self.camera,
            self.ball,
            self.images,
            self.times,
            self.origin,
            self.launch,
            self.delivery,
        )

    def test_reject_missing_or_unordered(self):
        self.times[0] = 0
        with self.assertRaises(ValueError):
            self.estimate()
        self.times = np.arange(-5, 6) / 240
        self.launch[2] = np.nan
        with self.assertRaises(ValueError):
            self.estimate()
        self.launch[2] = 0
        self.delivery["club"] = "Driver"
        with self.assertRaises(ValueError):
            self.estimate()

    def test_no_evidence_on_departure(self):
        self.times = np.arange(-10, 1) / 240
        self.assertIsNone(self.estimate())

    def test_drift_separation(self):
        t = self.times
        jac = np.tile([[1.0, 0.0], [0.0, -1.0]], (len(t), 5, 1))
        truth = np.array([3.0, -4.0])
        delta = (
            truth
            + np.minimum(t[:, None], 0) * [40, -80]
            + np.maximum(t[:, None], 0) * [-60, 50]
        )
        r = np.einsum("tjk,tk->tj", jac, delta)
        shift, scale = _solve(t, jac, r, np.ones_like(r))
        np.testing.assert_allclose(shift, truth, atol=0.2)
        self.assertTrue(np.all((scale > 0) & (scale < 3.0)))

    @unittest.skipUnless(find_spec("cv2"), "requires vision dependencies")
    def test_moving_contour_offsets(self):
        import cv2

        ctx = setup(
            self.camera, self.ball, self.launch, self.delivery["clubSpeed"], False
        )
        q = ctx.prior.copy()
        q[:8] = [0.005, -0.005, 1, 21, 0, 78, -3, -1]
        points = project(self.camera, ctx, self.times, q) - self.origin
        for frame, uv in zip(self.images, points, strict=True):
            contour = cv2.convexHull(uv[ctx.part <= 1].round().astype(np.int32))
            cv2.fillConvexPoly(frame, contour, 20)
        row = self.estimate()
        self.assertIsNotNone(row)
        self.assertGreater(row["side"], 0)
        self.assertLess(row["height"], 0)
        self.assertGreaterEqual(row["frames"], 4)
        self.images[self.times > 0] = 140
        self.assertIsNone(self.estimate())
        self.images[:] = 140
        self.assertIsNone(self.estimate())
