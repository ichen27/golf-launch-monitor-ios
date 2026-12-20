import unittest
from importlib.util import find_spec
from unittest.mock import patch

import numpy as np

from vision import rtx_joint as joint


class JointTests(unittest.TestCase):
    def test_heads_give_independent_positions(self):
        scores = np.zeros((1, 6, 24, 24), dtype="f")
        scores[:, ::3] = -1
        scores[0, :, 1, 2] = [2, 0.5, -0.5, -1, 0, 0]
        scores[0, 3:, 0, 7] = [1, -0.25, 0.5]
        xy, confidence = joint.decode(scores)
        np.testing.assert_allclose(xy[0], [[23.5, 7.5], [57.5, 7.5]])
        self.assertTrue((confidence > 0.5).all())
        scores[0, 4, 0, 7] = -10
        self.assertEqual(joint.decode(scores)[1][0, 1], 0)
        scores[0, 0, 1, 2] = np.nan
        with self.assertRaises(ValueError):
            joint.decode(scores)

    def test_projection_and_visibility(self):
        camera = dict(eye=[0, 0, 0], matrix=np.eye(3), focal=600)
        frames = [dict(head=[0, 0, 2]) for _ in range(27)]
        frames[13]["head"] = [0, 0, -1]
        frames[14]["head"] = [2, 0, 2]
        frames[15]["head"] = [0.05, 0.1, 2]
        labels = dict.fromkeys(joint.FRAMES, ("possible_cover", None))
        labels[11] = ("rest", (90, 95, 10))
        with patch.object(joint, "targets", return_value=labels):
            y = joint.points({"cameras": {"lead": camera}, "frames": frames}, "lead")
        np.testing.assert_equal(y[0, 1, 2], 0)
        np.testing.assert_equal(y[11, 0], [90, 95, 1])
        np.testing.assert_equal(y[12, 0, 2], 0)
        np.testing.assert_equal(y[13:15, 1, 2], [0, 0])
        np.testing.assert_allclose(y[15, 1], [110.5, 65.5, 1])

    @unittest.skipUnless(find_spec("cv2"), "Needs video decoding support")
    def test_locked_split_never_opens_test_samples(self):
        with (
            patch.object(joint, "labels", side_effect=AssertionError),
            self.assertRaises(ValueError),
        ):
            joint.samples(None, "test")

    def test_misses_stay_in_coverage(self):
        stats = joint.report(
            np.array([[10, 20, 1], [30, 55, 1], [0, 0, 0]]),
            np.array([[10, 20], [30, 55], [0, 0]]),
            np.array([0.9, 0.1, 0.95]),
        )
        self.assertEqual(
            (
                stats["eligible"],
                stats["read"],
                stats["within_5px"],
                stats["on_excluded"],
            ),
            (2, 1, 1, 1),
        )
