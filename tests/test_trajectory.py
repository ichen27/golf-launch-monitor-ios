import importlib.util
import unittest

import numpy as np

from flight import RADIUS
from vision.scene import FPS, Camera, Swing
from vision.trajectory_fit import measure
from vision.trajectory_score import interval, summarize

VISION = all(importlib.util.find_spec(k) for k in ("torch", "cv2"))


class TrajectoryTests(unittest.TestCase):
    def setUp(self):
        self.cam = Camera(
            np.array([-2.1, 1.4, 0.85]), np.array([0.3, 0, 0.4]), 900, readout=0.002
        )

    def test_static_distractor_and_no_ball(self):
        resting = [*self.cam.project([0, 0, RADIUS]), 0.98]
        extra = [*self.cam.project([0, 0.35, RADIUS]), 0.96]
        for d in ([], [extra], [resting, extra]):
            self.assertIsNone(measure(self.cam, [d] * 21)[1])

    def test_moving_club_with_ball_still_present(self):
        ball = [*self.cam.project([0, 0, RADIUS]), 0.98]
        clip = [[ball] for _ in range(21)]
        for i in range(7, 21):
            clip[i].append(
                [*self.cam.project([(i - 6) * 0.09, 0, RADIUS + 0.02 * (i - 6)]), 0.97]
            )
        track, estimate = measure(self.cam, clip)
        self.assertEqual(track, [])
        self.assertIsNone(estimate)

    def test_delayed_recovery_without_impact_label(self):
        swing = Swing([69, 25, 3, 3900, 0])
        frames = []
        for i in range(21):
            t = (i - 5.7) / FPS
            now = t
            for _ in range(5):
                u, v, d = self.cam.project(swing.pose(now)[0])
                now = t + self.cam.readout * ((v + 0.5) / 540 - 0.5)
            frames.append([] if 5 <= i < 13 else [(u, v, d, 0.98)])
        track, est = measure(self.cam, frames)
        self.assertEqual(track[0][0], 13)
        self.assertIsNotNone(est)
        self.assertLess(abs(est[0] - 69), 3)
        self.assertLess(abs(est[1] - 25), 1.5)
        self.assertLess(abs(est[2] - 3), 1.5)
        self.assertLess(abs(est[3] - 5.7), 0.25)

    def test_recover_impact_after_occlusion_jitter(self):
        swing = Swing([101, 17, -6, 3000, 0])
        frames = []
        self.cam.readout = 0
        for i in range(19):
            u, v, d = self.cam.project(swing.pose((i - 7.7) / FPS)[0])
            if i == 7:
                u, v = u + 1.2, v - 1.2
            frames.append([[u, v, d, 0.97]])
        track, est = measure(self.cam, frames)
        self.assertIsNotNone(est)
        self.assertLess(track[0][0], est[3])
        np.testing.assert_allclose(est[:3], [101, 17, -6], atol=1)

    def test_low_shot_reaches_ground_within_burst(self):
        self.cam.readout = 0
        frames = []
        vz = 0.17
        vx = 3.8
        landing = 2 * vz / 9.80665
        for i in range(33):
            time = max(0, i - 6.4) / FPS
            roll = max(0, time - landing)
            x = vx * (time - roll - np.expm1(-2.88 * roll) / 2.88)
            z = RADIUS + max(0, vz * time - 4.903325 * time**2)
            frames.append([[*self.cam.project([x, 0, z]), 0.99]])
        _, est = measure(self.cam, frames)
        self.assertIsNotNone(est)
        np.testing.assert_allclose(est[:3], [8.51, 2.56, 0], atol=0.35)

    def test_denominators(self):
        r = summarize(
            [
                dict(kind="regulation", passed=True, long=False, error=[1, 0.3, 0.4]),
                dict(kind="regulation", passed=False, long=True, error=None),
                dict(kind="control", estimate=[100, 10, 1]),
                dict(kind="foam", points=6),
            ]
        )
        self.assertEqual(r["all"]["pass_rate"], 0.5)
        self.assertEqual(r["all"]["no_read"], 1)
        self.assertEqual(r["long"]["passed"], 0)
        self.assertEqual(r["foam_tracks"], 1)
        self.assertEqual(r["false_launches"], 1)
        self.assertIsNone(interval(0, 0))
        self.assertLess(interval(90, 100)[0], 0.9)


@unittest.skipUnless(VISION, "Requires vision dependencies")
class DetectorTests(unittest.TestCase):
    def test_disjoint_splits(self):
        from vision.trajectory_data import RANGES

        used = set()
        for start, n in RANGES.values():
            ids = set(range(start, start + n))
            self.assertTrue(used.isdisjoint(ids))
            used.update(ids)

    def test_detections_require_matching_frames(self):
        from vision.trajectory_precision import refine

        with self.assertRaisesRegex(ValueError, "length"):
            refine(None, [None, None], [[]], "cpu")

    def test_subpixel_decode(self):
        from vision.trajectory_detect import proposals

        h = np.zeros((5, 6, 4), np.float32)
        h[:, :, 0] = -10
        h[2, 4] = [10, 0.2, -0.1, 0.5]
        found = proposals(h)
        self.assertEqual(len(found), 1)
        np.testing.assert_allclose(found[0][:3], [33.5, 16.0, 14], atol=0.001)

    def test_dense_train_step(self):
        import torch

        from vision.trajectory_net import DenseBall, loss
        from vision.trajectory_precision import PrecisionNet

        x = torch.randint(256, (3, 40, 40, 6), dtype=torch.uint8)
        pred = DenseBall()(x)
        axis = torch.arange(10) * 8 + 0.5
        grid = torch.stack(torch.meshgrid(axis, axis, indexing="xy"), -1)
        y = torch.tensor([[40.0, 36, 11, 1], [26, 30, 10, 1], [30, 20, 14, 0]])
        err = loss(pred, y, grid)
        err.backward()
        self.assertTrue(torch.isfinite(err))
        delta, scale = PrecisionNet()(x[:, :32, :32])
        self.assertEqual(tuple(delta.shape), (3, 3))
        self.assertTrue((scale.exp() > 0).all())
