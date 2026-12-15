"""Check train-only labels without OpenCV, a graphics context or phone data."""

import unittest

import numpy as np

from vision.engine_training import labels


class TrainingTests(unittest.TestCase):
    def setUp(self):
        self.row = dict(
            variant="engine-video-v2",
            split="train",
            id="a" * 20,
            frames=[[250 * i, 1040.5, 660.5, 22, 2000] for i in range(120)],
            visibility=[0.8] * 120,
        )

    def test_detector_pixel_centers_and_units(self):
        rows = labels(self.row)
        self.assertEqual(rows.shape, (120, 5))
        np.testing.assert_allclose(rows[1], [520, 330, 11, 0.8, 1 / 240])

    def test_reject_nontraining_and_unusable_labels(self):
        for change in (
            dict(split="test"),
            dict(split="dev"),
            dict(variant="engine-video-v1"),
            dict(id="../test"),
            dict(visibility=[]),
            dict(visibility=[1.5] * 120),
            dict(visibility=[float("nan")] * 120),
        ):
            with self.assertRaises(ValueError):
                labels(dict(self.row, **change))
