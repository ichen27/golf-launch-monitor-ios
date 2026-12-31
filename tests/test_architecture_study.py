"""Synthetic checks for the Gaussian process, scoring and frozen inference."""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from tests.test_architecture_impact import _sample
from tests.test_hybrid_experiment import example
from vision.architecture import __main__ as cli
from vision.architecture import gaussian, study
from vision.hybrid import data
from vision.hybrid import experiment as old
from vision.hybrid import impact as law


class ProcessTests(unittest.TestCase):
    def test_likelihood_gradient(self):
        rng = np.random.default_rng(71)
        x = rng.normal(size=(8, 12))
        d = (x[:, :, None] - x[:, None, :]) ** 2
        logs = rng.normal(size=9) * 0.3
        args = (d, rng.normal(size=(12, 5)), rng.integers(1, 4, 12))
        _, g = gaussian._likelihood(logs, *args)
        for shift, gradient in zip(np.eye(len(logs)) * 1e-6, g, strict=True):
            left = gaussian._likelihood(logs - shift, *args)[0]
            right = gaussian._likelihood(logs + shift, *args)[0]
            self.assertAlmostEqual(gradient, (right - left) / 2e-6, places=5)

    def test_compression_keeps_every_observation(self):
        rng = np.random.default_rng(11)
        x = rng.normal(size=(530, 12))
        y = rng.normal(size=(530, 5))
        with patch.object(gaussian, "_CAP", 17):
            a, b, count = gaussian._summarize(x, y)
        self.assertLessEqual(len(a), 17)
        self.assertEqual(count.sum(), 530)
        np.testing.assert_allclose(count @ a, x.sum(axis=0))
        np.testing.assert_allclose(count @ b, y.sum(axis=0))

    def test_json_and_no_reads(self):
        x = [_sample(i) for i in range(34)]
        y = law.predict({"name": "unfit"}, x)
        y[:, 0] *= 0.98
        state = gaussian.fit("impulse_gp", x, y, None, 11)
        restored = json.loads(json.dumps(state, allow_nan=False))
        mixed = x + [x[0] | {"hand": "Left"}]
        result = gaussian.predict(restored, mixed)
        self.assertTrue(np.isnan(result[-1]).all())
        self.assertTrue(np.isfinite(result[:-1]).all())
        np.testing.assert_allclose(result[:-1], gaussian.predict(state, x))


class StudyTests(unittest.TestCase):
    def test_coverage_then_mean_optimizer_loss(self):
        rows = [dict(date=str(i)) for i in range(3)]
        pred = {
            ("conditioned_turf_soft", 11): np.ones((3, 1)),
            ("miss", 11): np.array([[np.nan], [0], [0]]),
            ("lucky", 11): np.zeros((3, 1)),
            ("lucky", 29): np.full((3, 1), 3.0),
            ("failed", 11): np.zeros((3, 1)),
        }
        status = {k: [1] if k[0] == "failed" else [] for k in pred}
        with patch.object(data, "targets", return_value=np.zeros((3, 1))):
            scores = study.summarize("ground", rows, pred, status)
        self.assertEqual(study.select(scores), study.BASE["ground"])
        self.assertAlmostEqual(scores["lucky"]["objective"], 0.5)
        self.assertEqual(scores["miss"]["paired"]["common"], 2)
        self.assertEqual(scores["miss"]["paired"]["better"], 2)
        self.assertIsNone(study.landing_comparator(scores))

    def test_date_and_inventory_guards(self):
        with self.assertRaisesRegex(ValueError, "Development"):
            study.compare("impact", [{"date": "today"}], {"today": -1})
        with self.assertRaisesRegex(ValueError, "after"):
            study.evaluate(
                [{"date": "2024"}], {"last_date": "2024"}, {"last_date": "2023"}
            )
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            for f in ("candidate", "control", "folds"):
                old.dump(folder / (f + ".json"), {"old": 1})
            info = dict(
                code=cli.code(),
                outputs={p.name: data.digest(p) for p in folder.iterdir()},
            )
            old.dump(folder / "manifest.json", info)
            with self.assertRaisesRegex(ValueError, "Reused"):
                cli.score([{"key": "old"}], folder)
            (folder / "candidate.json").write_text("{}")
            with self.assertRaisesRegex(ValueError, "Changed"):
                cli.restore(folder)

    def test_joint_frames_and_impact_comparator(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "example.json"
            p.write_text(json.dumps(example(1)))
            row = data.load([p])[0][0]
        other = row | {"normalized": [90] + row["normalized"][1:]}
        self.assertEqual(study._joint([other, row]), [1])

        def stat(err, miss=0):
            return dict(
                finished=True,
                seeds={
                    11: dict(
                        from_club=dict(
                            reads=10, no_reads=miss, landing_yd=dict(mae=err)
                        )
                    )
                },
            )

        self.assertEqual(
            study.landing_comparator({"a": stat(2), "b": stat(1), "c": stat(0.2, 1)}),
            "b",
        )

    def test_seeds_and_lookup(self):
        for stage in study.BASE:
            variants = list(study.variants(stage))
            self.assertEqual(len(variants), len(set(variants)))
            for name, seed in variants:
                self.assertIn(seed, study.SEEDS)
                self.assertTrue(callable(study.module(stage, name).predict))
        with self.assertRaises(ValueError):
            study.module("impact", "neural_ode")
