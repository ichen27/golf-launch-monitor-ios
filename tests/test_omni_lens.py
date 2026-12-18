import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision.omni_lens import compare, development_summary, matched_profile, measure_rgb
from vision.omni_phone import PhoneCamera


class LensComparison(unittest.TestCase):
    def test_matching_mode_keeps_corrections_off(self):
        profile = matched_profile()
        self.assertEqual((profile.width, profile.height, profile.fps), (960, 540, 240))
        self.assertAlmostEqual(profile.focal_px, 677.273, places=3)
        self.assertEqual(profile.exposure_s, 0.000999)
        self.assertEqual(
            (profile.k1, profile.readout_s, profile.blur_sigma_px), (0, 0, 0)
        )
        self.assertEqual(profile.rgb_gain, (1, 1, 1))
        self.assertEqual(profile.observation_count, 14)
        camera = PhoneCamera(matched_profile(samples=8, readout_s=-0.0025))
        self.assertEqual(len(camera.offsets), 8)
        with self.assertRaises(ValueError):
            matched_profile(iso=125)

    def test_transition_and_temporal_units(self):
        rgb = np.empty((16, 540, 960, 3), np.uint8)
        rgb[:, :, :480] = 30
        rgb[:, :, 480:] = 210
        rgb[1::2] += 2
        report = compare(rgb)
        measured = report["measured"]
        self.assertAlmostEqual(measured["edge_width_p50_px"], 0.8, places=4)
        self.assertAlmostEqual(measured["flat_temporal_p50"], np.sqrt(2), places=4)
        self.assertAlmostEqual(measured["luma_p95_minus_p05"], 180, places=3)
        self.assertLess(report["delta_from_median"]["edge_width_p50_px"], 0)
        json.dumps(report, allow_nan=False)
        rgb[:, :, 478:482] = np.array([45, 80, 150, 190], np.uint8)[None, None, :, None]
        self.assertGreater(measure_rgb(rgb)["edge_width_p50_px"], 2)

    def test_missing_coverage_is_explicit(self):
        rgb = np.zeros((16, 540, 960, 3), np.uint8)
        report = compare(rgb)
        for key in ["edge_width_p50_px", "flat_temporal_p50"]:
            self.assertIsNone(report["measured"][key])
            self.assertIsNone(report["delta_from_median"][key])
        with self.assertRaises(ValueError):
            measure_rgb(rgb[:2])
        with self.assertRaises(ValueError):
            measure_rgb(rgb[:, :, :, 0])

    @patch("vision.omni_lens._decode")
    def test_development_filter_precedes_access(self, decode):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            for name in ("test", "blind", "holdout", "train", "dev"):
                folder = root / name
                folder.mkdir()
                (folder / "case.json").write_text(json.dumps(dict(split=name)))
            with self.assertRaises(FileNotFoundError):
                development_summary(root)
            decode.assert_not_called()
            record = dict(
                capture=dict(
                    camera="Back Camera",
                    fps=240,
                    width=1920,
                    height=1080,
                    iso=3432,
                    exposure=0.000999,
                ),
                calibration=dict(focal=677.272691),
            )
            (root / "dev" / "shot.json").write_text(json.dumps(record))
            decode.return_value = np.full((16, 540, 960, 3), 125, np.uint8)
            result = development_summary(root)
            self.assertEqual(result["clips"], 1)
            decode.assert_called_once_with(root / "dev" / "swing.mov")
            self.assertNotIn(str(root), json.dumps(result))
