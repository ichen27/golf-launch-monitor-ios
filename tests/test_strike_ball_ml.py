import json
import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from vision.strike_ball_ml import (
    BASE,
    SIDE,
    _development,
    _examples,
    crop,
    network,
)
from vision.strike_scene import make_shot


class StrikeBallMLTests(unittest.TestCase):
    def test_even_crop_has_half_pixel_center_and_no_edge_padding(self):
        image = np.arange(50 * 60).reshape(50, 60)
        patch = crop(image, [25.94, 22.01])
        np.testing.assert_array_equal(patch, image[9:37, 12:40])
        self.assertIsNone(crop(image, [12.99, 20]))
        self.assertIsNone(crop(image, [35, 36]))

    def test_selection_rejects_mixed_split_or_mislabeled_seed(self):
        with TemporaryDirectory() as root:
            path = Path(root) / "audit.jsonl"
            for split, seed in [("train", BASE["dev"]), ("dev", BASE["train"])]:
                path.write_text(
                    json.dumps(dict(split=split, ref=dict(seed=seed, panel="core")))
                )
                with self.assertRaisesRegex(ValueError, "development"):
                    _development(path)

    @unittest.skipUnless(find_spec("cv2"), "Optional synthetic renderer")
    def test_rendered_supervision_includes_club_and_mat_negatives(self):
        shot = make_shot(BASE["train"], "core")
        rows = list(_examples(shot, 58, 1 / 6000, True))
        self.assertGreater(sum(t[0] == 0 for _, t, _ in rows), 2)
        self.assertGreater(sum(t[0] == 1 for _, t, _ in rows), 2)
        for pixels, target, raw in rows:
            self.assertEqual(pixels.shape, (SIDE, SIDE))
            self.assertEqual(pixels.dtype, np.uint8)
            if target[0]:
                self.assertLess(np.max(np.abs(target[1:3])), 1.5)
                self.assertTrue(12 <= target[3] * 3 + 18 <= 24)
                self.assertLess(np.max(np.abs(raw[:2])), 1)

    @unittest.skipUnless(find_spec("torch"), "Optional training framework")
    def test_both_backbones_export_pixel_only_networks(self):
        from vision.strike_network import export_network

        sizes = []
        for deep in (False, True):
            model = network(deep)
            payload = export_network(model, side=SIDE, channels=1)
            self.assertEqual(payload["inputs"], SIDE**2)
            self.assertEqual(payload["outputs"], 4)
            sizes.append(sum(p.numel() for p in model.parameters()))
        self.assertLess(*sizes)
