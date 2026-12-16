import unittest
from importlib.util import find_spec

import numpy as np

from vision import strike_club_ml as ml


class StrikeClubCropTests(unittest.TestCase):
    def test_crops_follow_edge_time_and_bias_towards_head(self):
        frame = np.tile(np.arange(960, dtype=np.uint8), (540, 1))
        frames = [frame + k for k in range(5)]
        p = {
            "rest": [200, 270, 16],
            "clubPoints": [[90.0, 270, k / 240, 33] for k in range(1, 5)],
        }
        head, shaft = ml.images(p, frames)
        self.assertEqual(head.shape, (3, 32, 32))
        np.testing.assert_array_equal(head[:, 15, 0], [47, 48, 49])
        np.testing.assert_array_equal(head[:, 30, -1], [109, 110, 111])
        np.testing.assert_array_equal(head, shaft)
        p["clubPoints"][-1][2] = 0
        self.assertIsNone(ml.images(p, frames))
        self.assertIsNone(ml.images({}, frames))

    def test_rejects_split_relabeling_and_duplicate_seeds(self):
        row = {
            "ref": {"seed": ml.BASE["train"], "panel": "core"},
            "split": "train",
            "tilt": 58,
            "shutter": 6000,
            "pred": {},
        }
        ml.validate(row, "train")
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            ml.collect([row, row], "train")
        for split in ("dev", "test"):
            with self.assertRaises(ValueError):
                ml.validate({**row, "split": split}, "train")
        row["ref"]["seed"] = ml.BASE["dev"]
        with self.assertRaises(ValueError):
            ml.validate(row, "train")


@unittest.skipUnless(find_spec("torch"), "Optional neural training dependencies")
class StrikeClubNetworkTests(unittest.TestCase):
    def test_luma_only_models_have_matching_input_output_contract(self):
        import torch

        from vision.strike_network import export_network

        torch.set_num_threads(1)
        pixels = np.arange(3072, dtype=np.uint8).reshape((3, 32, 32))
        example = ml.Example(pixels, pixels.copy(), True, np.array([1, 2, np.nan, 4]))
        values, labels, _, mask = ml.tensors([example])
        self.assertEqual(labels.tolist(), [2, 0])
        self.assertEqual(mask[0].tolist(), [True, True, False, True])
        torch.testing.assert_close(values[0], values[1])
        torch.testing.assert_close(values[0].mean((1, 2)), torch.zeros(3))
        for large in (False, True):
            model = ml.model(large)
            net = export_network(model, side=32, channels=3)
            self.assertEqual(net["inputs"], 3072)
            self.assertEqual(net["outputs"], 7)
            self.assertEqual(tuple(model(values).shape), (2, 7))

    def test_unsupported_corrections_are_removed_at_export(self):
        import torch

        blank = np.zeros((3, 32, 32), dtype=np.uint8)
        examples = [ml.Example(blank, blank, False, np.array([1.5, 0, np.nan, 0]))] * 50
        net = ml.model(False)
        with torch.no_grad():
            net[-1].weight.zero_()
            net[-1].bias.copy_(torch.tensor([-4, 4, -4, 1, 1, 1, 1]))
        result = ml.score(net, ml.tensors(examples), examples)
        self.assertTrue(result["metrics"]["club_mps"]["enabled"])
        self.assertNotIn("face_deg", result["metrics"])
        self.assertEqual(net[-1].bias[3:].tolist(), [1.5, 0.0, 0.0, 0.0])
