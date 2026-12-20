"""The mat grain stays attached to the ground and cannot move the projection."""

import unittest
from importlib.util import find_spec
from unittest.mock import patch

import numpy as np

from vision.matched_finish import _features, _texture, finish, fit


def full(camera, seed=0):
    rect, texture, mask = _texture(camera, "daylight", seed, None)
    grid = np.zeros((camera["height"], camera["width"]))
    grid[rect] = texture * mask
    return grid


class GroundTextureTests(unittest.TestCase):
    def setUp(self):
        self.cam = dict(
            width=150, height=104, eye=[0, 0, 1], matrix=np.diag([1, 1, -1]), focal=100
        )
        self.profile = dict(
            mat_rgb=[80, 120, 100],
            adjust_rgb=[1, 2, 0],
            contrast=14,
            noise=0,
            sigma=0.4,
        )

    def test_principal_point_preserves_cropped_texture(self):
        # A cut from a larger camera must see the very same physical fibres.
        whole = full(self.cam)
        sub = dict(self.cam, width=100, height=76, principal=[74.5 - 37, 51.5 - 18])
        np.testing.assert_allclose(full(sub), whole[18:94, 37:137])
        np.testing.assert_array_equal(whole, full(self.cam))
        self.assertFalse(np.array_equal(whole, full(self.cam, 1)))
        self.assertEqual(float(np.max(np.abs(whole[:, :11]))), 0)
        self.assertGreater(whole.std(), 0.4)

    def test_invalid_camera_and_occluded_ground(self):
        for change in [
            dict(principal=[0, np.nan]),
            dict(matrix=np.ones((3, 3))),
            dict(eye=[1, 1, -0.2]),
        ]:
            with self.assertRaises(ValueError):
                full(dict(self.cam, **change))
        sky = dict(self.cam, matrix=np.eye(3))
        self.assertIsNone(_texture(sky, "olive", 2, None))
        with self.assertRaises(ValueError):
            _texture(self.cam, "daylight", 2, [0, 1, 2, -1])

    def test_metrics_separate_static_and_changing_detail(self):
        frames = np.zeros((3, 96, 96, 3), np.uint8)
        frames[:, ::2, :] = 100
        static = _features(frames, [48, 48])
        self.assertGreater(static["spatial"], 40)
        self.assertEqual(static["temporal"], 0)
        frames[1] += 12
        self.assertAlmostEqual(_features(frames, [48, 48])["temporal"], 12)

    def test_passing_object_does_not_set_the_sensor_noise_floor(self):
        frames = np.zeros((15, 96, 96, 3), np.uint8)
        frames[3:5] = 190
        features = _features(frames, [48, 48])
        self.assertEqual(features["quiet"], 0)
        self.assertGreater(features["temporal"], 20)

    @unittest.skipUnless(find_spec("cv2"), "Optional camera processing dependencies")
    def test_holdout_pixels_never_enter_fit(self):
        camera = dict(self.cam, width=136, height=136)
        phone = np.full((34, 136, 136, 3), [80, 120, 100], np.uint8)
        render = phone.copy()
        with patch(
            "vision.matched_finish._codec", side_effect=lambda frames, *args: frames
        ):
            profile = fit(phone, render, camera, "olive", 12)
            phone[19:] = 255
            render[19:] = 0
            self.assertEqual(fit(phone, render, camera, "olive", 12), profile)

    @unittest.skipUnless(find_spec("cv2"), "Optional camera processing dependencies")
    def test_ball_and_shaft_keep_their_pixels(self):
        frames = np.full((2, 104, 150, 3), self.profile["mat_rgb"], np.uint8)
        frames[:, 30:64, 42:46] = [140, 153, 160]
        frames[:, 40:57, 80:97] = 250
        frames[:, 40:57, 60:74] = [240, 239, 25]
        before = frames.copy()
        after = finish(frames, self.cam, "daylight", self.profile)
        np.testing.assert_array_equal(frames, before)
        np.testing.assert_array_equal(after[0], after[1])
        for region in [
            np.s_[:, 32:62, 43:45],
            np.s_[:, 42:55, 82:95],
            np.s_[:, 42:55, 62:72],
        ]:
            np.testing.assert_array_equal(after[region], before[region])
        self.assertGreater(after[0, 67:84, 32:62, 1].std(), 6)
        noisy = finish(frames, self.cam, "daylight", dict(self.profile, noise=3))
        self.assertFalse(np.array_equal(noisy[0], noisy[1]))
        np.testing.assert_array_equal(
            noisy, finish(frames, self.cam, "daylight", dict(self.profile, noise=3))
        )
