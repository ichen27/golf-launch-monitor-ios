import json
import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from vision.strike_comparison import compare, load, overview, passed
from vision.strike_delivery import angle_error, arrays, features, rows_from, summarize
from vision.strike_network import export_network


class StrikeDeliveryTests(unittest.TestCase):
    def test_measured_zero_has_its_own_mask(self):
        p = dict(
            speed_mps=44.704,
            elevation_deg=20,
            azimuth_deg=2,
            club_mps=35,
            path_deg=-1,
            headCount=4,
        )
        x = features(p, "spin")
        y = features(dict(p, face_deg=2, lateral_mm=0), "spin")
        self.assertEqual(len(x), 19)
        self.assertAlmostEqual(y[6], 0.6)
        self.assertEqual(x[12:14], [0, 0])
        self.assertEqual(y[12:14], [1, 1])
        self.assertEqual(x[-2:], [0.5, 0])
        self.assertEqual(features(dict(p, spin_rpm=9999, axis_deg=-1), "spin"), x)
        with self.assertRaisesRegex(ValueError, "Missing delivery"):
            features(dict(speed_mps=30, elevation_deg=22, azimuth_deg=5), "spin")

    def test_launch_with_no_scale_is_excluded(self):
        self.assertEqual(arrays([{"pred": {"speed_mps": 30}}], "launch")[2], [])

    def test_angular_wrap_and_rejected_outputs_are_scored(self):
        self.assertEqual(angle_error(-358), 2)
        y = np.array([[2400, -5], [4000, 0]])
        result = summarize(
            "spin",
            np.array([[2400, -5], [100, 0]]),
            y,
            [{"ref": {"club": "driver"}}] * 2,
        )
        self.assertEqual(result["n"], 2)
        self.assertEqual(result["accepted"], 1)
        self.assertEqual(result["score"], 1250)

    def test_foam_has_no_regulation_carry_reference(self):
        result = overview([{"ref": {"panel": "foam"}, "pred": {"carry_yd": 42}}])
        self.assertEqual(result["carry"], {"n": 0})

    def test_split_and_pair_integrity(self):
        with TemporaryDirectory() as folder:
            path = Path(folder) / "rows.jsonl"
            row = dict(
                split="confirm",
                ref=dict(seed=30400000, panel="core"),
                tilt=58,
                shutter=6000,
                pred={},
            )
            path.write_text(json.dumps(row))
            self.assertFalse(passed(row))
            self.assertIn(30400000, load(path))
            for split in ("train", "dev"):
                with self.assertRaises(ValueError):
                    rows_from(path, split)
            with self.assertRaises(ValueError):
                compare(load(path), {})
            with self.assertRaises(ValueError):
                compare(load(path), {30400000: dict(row, tilt=45)})
            path.write_text(json.dumps(row) + "\n" + json.dumps(row))
            with self.assertRaises(ValueError):
                load(path)

    @unittest.skipUnless(find_spec("torch"), "Optional training framework")
    def test_export_rejects_invalid_layers_and_nonfinite_values(self):
        import torch
        from torch import nn

        with self.assertRaises(ValueError):
            export_network(nn.Sequential(nn.Conv2d(1, 3, 7)), side=10)
        with self.assertRaises(ValueError):
            export_network(nn.Sequential(nn.BatchNorm1d(8)))
        model = nn.Sequential(nn.Linear(2, 1))
        with torch.no_grad():
            model[0].bias.fill_(float("nan"))
        with self.assertRaisesRegex(ValueError, "Nonfinite"):
            export_network(model)
