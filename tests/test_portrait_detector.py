"""Stationary setup supervision, camera isolation and grayscale Core ML inputs."""

import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision.portrait_detector import crop, read, samples, valid

HAS_CV = importlib.util.find_spec("cv2") is not None
HAS_TORCH = importlib.util.find_spec("torch") is not None


class PortraitSetupTests(unittest.TestCase):
    def test_patch_centers_and_bounds(self):
        frame = np.arange(192 * 464, dtype=np.uint8).reshape(192, 464)
        for x, y in ((15.3, 15.2), (447.1, 175.9), (310, 146)):
            image, center = crop(frame, (x, y))
            self.assertEqual(image.shape, (32, 32))
            np.testing.assert_equal(center, [int(x) + 0.5, int(y) + 0.5])
            self.assertEqual(image[15, 15], frame[int(y), int(x)])
        for xy in ((14, 15), (15, 14), (448, 15), (15, 176), (np.nan, 16)):
            with self.assertRaises(ValueError):
                crop(frame, xy)

    def test_wrong_mode_station_or_family_fails_before_loading_images(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            meta = root / "inputs/train/test.json"
            label = root / "answers/train/test.json"
            for path in (meta, label):
                path.parent.mkdir(parents=True)
            label.write_text(json.dumps(dict(family="a", miss=False)))
            for mode, station in (("portrait", "faceOn"), ("horizontal", "trailArm")):
                meta.write_text(json.dumps(dict(mode=mode, station=station)))
                with self.assertRaisesRegex(ValueError, "station"):
                    read(root, "train", "test", "a", False)
            meta.write_text(json.dumps(dict(mode="portrait", station="trailArm")))
            for family, miss in (("a", True), ("b", False)):
                with self.assertRaisesRegex(ValueError, "family"):
                    read(root, "train", "test", family, miss)

    def test_setup_confidence_position_and_diameter_guards(self):
        self.assertTrue(valid(np.array([1, 0, 0, 0])))
        for p in (
            [0, 0, 0, 0],
            [3, 2.1, 0, 0],
            [2, 0, -3, 0],
            [2, 0, 0, -2],
            [2, 0, 0, 3],
            [2, np.nan, 0, 0],
        ):
            self.assertFalse(valid(np.array(p)))

    @unittest.skipUnless(HAS_CV, "OpenCV required")
    def test_distractors_exclude_ball_and_positives_decode_to_the_center(self):
        y, x = np.ogrid[:192, :464]
        frame = np.zeros((192, 464), np.uint8)
        frame[(x - 321) ** 2 + (y - 146) ** 2 <= 36] = 255
        frame[70:75, 100:105] = 175
        rng = np.random.default_rng(4232)
        for _ in range(10):
            rows = list(samples(frame, [321, 146, 12], rng))
            self.assertEqual([p[0] for _, p in rows], [1, 1, 0, 0])
            for image, (positive, dx, dy, d) in rows:
                if positive:
                    v, u = np.where(image == 255)
                    self.assertAlmostEqual(u.mean() - 15.5, 4 * dx)
                    self.assertAlmostEqual(v.mean() - 15.5, 4 * dy)
                    self.assertAlmostEqual(11 + 6 * d, 12)
                else:
                    self.assertFalse(np.any(image == 255))
            self.assertTrue(np.any(rows[-1][0] == 175))


@unittest.skipUnless(HAS_TORCH, "Torch required")
class PortraitExportTests(unittest.TestCase):
    def test_gray_input_matches_original_repeated_rgb_for_each_network(self):
        import torch

        from vision.models.active.ball import BallNet, DenseBall, PrecisionNet
        from vision.portrait_detector_export import GrayInput, reference

        with torch.inference_mode():
            for net, shape in (
                (BallNet(), (1, 1, 32, 32)),
                (PrecisionNet(), (1, 2, 32, 32)),
                (DenseBall(), (1, 2, 96, 232)),
            ):
                net.eval()
                pixels = torch.randint(0, 256, shape).float()
                result = GrayInput(net)(pixels)
                if isinstance(net, PrecisionNet):
                    result[:, 3:] = result[:, 3:].clamp(-4.5, 2)
                torch.testing.assert_close(
                    result, reference(net, pixels), rtol=1e-5, atol=1e-5
                )


if __name__ == "__main__":
    unittest.main()
