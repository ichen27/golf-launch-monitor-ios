import json
import sys
import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
from unittest.mock import Mock, patch

import numpy as np

from vision import rtx_ball as ball


def shot():
    camera = dict(eye=[0, 0, 0], matrix=np.eye(3), focal=600, width=192, height=192)
    frames = [
        dict(ball=[0, 0, 2], head=[-0.35, 0, 2], face=np.eye(3), shaft=[0, 1, 0])
        for _ in range(27)
    ]
    frames[4]["ball"] = [0, 0, -1]
    frames[16]["socket"] = [0, -0.3, 2]
    frames[17]["head"] = [0.04, 0, 2]
    frames[19]["ball"] = [0.05, 0, 2]
    frames[20]["ball"] = [1, 0, 2]
    return {"cameras": {"trail": camera}, "frames": frames}


def pixels():
    x = np.zeros((27, 192, 192, 3), np.uint8)
    y, u = np.mgrid[:192, :192]
    x[:, (u - 95.5) ** 2 + (y - 95.5) ** 2 < 40] = 255
    x[4] = 0
    return x


class BallTests(unittest.TestCase):
    def test_projection_and_possible_occlusion(self):
        t = ball.targets(shot(), "trail")
        self.assertEqual(t[0][0], "setup")
        np.testing.assert_allclose(t[0][1], [95.5, 95.5, 12.801])
        self.assertEqual(t[4], ("empty", None))
        self.assertEqual(t[16], ("possible_cover", None))
        self.assertEqual(t[17], ("possible_cover", None))
        self.assertEqual(t[19][0], "airborne")
        self.assertAlmostEqual(t[19][1][0], 110.5)
        self.assertEqual(t[20], ("outside_or_clipped", None))

    def test_coverage_is_not_conditional_accuracy(self):
        truth = {"A": {"shot": shot(), "club": "7i"}}
        decisions = {name: [None] * len(ball.FRAMES) for name in ball.EPOCHS}
        for v in decisions.values():
            v[0] = v[1] = [96.5, 95.5, 11.801, 0.8]
            v[ball.FRAMES.index(19)] = [110.5, 105.5, 12.801, 0.7]
        predictions = {"A": {"trail": decisions}}
        summary = ball.evaluate(truth, predictions, ["trail"])["trail"]
        self.assertEqual(summary["excluded"]["possible_cover"], 2)
        for model in summary["models"].values():
            self.assertEqual(model["all"]["eligible"], 14)
            self.assertEqual(model["all"]["returned"], 2)
            self.assertEqual(model["all"]["no_read"], 12)
            self.assertEqual(model["all"]["center_error_px"], 5.5)
            self.assertAlmostEqual(model["all"]["diameter_mae_px"], 0.5)
            self.assertEqual(model["by_club"]["7i"]["within_3px"], 1)
            self.assertEqual(model["false_on_empty"], 1)
            self.assertIsNone(model["rest"]["center_error_px"])
        decisions["BallNet"].pop()
        with self.assertRaisesRegex(ValueError, "Missing detector"):
            ball.evaluate(truth, predictions, ["trail"])
        with self.assertRaisesRegex(ValueError, "Incomplete test"):
            ball.evaluate(truth, predictions, ["lead", "trail"])

    @unittest.skipUnless(find_spec("cv2"), "Requires OpenCV")
    def test_training_reads_only_training_and_indoor(self):
        rgb = pixels()
        indoor = np.broadcast_to(rgb[0], (176, 192, 192, 3))
        data = SimpleNamespace(
            labels=Mock(return_value={"A": {"shot": shot()}}),
            clips=Mock(return_value=[("A", "trail", rgb)]),
            indoor=Mock(return_value=(indoor, [95.5, 95.5], 6.4)),
        )
        with patch.dict(sys.modules, {"vision.rtx_data": data}):
            result, count = ball.training(
                Path("fixture"), ["trail"], np.random.default_rng(1)
            )
        self.assertEqual(count, 1)
        data.labels.assert_called_once_with(Path("fixture"), "train")
        data.clips.assert_called_once_with(Path("fixture"), "train")
        data.indoor.assert_called_once_with(Path("fixture"), "trail")
        samples = result["trail"]
        self.assertEqual(len(samples["DenseBall"]), 5 + len(ball.INDOOR))
        self.assertEqual(len(samples["PrecisionNet"]), 2 * (4 + len(ball.INDOOR)))
        self.assertSetEqual({v[0] for _, v in samples["BallNet"]}, {0, 1})
        for key, shape in {
            "BallNet": (32, 32, 3),
            "DenseBall": (40, 40, 6),
            "PrecisionNet": (32, 32, 6),
        }.items():
            self.assertEqual(samples[key][0][0].shape, shape)

    @unittest.skipUnless(
        find_spec("cv2") and find_spec("torch"), "Requires Torch and OpenCV"
    )
    def test_prediction_never_opens_labels_and_freezes_decisions(self):
        import torch

        data = SimpleNamespace(
            VIEWS=["trail"],
            clips=Mock(return_value=[("A", "trail", pixels())]),
            labels=Mock(side_effect=AssertionError("Unexpected label access")),
        )
        with (
            TemporaryDirectory() as tmp,
            patch.dict(sys.modules, {"vision.rtx_data": data}),
        ):
            out = Path(tmp) / "ball"
            out.mkdir()
            _, classes, _ = ball.networks("cpu")
            saved = {}
            for name, cls in classes.items():
                file = out / f"trail-{name}.pt"
                net = cls().eval()
                with torch.no_grad():
                    for p in net.parameters():
                        p.zero_()
                    if name == "BallNet":
                        net.layers[-1].bias[0] = 3.0
                torch.save(net.state_dict(), file)
                saved[file.name] = {"sha256": ball.digest(file)}
            ball.save(out / "training.json", {"models": saved})
            ball.predict(Path(tmp), "cpu")
            data.clips.assert_called_once_with(Path(tmp), "test")
            path = out / "predictions.json"
            result = json.loads(path.read_text())["A"]["trail"]
            self.assertEqual(result["BallNet"][0][:3], [95.5, 95.5, 11])
            self.assertIsNone(result["BallNet"][1])
            self.assertTrue(
                all(len(row) == len(ball.FRAMES) for row in result.values())
            )
            path.write_text("{}")
            with self.assertRaisesRegex(ValueError, "Changed frozen"):
                ball.score(Path(tmp))
            data.labels.assert_not_called()
