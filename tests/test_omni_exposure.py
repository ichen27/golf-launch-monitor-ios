"""Check the temporal integration without Kit or a GPU."""

import unittest

import numpy as np

from vision.omni_exposure import integrate, schedule


class ExposureTests(unittest.TestCase):
    def test_global_shutter_midpoints_and_linear_light(self):
        seconds, weights = schedule(3, 0.001, 0, 2)
        np.testing.assert_allclose(seconds, [-0.00025, 0.00025])
        np.testing.assert_allclose(weights, np.full((3, 2), 0.5))
        dark = np.zeros((3, 5, 3), dtype=np.uint8)
        bright = np.full_like(dark, 255)

        # Reuse one buffer, as a render callback may do.
        def images():
            yield dark
            dark[:] = bright
            yield dark

        frame = integrate(images(), weights)
        self.assertEqual(frame.dtype, np.uint8)
        np.testing.assert_array_equal(frame, np.full_like(bright, 180))

    def test_readout_direction_and_partial_bins(self):
        seconds, weights = schedule(2, 0.001, 0.002, 4)
        np.testing.assert_allclose(seconds * 1000, [-1.125, -0.375, 0.375, 1.125])
        np.testing.assert_allclose(weights, [[0.25, 0.75, 0, 0], [0, 0, 0.75, 0.25]])
        reverse_seconds, reverse = schedule(2, 0.001, -0.002, 4)
        np.testing.assert_allclose(reverse_seconds, seconds)
        np.testing.assert_allclose(reverse, weights[::-1])
        bright = np.full((2, 1, 3), 200, np.uint8)
        dark = np.zeros_like(bright)
        result = integrate([bright, dark, dark, dark], weights)
        np.testing.assert_array_equal(result[:, 0, 0], [100, 0])

    def test_static_scene_preserves_brightness_and_row_timing(self):
        seconds, weights = schedule(540, 0.001, 0.0025, 17)
        np.testing.assert_allclose(weights.sum(axis=1), 1)
        expected = ((np.arange(540) + 0.5) / 540 - 0.5) * 0.0025
        np.testing.assert_allclose(weights @ seconds, expected, atol=0.000011)
        image = np.random.default_rng(953).integers(
            256, size=(540, 4, 3), dtype=np.uint8
        )
        np.testing.assert_array_equal(
            integrate((image for _ in seconds), weights), image
        )

    def test_invalid_or_undersampled_timing(self):
        for arguments in (
            (0, 1, 1, 2),
            (1, 1, 1, 2.5),
            (1, 0, 0, 2),
            (2, -1, 1, 1),
            (2, 1, 2, 0),
            (2, np.inf, 0, 2),
            (2, 1, np.nan, 2),
            (2, 0.001, 0.0025, 3),
        ):
            with self.subTest(arguments=arguments), self.assertRaises(ValueError):
                schedule(*arguments)

    def test_reject_mismatched_images_and_weights(self):
        image = np.zeros((1, 2, 3), np.uint8)
        for images in (
            [],
            [image],
            [image, image, image],
            [image, image[:, :1]],
            [image, image[:, :, 0]],
            [image, image.astype(float)],
            [image, np.zeros((2, 2, 3), np.uint8)],
        ):
            with self.assertRaises(ValueError):
                integrate(iter(images), [[0.5, 0.5]])
        for weights in ([], [[0, 0]], [[-1, 2]], [[np.nan, 1]], [[np.inf, 0]]):
            with self.assertRaises(ValueError):
                integrate([image, image], weights)
