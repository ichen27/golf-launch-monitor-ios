"""Check the published synthetic captures without a GPU or an Isaac Sim install."""

import hashlib
import io
import json
import unittest
import zipfile
from pathlib import Path

import numpy as np

from vision.omni_render import CLASSES

EXAMPLES = Path(__file__).resolve().parents[1] / "examples" / "omniverse"


class CaptureExamples(unittest.TestCase):
    def test_rtx_downloads_match_visibility_report(self):
        report = json.loads((EXAMPLES / "rtx-report.json").read_text())
        self.assertEqual(set(report["scenes"]), {"driver", "7-iron", "whiff"})
        total = 0
        for scene, row in report["scenes"].items():
            with self.subTest(scene=scene):
                path = EXAMPLES / f"rtx-{scene}.zip"
                self.assertEqual(path.name, row["filename"])
                digest = hashlib.sha256(path.read_bytes()).hexdigest()
                self.assertEqual(digest, row["archiveSHA256"])
                with zipfile.ZipFile(path) as archive:
                    info = json.loads(archive.read("complete.json"))
                    self.assertEqual(info["frames"], 16)
                    self.assertEqual(info["planHash"], row["planHash"])
                    self.assertEqual(tuple(info["classes"]), CLASSES)
                    self.assertEqual(len(row["visibility"]), 16)
                    for i, stats in enumerate(row["visibility"]):
                        payload = io.BytesIO(archive.read(f"{i:03}.npz"))
                        with np.load(payload, allow_pickle=False) as packet:
                            self.assertEqual(set(packet.files), {"rgb", "coverage"})
                            rgb, mask = packet["rgb"], packet["coverage"]
                        for image in (rgb, mask):
                            self.assertEqual(image.shape, (540, 960, 3))
                            self.assertEqual(image.dtype, np.uint8)
                        self.assertGreater(np.ptp(rgb), 10)
                        areas = mask.sum(axis=(0, 1)) / 255
                        for name, area in zip(CLASSES, areas, strict=True):
                            self.assertGreater(area, 0)
                            self.assertAlmostEqual(area, stats["coveragePixels"][name])
                        total += 1
        self.assertEqual(total, report["frameCount"])
