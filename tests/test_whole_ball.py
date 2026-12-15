"""Paired orientation diagnostics with synthetic detector outputs."""

import importlib.util
import unittest

import numpy as np

from vision.whole_ball import CENTER, WINDOW, inputs, score, select


class WholeBallTests(unittest.TestCase):
    def setUp(self):
        self.truth = dict(
            width=1080,
            height=1920,
            fps=240,
            impact=2,
            frames=[dict(ball=[100, 1560, 24], visible=1.0) for _ in range(960)],
        )
        self.pred = dict(
            width=1080,
            height=1920,
            count=960,
            weights={},
            detections=[[] for _ in WINDOW],
        )

    def test_coordinate_mapping_and_cutoff(self):
        candidates = select([[1, 2, 3, 0.179], [8, 12, 10, 0.18], [3, 2, -1, 0.9]])
        self.assertEqual(candidates, [[16.5, 24.5, 20, 0.18]])
        with self.assertRaises(ValueError):
            select([[1, 2, 3, float("nan")]])

    def test_distractor_beats_true_ball_without_label_leakage(self):
        frame = CENTER + 1
        low = [49.75, 779.75, 12, 0.7]
        high = [89.75, 779.75, 12, 0.9]
        self.pred["detections"][frame - WINDOW.start] = select([low, high])
        result = score(self.pred, self.truth)
        post = result["post"]
        self.assertEqual((post["candidate_hits"], post["selected_hits"]), (1, 0))
        self.assertEqual(post["selected_mae_px"], 80)
        self.assertEqual(post["visible_no_reads"], 11)
        self.truth["frames"][frame]["ball"][0] = 180
        altered = score(self.pred, self.truth)
        self.assertEqual(altered["post"]["selected_hits"], 1)
        self.assertEqual(
            result["frames"][13]["selected"], altered["frames"][13]["selected"]
        )

    def test_occluded_offscreen_and_empty_frames_keep_denominator(self):
        self.truth["frames"][CENTER - 1]["visible"] = 0.49
        self.truth["frames"][CENTER]["visible"] = 0.5
        self.pred["detections"][12] = [[112, 1560, 24, 0.8]]
        self.truth["frames"][CENTER + 1] = dict(ball=[1100, 1510, 22], visible=0)
        result = score(self.pred, self.truth)
        self.assertEqual((result["all"]["total"], result["all"]["no_reads"]), (25, 24))
        self.assertEqual(result["pre"]["visible"], 11)
        self.assertEqual(result["impact"]["selected_hits"], 1)
        self.assertEqual(result["impact"]["within_2px"], 0)
        self.assertEqual(result["post"]["in_frame"], 11)
        self.assertEqual(result["post"]["total"], 12)
        self.assertIsNone(result["post"]["selected_mae_px"])

    def test_reject_mismatched_clocks_and_labels(self):
        for change in [
            dict(width=1920, height=1080),
            dict(fps=120),
            dict(impact=2.01),
            dict(frames=self.truth["frames"][:-1]),
        ]:
            with self.assertRaises(ValueError):
                score(self.pred, dict(self.truth, **change))
        with self.assertRaises(ValueError):
            score(dict(self.pred, detections=[[]]), self.truth)
        self.truth["frames"][CENTER]["visible"] = 1.1
        with self.assertRaises(ValueError):
            score(self.pred, self.truth)

    @unittest.skipUnless(importlib.util.find_spec("cv2"), "OpenCV required")
    def test_dense_and_refinement_scales_preserve_each_axis(self):
        for h, w in [(1920, 1080), (1080, 1920)]:
            frame = np.zeros((h, w, 3), np.uint8)
            frame[36:40, 28:32] = [252, 16, 0]
            detail, small = inputs([frame])
            self.assertEqual(detail[0].shape, (h // 2, w // 2, 3))
            self.assertEqual(small.shape, (1, h // 4, w // 4, 3))
            np.testing.assert_array_equal(small[0, 9, 7], [252, 16, 0])
