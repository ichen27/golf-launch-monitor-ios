"""Check training-only foam appearance without using private recordings or weights."""

import colorsys
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision.dual_ball import training_data
from vision.dual_data import foam_appearance, identifiers, materialize
from vision.engine_video import read_events

GRAPHICS = all(importlib.util.find_spec(name) for name in ("cv2", "moderngl"))
EXAMPLE = Path(__file__).resolve().parents[1] / "examples/engine-video/event.jsonl"


class PortraitFoamColors(unittest.TestCase):
    def test_appearance_is_repeatable_and_spans_bright_dark_and_colored_balls(self):
        rows = [foam_appearance(str(i)) for i in range(128)]
        self.assertEqual(rows, [foam_appearance(str(i)) for i in range(128)])
        paint = np.asarray([row["paint"] for row in rows])
        self.assertTrue(((paint > 0) & (paint <= 1)).all())
        hsv = [colorsys.rgb_to_hsv(*rgb) for rgb in paint]
        self.assertEqual({int(h * 6) for h, s, _ in hsv if s > 0.4}, set(range(6)))
        self.assertTrue(any(s < 0.1 and v < 0.3 for _, s, v in hsv))
        self.assertTrue(any(s < 0.1 and v > 0.85 for _, s, v in hsv))
        self.assertEqual({row["surfaceKind"] for row in rows}, {0, 2, 4, 5})
        self.assertEqual({row["shadeEdge"] > 0 for row in rows}, {True, False})

    @unittest.skipUnless(GRAPHICS, "OpenCV and OpenGL required")
    def test_only_training_pixels_change_and_shards_cannot_mix_recipes(self):
        example = dict(read_events(EXAMPLE)[0], carry=0, offline=0)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            plain, foam = root / "plain", root / "foam"
            for split in ("train", "dev", "test"):
                row = dict(example, split=split, family=split, shape="Straight")
                (root / f"{split}.jsonl").write_text(json.dumps(row) + "\n")
            materialize(root, plain, "portrait", 0, 1, 1)
            materialize(root, foam, "portrait", 0, 1, 1, foam_colors=True)
            for split in ("train", "dev", "test"):
                for miss in (False, True):
                    key = identifiers(dict(example, family=split), miss)
                    prefix = Path("portrait/inputs") / split / key
                    meta = prefix.with_suffix(".json")
                    self.assertEqual(
                        (plain / meta).read_bytes(), (foam / meta).read_bytes()
                    )
                    image = prefix.with_suffix(".jpg")
                    self.assertEqual(
                        (plain / image).read_bytes() == (foam / image).read_bytes(),
                        split != "train",
                    )
                    answer = Path("portrait/answers") / split / f"{key}.json"
                    truth = json.loads((foam / answer).read_text())
                    if split == "train":
                        expected = json.loads(json.dumps(foam_appearance(key)))
                        self.assertEqual(truth.pop("foamAppearance"), expected)
                    self.assertEqual(truth, json.loads((plain / answer).read_text()))

            schedule = [
                (identifiers(dict(example, family="train"), miss), "train", miss)
                for miss in (False, True)
            ]
            dense, detail = training_data(foam, "portrait", schedule)
            self.assertEqual((len(dense[0]), len(detail[0])), (14, 10))
            for path, toggle in ((plain, True), (foam, False)):
                with self.assertRaisesRegex(ValueError, "separate output"):
                    materialize(root, path, "portrait", 0, 1, 1, foam_colors=toggle)
            with self.assertRaisesRegex(ValueError, "portrait training"):
                materialize(root, foam, "horizontal", 0, 1, 1, foam_colors=True)
