import unittest
from importlib.util import find_spec

import numpy as np

from vision.club_rotation import Edge, _arc, replay, rotation, track
from vision.contrast import BurstCamera
from vision.rotation_replay import _adjust, compare


class ClubRotationTests(unittest.TestCase):
    def test_separate_slopes_with_outliers_and_gaps(self):
        samples = [
            Edge(t / 1000, 0, 0, 3 + (0.25 if t < 0 else -0.75) * t, 12)
            for t in [-15, -7, -3, 3, 7, 11]
        ]
        samples.insert(3, Edge(-0.001, 0, 0, 34, 90))  # ball overlaps head
        samples.append(Edge(0.015, 0, 0, 21, 1))  # weak reflection
        cue = rotation(samples)
        self.assertAlmostEqual(cue.change, -1)
        self.assertAlmostEqual(cue.excess, -8)
        self.assertIsNone(rotation(samples[:5]))
        with self.assertRaises(ValueError):
            rotation(samples + [samples[-1]])
        samples[1] = Edge(-0.007, 0, 0, 32, 12)
        self.assertIsNone(rotation(samples))

    @unittest.skipUnless(find_spec("cv2"), "requires vision dependencies")
    def test_projection_and_cropped_moving_ridge(self):
        pitch = np.radians(20)
        up = np.array([0, np.cos(pitch), -np.sin(pitch)])
        forward = np.array([0, np.sin(pitch), np.cos(pitch)])
        camera = BurstCamera(
            700, np.stack((forward, np.cross(up, forward), up)), 0.9, 0
        )
        with self.assertRaisesRegex(ValueError, "undistorted"):
            replay(
                "unused.mov",
                dict(
                    focal=700,
                    rotation=camera.rotation,
                    height_above_tee=0.9,
                    readout=0,
                    k1=0.01,
                ),
            )
        ball = [479.5, 269.5]
        seconds = np.arange(-3, 4) / 240
        xy, scales, _ = _arc(camera, ball, seconds, 80, False)
        origin = np.array([745, 310])
        y, x = np.mgrid[:460, :440]
        background = np.full(x.shape, 85, np.uint8)
        images = []
        for t, (cx, cy), scale in zip(seconds, xy - origin, scales):
            dx = x - cx
            dy = y - cy
            theta = np.deg2rad(6 + t * 1000 * (0.25 if t < 0 else -0.75))
            stripe = (abs(dx * np.cos(theta) + dy * np.sin(theta)) < 0.035 * scale) & (
                abs(dy * np.cos(theta) - dx * np.sin(theta)) < 0.004 * scale
            )
            images.append(np.where(stripe, 245, background).astype(np.uint8))
        points = track(images, background, seconds, camera, ball, 80, origin=origin)
        self.assertEqual(len(points), 6)
        self.assertAlmostEqual(rotation(points).change, -1, delta=0.25)
        self.assertEqual(
            track(
                [background] * 7, background, seconds, camera, ball, 80, origin=origin
            ),
            [],
        )
        with self.assertRaises(ValueError):
            track(images, background, seconds[::-1], camera, ball, 80)


class RotationReplayTests(unittest.TestCase):
    def test_residuals_and_missing_data(self):
        cue = np.random.default_rng(200).normal(size=(75, 4))
        base = np.tile([0.0, 0.0, 3000.0, 179.0], (len(cue), 1))
        truth = base.copy()
        truth[:, 0] = cue[:, 2] * 10
        truth[:, 3] = -179
        truth[-1, 0] = np.nan
        base[-1, 2:] = np.nan
        cue[-3, :] = np.nan
        result = compare(base, truth, cue, forward=True)
        self.assertEqual(result["attempts"], 25)
        self.assertEqual(result["cue_reads"], 24)
        self.assertEqual(result["baseline"]["n"], [24, 25, 24, 24])
        self.assertEqual(result["baseline"]["mae"][3], 2)
        model = result["models"]["change"]
        self.assertEqual(model["after_adjustment"]["n"], [23, 24, 23, 23])
        self.assertLess(model["all_shots"]["mae"][0], result["baseline"]["mae"][0])
        self.assertEqual(model["all_shots"]["joint_spin_passes"], 0)
        none = compare(base, truth, cue * np.nan)
        self.assertEqual(none["models"]["change"]["all_shots"], none["baseline"])
        self.assertEqual(
            none["models"]["change"]["after_adjustment"]["mae"], [None] * 4
        )
        with self.assertRaises(ValueError):
            compare(base, truth, cue[:, :2])

    def test_held_labels_do_not_enter_predictions(self):
        rng = np.random.default_rng(22)
        cue = rng.normal(size=(30, 2))
        base = np.tile([0.0, 0.0, 3500.0, 0.0], (30, 1))
        truth = base + rng.normal(size=base.shape)
        splits = [(np.arange(20), np.arange(20, 30))]
        before, applied = _adjust(base, truth, cue, splits)
        truth[20:] = np.nan
        after, _ = _adjust(base, truth, cue, splits)
        self.assertTrue(applied[20:].all())
        np.testing.assert_array_equal(before, after)
