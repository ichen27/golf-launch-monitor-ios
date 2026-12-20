"""Exercise the RTX output boundary without importing Kit or using a GPU."""

import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision.engine_video import digest
from vision.omni_render import CLASSES, masks, plan_hash
from vision.omni_review import inspect_frame, read_burst


class ReviewTests(unittest.TestCase):
    def test_remote_plan_hash_matches_local_engine(self):
        plan = dict(version=1, light="warm", frames=[dict(shaft=[0.1, 0.5, 0.9])])
        self.assertEqual(plan_hash(json.loads(json.dumps(plan))), digest(plan))

    def test_segmentation_remaps_dynamic_ids_and_ignores_background(self):
        packet = dict(
            info={
                "idToLabels": {
                    "0": {"class": "BACKGROUND"},
                    "15": {"class": "shaft"},
                    "6": {"class": "head"},
                    "12": {"class": "ball"},
                }
            },
            data=np.array([12, 15, 0, 6], np.uint32),
        )
        a = masks(packet, (2, 2))
        np.testing.assert_array_equal(
            a, [[[1, 0, 0], [0, 0, 1]], [[0, 0, 0], [0, 1, 0]]]
        )

    def test_exposure_weighted_center_and_occlusion(self):
        rgb = np.zeros((540, 960, 3), np.uint8)
        rgb[0, 0] = 255
        visibility = np.zeros_like(rgb)
        label = dict(ballXYDiameter=[42, 23, 15])
        empty = inspect_frame(rgb, visibility, label)
        self.assertIsNone(empty["offsetPixels"])
        self.assertIsNone(empty["ballCentroid"])
        visibility[23, 41, 0] = 170
        visibility[23, 44, 0] = 85
        visibility[0, 0, 1] = 255
        info = inspect_frame(rgb, visibility, label)
        self.assertEqual(info["coveragePixels"], dict(ball=1, head=1, shaft=0))
        self.assertEqual(info["offsetPixels"], 0)
        self.assertEqual(info["ballCentroid"], [42, 23])
        with self.assertRaises(ValueError):
            inspect_frame(np.zeros_like(rgb), visibility, label)
        with self.assertRaises(ValueError):
            inspect_frame(rgb, visibility[:120], label)

    def test_wrong_plan_and_missing_frames_are_rejected(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            plan = dict(frames=[[]] * 16)
            (root / "plan.json").write_text(json.dumps(plan))
            (root / "answers.json").write_text(
                json.dumps(dict(planHash=digest(plan), frames=plan["frames"]))
            )

            def write_index(key):
                (root / "complete.json").write_text(
                    json.dumps(dict(planHash=key, classes=CLASSES, frames=16))
                )

            write_index("unrelated")
            with self.assertRaisesRegex(ValueError, "do not match"):
                next(read_burst(root, root))
            write_index(digest(plan))
            # A complete manifest alone does not mean the local transfer finished.
            np.lib.format.open_memmap(
                root / "baseline.npy",
                mode="w+",
                dtype=np.uint8,
                shape=(16, 540, 960, 3),
            )
            with self.assertRaises(FileNotFoundError):
                next(read_burst(root, root))
