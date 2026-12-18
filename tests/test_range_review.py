"""Check the offline camera review data without any device or RTX inputs."""

import csv
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np
from PIL import Image

from vision.range_review import (
    LIGHTS,
    MODES,
    PHOTO_FIELDS,
    POSE_FIELDS,
    contact_sheet,
    payload,
)


class RangeReviewTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        (self.root / "comparison").mkdir()
        (self.root / "answers").mkdir()
        (self.root / "plan.json").write_text(
            json.dumps(
                {
                    "shutter": {
                        name: {"exposure_s": e * 0.0008, "readout_s": r * 0.0008}
                        for name, (e, r) in MODES.items()
                    }
                }
            )
        )
        self.poses = self.root / "answers" / "labels.csv"
        self.table = self.root / "comparison" / "metrics.csv"
        self.names = [f"{light}-{mode}" for light in LIGHTS for mode in MODES]
        with self.poses.open("w", newline="") as f:
            w = csv.writer(f)
            w.writerow(["frame", "sample", "t_s", *POSE_FIELDS, "unused"])
            for i in range(25):
                w.writerow(
                    [i, -1, (i - 12) / 240, *([i + 1] * len(POSE_FIELDS)), "private"]
                )
        with self.table.open("w", newline="") as f:
            w = csv.writer(f)
            w.writerow(["condition", *PHOTO_FIELDS, "impact_area_ratio"])
            for name in ["iPhone", *self.names]:
                w.writerow([name, None, 1.28, 12, 3, None])
        (self.root / "comparison" / "metrics.json").write_text(
            json.dumps({"hero": "sun-baseline"})
        )

    def test_selects_only_displayed_fields_and_preserves_missing_data(self):
        data = payload(self.root)
        self.assertEqual(len(data["names"]), 20)
        self.assertAlmostEqual(data["exposure"]["short"], 0.4)
        self.assertAlmostEqual(data["readout"], 0.8)
        self.assertEqual(data["hero"], "sun-baseline")
        self.assertEqual(data["poses"][12]["ball_u_px"], 13)
        self.assertIsNone(data["metrics"]["sun-short"]["diameter_px"])
        self.assertNotIn("private", json.dumps(data))

    def test_grid_uses_ordered_impact_frames_even_when_area_is_missing(self):
        def clip(path):
            light, mode = path.parent.name.split("-")
            rgb = np.zeros((540, 960, 3), np.uint8)
            rgb[:, :, 0] = list(LIGHTS).index(light) * 40
            rgb[:, :, 2] = list(MODES).index(mode) * 60
            return {12: rgb}

        with patch("vision.range_reference._clip", side_effect=clip) as read:
            contact_sheet(self.root, self.root, payload(self.root))
        self.assertEqual(read.call_count, 20)
        with Image.open(self.root / "Grid.jpg") as image:
            for i, mode in enumerate(("short", "baseline", "long", "rolling")):
                for j in range(5):
                    actual = image.getpixel((550 + 336 * i, 298 + 222 * j))
                    np.testing.assert_allclose(
                        actual, [40 * j, 0, 60 * list(MODES).index(mode)], atol=4
                    )

    def test_rejects_subframes_and_duplicate_rows(self):
        source = self.poses.read_text()
        self.poses.write_text(source.replace("12,-1,", "12,0,"))
        with self.assertRaisesRegex(ValueError, "centre poses"):
            payload(self.root)
        self.poses.write_text(source)
        with self.table.open("a", newline="") as f:
            csv.writer(f).writerow(["sun-short", 14, 1, 1, 0])
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            payload(self.root)

    def test_rejects_an_incomplete_sweep(self):
        self.table.write_text("\n".join(self.table.read_text().splitlines()[:-1]))
        with self.assertRaisesRegex(ValueError, "lighting"):
            payload(self.root)
