"""Source-pixel shaft checks on synthetic images. No real clips are required."""

import json
import unittest
from importlib.util import find_spec
from unittest.mock import patch

import numpy as np

from vision.video_club_observe import apply_review, observations, shaft_ray


class ReviewTests(unittest.TestCase):
    def test_sparse_keys_and_direction_use_shaft_not_head(self):
        raw = {"a": [{"key": 0}, {"key": 1}, {"key": 3}], "b": [{"key": 0}]}
        mark = dict(
            key=1, grip=[150, 90], shaft=[90, 170], head=[98, 174], confidence=0.7
        )
        result = apply_review(
            raw,
            {"reject": {"a": [0], "b": "all"}, "marks": {"a": [mark]}},
            {"a": 4, "b": 6},
        )
        self.assertEqual(result["b"], [])
        self.assertEqual([r["key"] for r in result["a"]], [1, 3])
        manual, retained = result["a"]
        self.assertEqual(manual["source"], "manual")
        self.assertEqual(retained["source"], "detector")
        self.assertEqual([manual["dx"], manual["dy"]], [-0.6, 0.8])
        self.assertEqual([manual["head_x"], manual["head_y"]], mark["head"])
        self.assertEqual(raw["a"][1], {"key": 1})
        json.dumps(result, allow_nan=False)

    def test_bad_marks_or_stale_review_fail(self):
        mark = dict(key=1, grip=[8, 9], shaft=[8, 20], confidence=0.8)
        for bad in (
            dict(key=-1),
            dict(key=2),
            dict(head=[8, 0]),
            dict(shaft=[8, 9]),
            dict(confidence=1.1),
            dict(grip=[np.nan, 5]),
        ):
            with self.assertRaises(ValueError):
                apply_review({"a": []}, {"marks": {"a": [mark | bad]}}, {"a": 2})
        with self.assertRaises(ValueError):
            apply_review({"a": []}, {"reject": {"a": [1]}}, {"a": 2})


@unittest.skipUnless(find_spec("cv2"), "requires requirements-vision.txt")
class ImageTests(unittest.TestCase):
    def setUp(self):
        self.background = np.full((320, 320), 125, dtype=np.uint8)
        self.hand = np.array([160, 160])

    def line(self, vector, intensity=230, width=1, offset=(0, 0), size=65):
        import cv2

        frame = self.background.copy()
        start = self.hand + offset
        end = np.rint(start + np.asarray(vector) * size * 2.1).astype(int)
        cv2.line(frame, tuple(start), tuple(end), intensity, width, cv2.LINE_AA)
        return frame

    def test_bright_and_dark_rays_are_directed_and_unit(self):
        for direction, color in [((0, 1), 230), ((-0.6, -0.8), 15), ((0.8, 0.6), 230)]:
            for size in (30, 65):
                frame = self.line(direction, color, size=size)
                ray = shaft_ray(frame, self.background, self.hand, size)
                self.assertIsNotNone(ray)
                d = np.array([ray["dx"], ray["dy"]])
                self.assertAlmostEqual(np.linalg.norm(d), 1)
                self.assertGreater(d @ direction, 0.999)
                self.assertGreater(ray["length"], 1.8 * size)
                self.assertNotIn("head_x", ray)

    def test_static_broad_distant_and_ambiguous_lines_are_rejected(self):
        a = self.line((1, 0))
        self.assertIsNone(shaft_ray(a, a, self.hand, 65))
        for bad in [
            self.line((1, 0), width=15),
            self.line((0, 1), offset=(50, 0)),
            np.maximum(a, self.line((0, 1))),
            self.background,
        ]:
            self.assertIsNone(shaft_ray(bad, self.background, self.hand, 65))

    def test_video_keys_keep_original_offsets_and_gaps(self):
        import cv2

        keys = np.array([0, 1, 3, 4, 6, 7, 8])
        p = np.zeros((len(keys), 33, 7))
        p[:, 11:13, 3:5] = [50, 30]
        p[:, 23:25, 3:5] = [50, 95]
        p[:, 15:17, 3:5] = self.hand
        data = dict(frame=keys + 25, obs=p)
        row = dict(
            frames=9,
            source_start=25,
            source_end=33,
            top_key=3,
            impact_key=6,
            timing="encoded_playback",
        )
        with patch("cv2.VideoCapture") as capture:
            camera = capture.return_value
            camera.read.side_effect = [
                (
                    True,
                    cv2.cvtColor(
                        self.line((0, 1)) if key == 6 else self.background,
                        cv2.COLOR_GRAY2BGR,
                    ),
                )
                for key in keys
            ]
            rays = observations("fixture", row, data)
            camera.set.assert_called_with(cv2.CAP_PROP_POS_FRAMES, 25)
            self.assertEqual(camera.grab.call_count, 2)
            camera.release.assert_called_once()
        self.assertEqual([r["key"] for r in rays], [6])
        self.assertGreater(rays[0]["dy"], 0.999)
        with self.assertRaises(ValueError):
            observations("fixture", row | {"source_end": 34}, data)
