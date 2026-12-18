import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision.omni_device import (
    edge_check,
    floor_points,
    inspect_device,
    orange_check,
    prescription,
    timeline,
)


class TestDeviceCamera(unittest.TestCase):
    def test_prescription(self):
        shot = dict(
            capture=dict(
                camera="Back Camera",
                width=1920,
                height=1080,
                fps=240,
                iso=240,
                exposure=0.001,
            ),
            calibration=dict(
                focal=705,
                height=0.85,
                up=[0, 1, 0],
                k1=0,
                readout=0,
                tee=0,
                ball=dict(x=500, y=455),
                target=dict(x=510, y=340),
            ),
        )
        setup = prescription(shot)
        self.assertIsNone(setup["measured_readout_s"])
        self.assertIsNone(setup["measured_distortion"])
        self.assertEqual(setup["phone"]["iso"], 240)
        self.assertEqual(setup["camera"]["width"], 960)
        target = floor_points(setup["camera"], [510, 340])
        np.testing.assert_allclose(target[1:], 0, atol=1e-12)
        self.assertGreater(target[0], 0)
        with self.assertRaises(ValueError):
            floor_points(setup["camera"], [550, 80])
        shot["capture"]["demo"] = True
        with self.assertRaises(ValueError):
            prescription(shot)

    def test_frame_alignment(self):
        pts = np.arange(48) / 240
        pts[5:] += 0.001
        analysis = dict(
            times=pts.tolist(), launch=dict(impactSeconds=pts[21] + 0.00025)
        )
        timing = timeline(analysis, pts)
        self.assertEqual(timing["anchor_frame"], 21)
        self.assertEqual((timing["first_frame"], timing["last_frame"]), (15, 30))
        self.assertAlmostEqual(timing["times_from_impact_s"][6], -0.00025)
        with self.assertRaises(ValueError):
            timeline(analysis, pts + 0.001)
        with self.assertRaises(ValueError):
            timeline(analysis, pts[1:])

    def test_orange_ball(self):
        rgb = np.zeros((1, 64, 64, 3), np.uint8)
        y, x = np.ogrid[:64, :64]
        rgb[0, (x - 32) ** 2 + (y - 31) ** 2 <= 7**2] = [210, 70, 10]
        checks = orange_check(rgb, [32.5, 31.5])
        self.assertEqual(len(checks), 3)
        for result in checks:
            self.assertAlmostEqual(result["offset_px"], np.sqrt(0.5))
            self.assertAlmostEqual(result["area_diameter_px"], 14, delta=0.4)

    def test_curved_edge_and_missing_contrast(self):
        y, x = np.ogrid[:140, :240]
        curve = 70 + 1.5 * (1 - ((x - 120) / 100) ** 2)
        gray = 30 + 170 / (1 + np.exp((y - curve) / 0.45))
        segment = [[20, 70], [220, 70]]
        result = edge_check(gray, segment, 670)
        self.assertAlmostEqual(result["bow_px"], 1.5, delta=0.1)
        self.assertGreater(result["accepted"], 150)
        self.assertIsNone(edge_check(gray * 0.01, segment, 670))

    def test_split_checked_before_reading_record(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)
            for split in ("test", "blind", "train", "holdout"):
                (path / "case.json").write_text(json.dumps(dict(split=split)))
                with self.assertRaisesRegex(ValueError, "Development"):
                    inspect_device(path, {})
