import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision import omni_pair as pair
from vision.omni_comparison import TICKS


def example(anchor=365):
    pts = np.arange(420) / 240
    pts[180:] += 0.0008
    return dict(
        camera=dict(width=960, height=540),
        phone=dict(fps=240, width=960, height=540),
        timing=dict(
            frame_count=len(pts),
            anchor_frame=anchor,
            anchor_pts_s=pts[anchor],
            app_impact_s=pts[anchor] + 0.0001,
            times_from_impact_s=(
                pts[anchor - 6 : anchor + 10] - pts[anchor] - 0.0001
            ).tolist(),
        ),
    ), pts


class PairTest(unittest.TestCase):
    def test_alignment_uses_device_prescription(self):
        for anchor in (365, 389):
            device, pts = example(anchor)
            rows = pair.correspondence(device, pts)
            self.assertEqual([r["tick"] for r in rows], TICKS)
            self.assertEqual(rows[TICKS.index(432)]["real_frame"], anchor)
            self.assertEqual(rows[0]["real_frame"], anchor - 360)
            self.assertAlmostEqual(rows[0]["delta_ms"], -0.8)
            self.assertLessEqual(max(abs(r["delta_ms"]) for r in rows), 2.1)

    def test_rejects_invalid_timestamps(self):
        device, pts = example()
        for broken in (pts[:-1], pts + 0.01, pts[::-1]):
            with self.assertRaises(ValueError):
                pair.correspondence(device, broken)
        device["timing"]["times_from_impact_s"][8] += 0.003
        with self.assertRaises(ValueError):
            pair.correspondence(device, pts)
        early, pts = example(350)
        with self.assertRaises(ValueError):
            pair.correspondence(early, pts)

    def test_cadence(self):
        entries = list(pair.playlist())
        self.assertEqual({row[0] for row in entries}, set(TICKS))
        self.assertEqual(
            [row[0] for row in entries if row[1] == "1× speed"], list(range(72, 448, 8))
        )
        self.assertEqual(
            [row[0] for row in entries if row[1] == "¼ speed"], list(range(72, 448, 2))
        )
        self.assertTrue(
            all(n == 2 for _, mode, _, n in entries if mode == "1/16 speed")
        )
        self.assertIn((432, "Impact", True, 50), entries)
        self.assertEqual(pair.period(432), "0 ms")

    def test_rejects_invalid_burst(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "burst.npy"
            np.save(p, np.zeros((16, 10, 10, 3), np.uint8))
            with self.assertRaises(ValueError):
                pair.load_burst(p)

    @unittest.skipIf(pair.Image is None, "Pillow unavailable")
    def test_crop_and_burst_mapping(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            image = pair.Image.new("RGB", (1920, 1080), "green")
            image.paste("red", (1280, 0, 1920, 1080))
            image.save(folder / "sharp-425-00.png")
            burst = np.broadcast_to(
                np.arange(16, dtype=np.uint8)[:, None, None, None], (16, 540, 960, 3)
            )
            sharp = pair.rendered(425, folder, burst)
            self.assertEqual(sharp.size, (928, 783))
            self.assertEqual(sharp.getextrema()[0], (0, 0))
            for tick in (426, 432, 441):
                frame = pair.rendered(tick, folder, burst)
                self.assertEqual(frame.getpixel((300, 300)), (tick - 426,) * 3)
