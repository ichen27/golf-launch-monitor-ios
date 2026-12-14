import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision.scene import Camera
from vision.temporal_predict import records, sha, solve
from vision.trajectory_fit import fit

VISION = all(importlib.util.find_spec(k) for k in ("cv2", "torch"))


class PublishedResultsTests(unittest.TestCase):
    def test_round_matches_training_and_paired_counts(self):
        root = Path(__file__).resolve().parents[1] / "examples" / "temporal"
        frozen = root / "frozen.json"
        models = set(json.loads(frozen.read_text())["models"])
        runs = json.loads((root / "training.json").read_text())
        self.assertEqual(models, set(runs))
        self.assertEqual(len(models), 22)
        for name, run in runs.items():
            with self.subTest(name=name):
                best = min(run["history"], key=lambda r: sum(r["mae"]))
                self.assertEqual(run["selected"], best["epoch"])
                self.assertEqual(len(run["history"]), run["epochs"])
        for file, scale in [("development", 1), ("test", 5)]:
            report = json.loads((root / f"{file}.json").read_text())
            scores = report["scores"]
            self.assertEqual(report["freeze_sha256"], sha(frozen))
            self.assertEqual(set(scores), models | {"baseline", "original"})
            for name, row in scores.items():
                self.assertEqual(row["control"]["whiffs"], 40 * scale)
                for group, n in [("core", 240), ("stress", 60), ("foam", 60)]:
                    with self.subTest(file=file, name=name, group=group):
                        stats = row[group]
                        self.assertEqual(stats["attempts"], n * scale)
                        self.assertEqual(
                            stats["passed"]
                            + stats["no_reads"]
                            + stats["inaccurate_reads"],
                            stats["attempts"],
                        )
                        pair = stats["paired_success"]
                        self.assertEqual(
                            stats["passed"] - scores["baseline"][group]["passed"],
                            pair["gains"] - pair["losses"],
                        )
            for seed in (417, 819):
                a, b = f"transformer-96000-{seed}", f"transformer-4000-{seed}"
                pair = report["paired"][f"{a} vs {b}"]["core"]
                net = scores[a]["core"]["passed"] - scores[b]["core"]["passed"]
                self.assertEqual(net, pair["gains"] - pair["losses"])
                self.assertAlmostEqual(pair["delta"], net / (240 * scale))


class MeasurementTests(unittest.TestCase):
    def test_calibrated_foam(self):
        cam = Camera(np.array([-2.5, 0.65, 0.9]), np.array([0.2, 0, 0.4]), 880)
        origin = np.array([0.0, 0.0, 0.023335])
        velocity = np.array([30.0, 0.8, 8.0])
        speed = np.linalg.norm(velocity)
        for mass in [4, 7, 9, 13]:
            rate = 0.5 * 1.184 * 0.35 * np.pi * 0.0213**2 * 1000 / mass * speed
            path = []
            for i in range(9, 27):
                t = (i - 7.5) / 240
                xyz = (
                    origin
                    + velocity * np.log1p(rate * t) / rate
                    - [0, 0, 4.903325 * t * t]
                )
                path.append([i, *cam.project(xyz), 0.99])
            launch = fit(cam, cam.project(origin), path, foam_grams=mass)
            self.assertAlmostEqual(launch[0], speed / 0.44704, places=3)
        with self.assertRaises(ValueError):
            fit(cam, None, [], foam_grams=0)

    def test_missing_detections_stay_missing(self):
        self.assertIsNone(solve(({}, [], [], None, True)))

    def test_manifest_and_cache(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            folder = root / "dev"
            folder.mkdir()
            manifest = root / "manifest.json"
            manifest.write_text('{"sample":{}}')
            lock = dict(count=1, inputs_sha256=sha(manifest))
            with self.assertRaises(ValueError):
                list(records(root, "dev", lock))
            target = folder / "sample.json"
            target.write_text(json.dumps(dict(uid="sample", manifest="wrong")))
            with self.assertRaises(ValueError):
                list(records(root, "dev", lock, manifest))
            target.write_text(json.dumps(dict(uid="sample", manifest=sha(manifest))))
            self.assertEqual(
                list(records(root, "dev", lock)),
                list(records(root, "dev", lock, manifest)),
            )


@unittest.skipUnless(VISION, "optional PyTorch and OpenCV")
class TemporalTests(unittest.TestCase):
    @staticmethod
    def sample(n):
        return dict(
            features=[[i, 400 + i, 300 - i, 0.002, 0.003, 900] for i in range(n)],
            embedding=[[0.0] * 198] * n,
            track=[True] * n,
        )

    def test_alignment_and_padding(self):
        from vision.temporal_predict import windows

        for n in (4, 9, 11, 22, 33):
            x, i, j, ids = windows(self.sample(n))
            self.assertEqual(set(ids), set(range(n)))
            self.assertTrue((x[i, j, 203] == 1).all())
            self.assertTrue(np.all(x[x[:, :, 203] == 0] == 0))
            self.assertGreater(x[0, 1, 204], 0)
            self.assertLess(x[0, 1, 205], 0)

    def test_forward_backward_and_fixed_points(self):
        import torch

        from vision.temporal_models import SIZES, Head, objective
        from vision.temporal_predict import corrections, windows

        short = self.sample(4)
        x = torch.from_numpy(windows(short)[0])
        for name in SIZES:
            model = Head(name)
            d = corrections(model, [short, dict(track=[]), self.sample(27)])
            self.assertIsNone(d[1])
            self.assertEqual(d[2].shape, (27, 3))
            self.assertTrue((d[2] == 0).all())
            output = model(x)
            loss = objective(output, x[:, :, 203:204].expand(-1, -1, 5), x, name)
            loss.backward()
            self.assertTrue(torch.isfinite(loss))
            self.assertGreater(model.out[-1].bias.grad.abs().sum().item(), 0)

    def test_frame_control_independent_of_neighbors(self):
        import torch

        from vision.temporal_models import Head
        from vision.temporal_predict import windows

        data = torch.from_numpy(windows(self.sample(8))[0])
        model = Head("frame")
        torch.nn.init.normal_(model.out[-1].weight)
        changed = data.clone()
        changed[:, 1:] = 1
        changed[:, 0, 204:] = 6
        torch.testing.assert_close(model(data)[:, 0], model(changed)[:, 0])


if __name__ == "__main__":
    unittest.main()
