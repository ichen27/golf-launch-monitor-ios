"""Small fabricated RGB attempts only, with no dependency on captured clips."""

import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
from unittest.mock import patch

import numpy as np

from vision import rtx_register as reg
from vision.tee_registration import extract


def sequence(strike, *, indoor=False):
    count, hit = (176, 128) if indoor else (27, 18)
    pixels = np.zeros((count, 192, 192, 3), dtype=np.uint8)
    pixels[: hit + 1 if strike else count, 90:103, 90:103] = 255
    return pixels


class RegistrationTests(unittest.TestCase):
    def test_selected_frames(self):
        rgb = sequence(True)
        indices = [13, 16, 17, 18, 19, 20, 21]
        rgb[indices, 93:100, 93:100] = np.arange(7)[:, None, None, None] * 30
        expected = extract(rgb[indices])[0]
        np.testing.assert_equal(reg.vector(rgb), expected)
        other = sequence(False, indoor=True)
        other[np.asarray(indices) + 110] = rgb[indices]
        np.testing.assert_equal(reg.vector(other, indoor=True), expected)
        with self.assertRaises(ValueError):
            reg.vector(rgb[:-1])
        with self.assertRaises(ValueError):
            reg.vector(rgb.view(np.int8))

    def test_decision_cost_and_tie_breaking(self):
        y = np.array([True, False, True, True])
        best, grid = reg.choose_threshold(y, np.array([0.8, 0.6, 0.6, 0.55]))
        self.assertEqual(best, 0.8)
        self.assertEqual(len(grid), 16)
        with self.assertRaises(ValueError):
            reg.choose_threshold(~(y & False), np.ones(4))

    def test_camera_roster(self):
        obs = ("event", "trail", sequence(False))
        for rows in [[obs], [obs, obs]]:
            api = SimpleNamespace(clips=lambda *args: iter(rows))
            with patch.dict(sys.modules, {"vision.rtx_data": api}):
                with self.assertRaises(ValueError):
                    reg.measurements(None, "dev")

    def test_blind_pipeline_with_prior(self):
        strike, still = sequence(True), sequence(False)
        attempts = ["strike", "practice", "whiff", "strike"]
        accessed = []

        def labels(root, split):
            accessed.append(split)
            return {
                split + str(i): {"kind": kind, "club": "driver" if i < 2 else "wedge"}
                for i, kind in enumerate(attempts)
            }

        def clips(root, split):
            for view in reg.VIEWS:
                for i in reversed(range(len(attempts))):
                    yield (
                        split + str(i),
                        view,
                        strike if attempts[i] == "strike" else still,
                    )

        api = SimpleNamespace(
            clips=clips,
            labels=labels,
            indoor=lambda *args: (sequence(True, indoor=True), None, None),
        )
        with (
            TemporaryDirectory() as tmp,
            patch.dict(sys.modules, {"vision.rtx_data": api}),
        ):
            root = Path(tmp)
            dest = root / "register"
            width = len(reg.vector(strike))
            prior = root / "prior.npz"
            np.savez(
                prior,
                mean=np.zeros(width),
                scale=np.ones(width),
                weights=np.zeros(width + 1),
            )
            reg._train_archived(root, prior)
            self.assertEqual(accessed, ["train", "dev"])
            reg.predict(root)
            self.assertEqual(accessed, ["train", "dev"])
            pred = dest / "predictions.json"
            data = pred.read_bytes()
            pred.write_bytes(data + b" ")
            with self.assertRaisesRegex(ValueError, "changed"):
                reg.score(root)
            self.assertNotIn("test", accessed)
            pred.write_bytes(data)
            reg.score(root)
            self.assertEqual(accessed, ["train", "dev", "test"])
            report = reg.read(dest / "scores.json")
            for view in reg.VIEWS:
                self.assertEqual(report["views"][view], dict(tp=2, fn=0, tn=2, fp=0))
                self.assertEqual(
                    report["baseline_views"][view], dict(tp=2, fn=0, tn=0, fp=2)
                )
                self.assertEqual(
                    report["by_club"]["driver"][view], dict(tp=1, fn=0, tn=1, fp=0)
                )
                self.assertEqual(report["baseline_by_club"]["wedge"][view]["fp"], 1)
            (dest / "lead.npz").write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "changed"):
                reg.verify(dest)
