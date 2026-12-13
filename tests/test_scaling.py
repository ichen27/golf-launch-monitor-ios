import importlib.util
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision.scale_score import comparison, score_clip, summarize

VISION = all(importlib.util.find_spec(pkg) for pkg in ("torch", "cv2"))


class ScalingScoreTests(unittest.TestCase):
    def setUp(self):
        self.clip = dict(
            seed=1,
            frames=6,
            exposure=0.002,
            miss=False,
            foam=False,
            camera=dict(eye=[-2, 0, 1], aim=[0, 0, 0.2], focal=900),
            shot=[100, 10, 1],
        )

    def test_thresholds_failures_and_boundaries(self):
        results = []
        for i, launch in enumerate(
            ([103, 8.5, 2.5], None, [205, 10, 1], [99, 10, -0.501])
        ):
            with patch("vision.scale_score.measure", return_value=([], launch)):
                results.append(score_clip(dict(self.clip, seed=i), []))
        stats = summarize(results)
        self.assertEqual(stats["long"], dict(total=4, passed=1, no_read=1))
        self.assertEqual(stats["speed_boundary"], 1)
        self.assertEqual(stats["speed_percentiles"][-1], 105)
        self.assertAlmostEqual(stats["mae"][0], 109 / 3)

    def test_control_with_no_shot_and_separate_foam(self):
        with patch("vision.scale_score.associate", return_value=(None, [0] * 5)):
            control = score_clip(dict(self.clip, miss=True, foam=True, shot=None), [])
            foam = score_clip(dict(self.clip, foam=True), [])
        stats = summarize([control, foam])
        self.assertEqual(stats["control"], dict(total=1, linked=1))
        self.assertEqual(stats["foam"], dict(total=1, linked=1))
        self.assertEqual(stats["total"], 0)
        self.assertIsNone(stats["mae"])

    def test_teacher_selection_uses_dev_only(self):
        from vision.scale_study import NAMES, select_teachers

        records = {
            label: dict(best_epoch=2, history=[{}, dict(dev_mae_px=[0, i, 0])])
            for i, label in enumerate(NAMES)
        }
        self.assertEqual(select_teachers(records), ["B", "C"])

    def test_replay_requires_published_weights_and_does_not_train(self):
        import json

        from vision.scale_study import run

        with tempfile.TemporaryDirectory() as folder, patch("subprocess.run") as call:
            root = Path(folder)
            (root / "A.pt").write_bytes(b"incorrect")
            manifest = root / "training.json"
            manifest.write_text(
                json.dumps(
                    {
                        "A": dict(
                            name="A",
                            teachers=[],
                            history=[{}] * 4,
                            batch=256,
                            sha256="bad",
                        )
                    }
                )
            )
            with self.assertRaisesRegex(ValueError, "Unexpected checkpoint"):
                run(root, root / "replay", "cpu", manifest)
            call.assert_not_called()

    def test_chart_includes_every_model_and_checkable_totals(self):
        from xml.etree import ElementTree

        from vision.scale_chart import LABELS, render

        results = {
            k: dict(
                summary=dict(
                    total=4, passed=2, no_read=1, speed_percentiles=[0, 2, 3, 4]
                )
            )
            for k in LABELS
        }
        training = {k: dict(parameters=1000, teachers=["B", "D"]) for k in LABELS}
        chart = ElementTree.fromstring(render(results, training, {}))
        self.assertEqual(list(chart.itertext()).count("50.0%"), len(LABELS))
        results["C"]["summary"]["no_read"] = 3
        with self.assertRaisesRegex(ValueError, "shot count"):
            render(results, training, {})

    def test_released_study_is_paired_and_chart_matches(self):
        import json

        from vision.scale_chart import render
        from vision.scale_study import select_teachers

        folder = Path(__file__).resolve().parents[1] / "examples" / "scaling"

        def load(name):
            return json.loads((folder / f"{name}.json").read_text())

        training = load("training")
        manifest = {
            name: digest
            for digest, name in (
                line.split()
                for line in (folder / "SHA256SUMS").read_text().splitlines()
            )
        }
        self.assertEqual(training["student"]["teachers"], select_teachers(training))
        for label, record in training.items():
            self.assertEqual(manifest[label + ".pt"], record["sha256"])
        for name, first in (("regression", 6400000), ("fresh", 6400240)):
            data = load(name)
            self.assertEqual(data["teachers"], select_teachers(training))
            models = data["results"]
            self.assertEqual(set(models), set(training) | {"baseline", "ensemble"})
            for model in models.values():
                shots = model["shots"]
                self.assertEqual(
                    [r["seed"] for r in shots], list(range(first, first + 240))
                )
                stats = summarize(shots)
                for key in (
                    "total",
                    "passed",
                    "no_read",
                    "long",
                    "short",
                    "control",
                    "foam",
                ):
                    self.assertEqual(stats[key], model["summary"][key])
        chart = render(load("fresh")["results"], training, load("benchmark"))
        self.assertEqual((folder / "comparison.svg").read_text(), chart)

    def test_pairing(self):
        items = [dict(seed=i, kind="regulation", passed=bool(i)) for i in range(2)]
        with self.assertRaises(ValueError):
            comparison(items, items[::-1])
        changes = comparison([dict(r, passed=True) for r in items], items)
        self.assertEqual((changes["gained"], changes["lost"]), (1, 0))


@unittest.skipUnless(VISION, "Optional PyTorch and OpenCV dependencies")
class ScalingModelTests(unittest.TestCase):
    def test_context_and_edges(self):
        from vision.scale_data import window

        frames = [np.full((32, 32, 3), i, np.uint8) for i in range(5)]
        for i, expected in [
            (0, [0, 0, 0, 1, 2]),
            (2, [0, 1, 2, 3, 4]),
            (4, [2, 3, 4, 4, 4]),
        ]:
            np.testing.assert_array_equal(
                window(frames, i, (15.5, 15.5))[:, 0, 0, 0], expected
            )

    def test_split_guards(self):
        from vision.scale_train import read_batches, training_set

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name in ("fresh", "regression"):
                with self.assertRaises(ValueError):
                    training_set(root, name)
            (root / "train").mkdir()
            with self.assertRaisesRegex(ValueError, "Incomplete"):
                list(read_batches(root, "train"))
            np.savez(
                root / "train" / "00000.npz",
                x=np.zeros((1, 5, 32, 32, 3), np.uint8),
                rows=np.zeros((1, 8)),
                counts=[1],
                seeds=[6400000],
                meta="[]",
            )
            with self.assertRaisesRegex(ValueError, "mixed split"):
                list(read_batches(root, "train"))

    def test_identical_control_and_five_frame_weights(self):
        import torch

        from vision.scale_models import Refiner

        with torch.no_grad():
            net = Refiner("C").eval()
            x = torch.randint(256, (2, 5, 32, 32, 3), dtype=torch.uint8)
            b = torch.tensor([[12.0, 0.95], [14.0, 0.7]])
            original = net(x, b)
            repeated = net(x[:, 2:3].expand_as(x), b)
            net.encoder.name = "C1"
            torch.testing.assert_close(net(x, b), repeated)
            self.assertFalse(torch.equal(original, repeated))

    def test_sizes_and_checkpoint_roundtrip(self):
        import torch

        from vision.scale_models import NAMES, Refiner
        from vision.scale_train import restore

        with torch.device("meta"):
            sizes = [
                sum(p.numel() for p in Refiner(name).parameters()) for name in NAMES
            ]
        self.assertEqual(sizes, sorted(sizes))
        self.assertEqual(sizes[2], sizes[3])
        self.assertGreater(sizes[-1], 280_000_000)
        with tempfile.TemporaryDirectory() as directory, torch.no_grad():
            net = Refiner("A").eval()
            x = torch.randint(256, (2, 5, 32, 32, 3), dtype=torch.uint8)
            b = torch.tensor([[13.0, 0.93], [11.0, 0.9]])
            root = Path(directory)
            torch.save(dict(name="A", weights=net.state_dict()), root / "A.pt")
            result = restore(root, "A", "cpu")(x, b)
            torch.testing.assert_close(net(x, b), result)
            self.assertTrue((result.abs() <= 2).all())
