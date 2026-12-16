import json
import unittest
from io import BytesIO
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
from unittest.mock import patch

import numpy as np

from vision.strike_twins import SYSTEMS, _pair, paths, rows, score, seeds


class StrikeTwinsTests(unittest.TestCase):
    def test_dev_is_bounded_within_its_panel(self):
        self.assertEqual(list(seeds("dev", 2)), [30_206_000, 30_206_001])
        for offset, count in [(-1, 1), (0, 0), (3999, 2)]:
            with self.assertRaises(ValueError):
                seeds("dev", count, offset)

    @patch("vision.strike_twins.FRAMES", 1)
    @patch("vision.strike_twins.render")
    def test_one_render_per_marking_and_identical_model_inputs(self, render):
        def raster(shot, tilt, shutter):
            self.assertEqual((tilt, shutter), (58, 1 / 6000))
            return 65.0, 320.0, 270.0, [np.full((540, 960), int(shot.marked), np.uint8)]

        render.side_effect = raster
        models = {
            k: SimpleNamespace(stdin=BytesIO(), stdout=BytesIO(b"{}\n{}\n"))
            for k in SYSTEMS
        }
        attempts = dict(rows(models, "dev", 1))
        self.assertEqual(render.call_count, 2)
        first, second = [model.stdin.getvalue() for model in models.values()]
        self.assertEqual(first, second)
        self.assertEqual(len(first), 2 * (6 * 8 + 960 * 540))
        self.assertNotEqual(first[: len(first) // 2], first[len(first) // 2 :])
        plain = attempts["v2", "plain"]
        self.assertFalse(plain["optical"])
        self.assertFalse(plain["ref"]["marked"])
        for system in SYSTEMS:
            self.assertEqual(attempts[system, "plain"], plain)
            self.assertEqual(
                attempts[system, "marked"]["ref"], dict(plain["ref"], marked=True)
            )

    def test_pair_keeps_misses_and_wraps_axis(self):
        ref = dict(
            speed_mps=48, elevation_deg=19, azimuth_deg=0, side_yd=10, axis_deg=179
        )
        old = {
            1: dict(ref=ref, pred=dict(ref, axis_deg=-179, side_yd=7)),
            2: dict(ref=ref, pred={}),
        }
        new = {
            1: dict(ref=ref, pred=dict(ref, axis_deg=178, side_yd=15)),
            2: dict(ref=ref, pred=ref),
        }
        item = _pair(old, new, [1, 2])
        self.assertEqual(item["attempts"], 2)
        self.assertEqual(item["common_reads"], 1)
        self.assertEqual(item["gained"], 1)
        self.assertEqual(item["delta_pass_pp"], 50)
        self.assertEqual(item["axis_deg"]["delta_mae"], -1)
        self.assertEqual(item["axis_deg"]["interval95"], [-1, -1])
        self.assertEqual(item["side_yd"]["delta_mae"], 2)
        self.assertEqual(item["carry_yd"]["n"], 0)

    def test_mismatched_reference_is_not_compared(self):
        with TemporaryDirectory() as tmp:
            directory = Path(tmp)
            for (model, marking), path in paths(directory).items():
                ref = dict(
                    seed=30_206_000,
                    panel="core",
                    club="iron",
                    marked=marking == "marked",
                    speed_mps=45 if model == "v2" else 44,
                )
                row = dict(
                    split="dev", tilt=58, shutter=6000, optical=False, ref=ref, pred={}
                )
                path.write_text(json.dumps(row) + "\n")
            with self.assertRaisesRegex(ValueError, "Unmatched"):
                score(directory)
