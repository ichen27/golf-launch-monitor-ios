import importlib.util
import json
import unittest
from collections import Counter
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[1]


@unittest.skipUnless(importlib.util.find_spec("cv2"), "Optional vision dependencies")
class ColorTests(unittest.TestCase):
    def test_channel_contrast_against_mat(self):
        from vision.color_candidates import candidates

        rgb = np.full((90, 120, 3), [45, 95, 55], dtype=np.uint8)
        self.assertEqual(candidates(rgb), [])
        for paint in [
            (245, 125, 20),
            (245, 220, 30),
            (148, 32, 15),
            (210, 40, 119),
            (128, 202, 20),
        ]:
            rgb[34:46, 44:56] = paint
            self.assertEqual(candidates(rgb, color=False), [])
            self.assertEqual(candidates(rgb), [(49.5, 39.5)])
        rgb[34:46, 44:56] = 240
        self.assertEqual(candidates(rgb), candidates(rgb, color=False))

    def test_balanced_splits_are_independent(self):
        from vision.color_scenes import COLORS, LIGHT, REPEATS, situations

        seen = set()
        for split, repeats in REPEATS.items():
            jobs = list(situations(split))
            counts = Counter(
                (color, light, inside) for _, color, light, inside, _ in jobs
            )
            self.assertEqual(len(counts), len(COLORS) * len(LIGHT) * 2)
            self.assertEqual(set(counts.values()), {repeats})
            for seed, *_ in jobs:
                self.assertNotIn(seed, seen)
                seen.add(seed)
            if split in ("train", "test"):
                self.assertEqual(sum(miss for *_, miss in jobs), len(jobs) // 6)


class FixtureTests(unittest.TestCase):
    def test_foam_color_replays_keep_same_setup_and_no_launch_labels(self):
        fixtures = ROOT / "iOS" / "Fixtures"
        white = json.loads((fixtures / "Foam" / "Replay.json").read_text())
        for name in ["OrangeFoam", "YellowFoam"]:
            folder = fixtures / name
            self.assertEqual(json.loads((folder / "Replay.json").read_text()), white)
            self.assertTrue((folder / "Preview.jpg").is_file())
            self.assertGreater((folder / "Replay.mov").stat().st_size, 10000)

    def test_archived_comparison_includes_missed_shots_and_controls(self):
        rows = json.loads((ROOT / "examples" / "color" / "trials.json").read_text())
        self.assertEqual(len({r["seed"] for r in rows}), len(rows))
        self.assertEqual(
            Counter(r["group"] for r in rows),
            {"test": 432, "original": 140, "foam": 216, "confirm": 288},
        )
        for key in ["baseline", "filter", "final"]:
            for row in rows:
                self.assertLessEqual(row[key]["localized"], row["visible"])
                self.assertEqual(row[key]["tracked"], row[key]["localized"] >= 5)
        final = [r for r in rows if r["group"] == "confirm"]
        self.assertEqual(
            [
                sum(r[k]["tracked"] for r in final)
                for k in ["baseline", "filter", "final"]
            ],
            [20, 56, 267],
        )
        controls = [r for r in rows if not r["strike"]]
        self.assertEqual(len(controls), 86)
        self.assertFalse(any(r["final"]["read"] for r in controls))
