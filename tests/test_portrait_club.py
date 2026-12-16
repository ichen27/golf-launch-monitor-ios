"""Exercise the no-read accounting, label isolation and detector inputs."""

import importlib.util
import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from vision.portrait_club_data import visible_center
from vision.portrait_club_score import (
    camera_point,
    distances,
    rows,
    summarize,
    synthetic,
)


class ClubHeadTests(unittest.TestCase):
    def test_bad_labels_cannot_hide_large_errors(self):
        for x, y in [(float("nan"), 1), (1, float("inf")), (464, 2), (0, -1)]:
            with self.assertRaises(ValueError):
                camera_point(dict(x=x, y=y))

    def test_visible_silhouette_without_clipped_or_tiny_heads(self):
        mask = np.zeros((20, 30), dtype=np.uint8)
        mask[6:12, 11:20] = 255
        np.testing.assert_allclose(visible_center(mask), [15, 8.5])
        mask[0, 0] = 30
        self.assertIsNone(visible_center(mask))
        self.assertIsNone(visible_center(np.eye(10, dtype=np.uint8) * 255))

    def test_fallback_uses_only_missing_learned_tracks(self):
        target = np.zeros((5, 2))
        good = dict(points=[dict(x=0, y=0)] * 5)
        poor = dict(points=[dict(x=0, y=0)] * 4 + [dict(x=0, y=6)])
        summary = summarize(
            [
                (dict(learned=poor, legacy=good), target),
                (dict(learned=None, legacy=good), target),
                (dict(learned=None, legacy=None), target),
            ]
        )
        self.assertEqual(summary["combined"]["good"], 1)
        self.assertEqual(summary["combined"]["reads"], 2)
        self.assertEqual(summary["combined"]["within6"], 9)
        self.assertEqual(summary["combined"]["total"], 15)
        self.assertEqual(summary["losses"], 2)
        with self.assertRaises(ValueError):
            distances(dict(points=[dict(x=0, y=0)] * 4), target)

    def test_reject_duplicate_predictions_and_seen_families(self):
        with TemporaryDirectory() as directory:
            folder = Path(directory)
            output = folder / "output.jsonl"
            output.write_text('{"id":"a"}\n' * 2)
            with self.assertRaisesRegex(ValueError, "Duplicate"):
                rows(output)
            answers = folder / "answers"
            answers.mkdir()
            (answers / "a.json").write_text(json.dumps(dict(family="dev")))
            fit = folder / "fit.json"
            fit.write_text(json.dumps(dict(families=["dev"])))
            with self.assertRaisesRegex(ValueError, "seen"):
                synthetic({"a": {}}, answers, fit)
            with self.assertRaisesRegex(ValueError, "Unmatched"):
                synthetic({}, answers, fit)

    @unittest.skipUnless(
        importlib.util.find_spec("torch") and importlib.util.find_spec("cv2"),
        "Training environment only",
    )
    def test_crop_and_complete_swing_splits(self):
        from vision.portrait_club import patch
        from vision.portrait_club_adapt import partition

        frames = np.zeros((5, 256, 464), np.uint8)
        frames[:, 80:82, 54:56] = np.array([[5, 10], [12, 15]], np.uint8)
        crop, origin = patch(frames, [230.8, 146.2])
        np.testing.assert_equal(origin, [54, 80])
        self.assertEqual(crop.shape, (5, 88, 160))
        np.testing.assert_equal(crop[:, 0, 0], [11] * 5)
        with self.assertRaises(ValueError):
            patch(frames[:4], [230.8, 146.2])
        ids = list(range(17))
        folds = [partition(ids, i) for i in range(4)]
        self.assertEqual(sorted(sum(folds, [])), ids)


if __name__ == "__main__":
    unittest.main()
