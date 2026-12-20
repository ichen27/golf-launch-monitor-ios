import json
import sys
import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
from unittest.mock import Mock, patch

import numpy as np

from vision import portrait_detector, rtx_setup


def clip():
    # Deliberately off-center mark to distinguish locate from fixed center.
    y, x = np.ogrid[:192, :192]
    frames = np.zeros((27, 192, 192, 3), dtype=np.uint8)
    frames[0, (x - 69) ** 2 + (y - 74) ** 2 <= 36] = 240
    return frames


class SetupTests(unittest.TestCase):
    def test_patch_matches_native_portrait_convention(self):
        frame = np.arange(192 * 464, dtype=np.uint8).reshape(192, 464)
        for xy in ([15.2, 15.7], [87, 105], [175.75, 175.6]):
            crop, center = rtx_setup.patch(frame[:, :192], xy)
            expected, mark = portrait_detector.crop(frame, xy)
            np.testing.assert_array_equal(crop, expected)
            np.testing.assert_array_equal(center, mark)
        with self.assertRaises(ValueError):
            rtx_setup.patch(frame[:, :192], [176, 111])

    def test_reports_unconditional_and_matched_baseline(self):
        pred = {
            "A": {
                "trail": {
                    "seated": {"initial": [101, 100, 11], "refined": [100, 100, 12]},
                    "empty": {"refined": None},
                }
            },
            "B": {
                "trail": {
                    "seated": {"initial": [111, 100, 14], "refined": None},
                    "empty": {"refined": [114, 110, 10]},
                }
            },
        }
        records = {"A": {}, "B": {}}
        with patch.object(rtx_setup, "seated", return_value=(100, 100, 12)):
            summary = rtx_setup.evaluate(records, pred, ["trail"])["trail"]
        self.assertEqual(summary["initial"]["center_error_px"], 6)
        self.assertEqual(summary["initial_on_accepted"]["center_error_px"], 1)
        self.assertEqual(summary["refined"]["center_error_px"], 0)
        self.assertEqual(summary["refined"]["no_read"], 1)
        self.assertEqual(summary["refined"]["eligible"], 2)
        self.assertEqual(summary["false_on_empty"], 1)
        with self.assertRaisesRegex(ValueError, "Incomplete setup"):
            rtx_setup.evaluate(records, {"A": pred["A"]}, ["trail"])

    @unittest.skipUnless(find_spec("cv2"), "Requires OpenCV")
    def test_training_inputs_and_negative_crops(self):
        rgb = clip()
        data = SimpleNamespace(
            labels=Mock(return_value={"token": {}}),
            clips=Mock(return_value=[("token", "trail", rgb)]),
            indoor=Mock(
                return_value=(np.broadcast_to(rgb[0], (176, 192, 192, 3)), [69, 74], 6)
            ),
        )
        with (
            patch.dict(sys.modules, {"vision.rtx_data": data}),
            patch.object(rtx_setup, "seated", return_value=(69, 74, 12)),
        ):
            rows, events = rtx_setup.training(Path("fixture"), ["trail"])
        data.labels.assert_called_once_with(Path("fixture"), "train")
        data.clips.assert_called_once_with(Path("fixture"), "train")
        data.indoor.assert_called_once_with(Path("fixture"), "trail")
        self.assertEqual(events, 1)
        self.assertEqual(len(rows["trail"]), 4 * (1 + len(rtx_setup.INDOOR)))
        for image, label in rows["trail"]:
            self.assertEqual(image.shape, (32, 32))
            self.assertEqual(int(image.max() > 0), label[0])

    @unittest.skipUnless(
        find_spec("torch") and find_spec("cv2"), "Requires Torch and OpenCV"
    )
    def test_frozen_prediction_only_sees_images(self):
        import torch

        from vision.models.active.ball import BallNet

        torch.set_num_threads(2)
        data = SimpleNamespace(
            VIEWS=["lead"],
            clips=Mock(return_value=[("token", "lead", clip())]),
            labels=Mock(side_effect=AssertionError("Labels opened before scoring")),
        )
        with (
            TemporaryDirectory() as tmp,
            patch.dict(sys.modules, {"vision.rtx_data": data}),
        ):
            root = Path(tmp)
            out = root / "setup"
            out.mkdir()
            net = BallNet()
            with torch.no_grad():
                for parameter in net.parameters():
                    parameter.zero_()
                net.layers[-1].bias[0] = 3
            path = out / "lead.pt"
            torch.save(net.state_dict(), path)
            rtx_setup.save(
                out / "training.json",
                {"models": {"lead": {"sha256": rtx_setup.digest(path)}}},
            )
            rtx_setup.predict(root, "cpu")
            data.clips.assert_called_once_with(root, "test")
            file = out / "predictions.json"
            record = json.loads(file.read_text())["token"]["lead"]
            p = record["seated"]
            np.testing.assert_allclose(p["initial"][:2], [69, 74], atol=1)
            np.testing.assert_allclose(
                p["refined"][:2], np.array(p["initial"][:2]) + 0.5
            )
            self.assertIsNotNone(record["empty"]["refined"])
            file.write_text("{}")
            with self.assertRaisesRegex(ValueError, "Changed frozen"):
                rtx_setup.score(root)
            data.labels.assert_not_called()
