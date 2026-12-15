import unittest
from unittest.mock import patch

import numpy as np

from vision.club_pose import Pose
from vision.pose_synthetic import predict, summarize


class PoseSyntheticTests(unittest.TestCase):
    def test_center_control_uses_only_paired_reads_and_missing_never_passes(self):
        truth = np.array([[1, 3], [17, -6], [-10, 10]])
        prediction = np.array([[-4, 8], [np.nan, -6], [-5, 4]])
        stats = summarize(truth, prediction)
        self.assertEqual(stats["attempts"], 3)
        self.assertEqual(stats["reads"], 2)
        self.assertEqual(stats["within_5mm_both"], 1)
        self.assertEqual(stats["mae_mm"], [5.0, 5.5])
        self.assertEqual(stats["paired_center_mae_mm"], [5.5, 6.5])
        empty = summarize(truth, np.full(truth.shape, np.nan))
        self.assertEqual(empty["reads"], 0)
        self.assertEqual(empty["within_5mm_both"], 0)
        self.assertIsNone(empty["mae_mm"])
        self.assertIsNone(empty["paired_center_mae_mm"])

    def test_only_noisy_priors_change_and_gain_saturates(self):
        cfg = dict(
            focal=650,
            rotation=np.eye(3),
            height_above_tee=0.8,
            readout=0.003,
            ball=[400, 300],
            club_mph=81,
            wood=False,
        )
        frames = np.array([[[100, 200]]], dtype=np.uint8)
        times = np.array([0.002])
        launch = np.array([120.0, 12.0, 0.0])
        hit = Pose(np.array([-0.013, 0.002]), np.zeros(5), False)
        with (
            patch(
                "vision.pose_synthetic.fit", side_effect=[hit, None, hit, hit, None]
            ) as fit,
            patch("vision.pose_synthetic.estimate", return_value=np.array([12, 5, 3])),
        ):
            result = predict(1, cfg, frames, times, (0, 0), launch)
        known, noisy, gain, diff, perturbed = [call.args for call in fit.call_args_list]
        self.assertEqual(
            [c.kwargs["difference"] for c in fit.call_args_list],
            [False, False, False, True, True],
        )
        np.testing.assert_array_equal(diff[2], known[2])
        np.testing.assert_array_equal(perturbed[3], noisy[3])
        np.testing.assert_array_equal(perturbed[5], noisy[5])
        for call in [known, gain]:
            np.testing.assert_array_equal(call[3], [0.002])
            np.testing.assert_array_equal(call[5], [120.0, 12.0, 0.0])
            self.assertEqual(call[6], 81)
        self.assertFalse(np.array_equal(noisy[3], times))
        self.assertFalse(np.array_equal(noisy[5], launch))
        self.assertNotEqual(noisy[6], 81)
        np.testing.assert_array_equal(known[2], [[[100, 200]]])
        np.testing.assert_array_equal(noisy[2], frames)
        np.testing.assert_array_equal(gain[2], [[[160, 255]]])
        np.testing.assert_allclose(result["known"], [-13, 2])
        np.testing.assert_array_equal(result["template"], [12, 5])
        self.assertTrue(np.isnan(result["noisy"]).all())
