import json
import unittest
from collections import Counter
from pathlib import Path

import numpy as np

from vision.shot_matrix import CLUBS, MatrixSwing, cases, plan, sample


class ShotMatrixTests(unittest.TestCase):
    def test_coverage_and_separation(self):
        pairs = set(cases())
        self.assertEqual(len(pairs), 890)
        self.assertEqual(len(CLUBS), 33)
        self.assertEqual(
            {c.loft for c in CLUBS.values() if c.family == "wedge"},
            set(range(44, 65, 2)),
        )
        for c in (f"{n}i" for n in range(4, 10)):
            for k in (
                "full",
                "choke-down",
                "50%",
                "thin",
                "top",
                "chunk",
                "stinger",
                "shank",
            ):
                self.assertIn((c, k), pairs)
        seeds = set()
        for split, size in (("train", 4342), ("test", 979)):
            rows = list(plan(split))
            counts = Counter((c, k) for _, c, k, _ in rows)
            self.assertEqual(set(counts), pairs)
            self.assertEqual(sum(counts.values()), size)
            self.assertGreaterEqual(min(counts.values()), 4 if split == "train" else 1)
            for seed, _, _, _ in rows:
                self.assertNotIn(seed, seeds)
                seeds.add(seed)

    def test_published_trials(self):
        data = json.loads(
            (
                Path(__file__).resolve().parents[1] / "examples/shots/trials.json"
            ).read_text()
        )
        for key, split in (("training", "train"), ("tests", "test")):
            self.assertEqual(
                [(r["seed"], r["club"], r["kind"]) for r in data[key]],
                [(i, c, k) for i, c, k, _ in plan(split)],
            )
        self.assertEqual(
            {(r["club"], r["kind"]) for r in data["training"] if r["positive"]},
            set(cases()),
        )
        self.assertEqual(sum(r["positive"] for r in data["training"]), 96032)
        self.assertEqual(sum(r["tracked"] for r in data["tests"] if not r["miss"]), 867)
        self.assertFalse(any(r["linked"] and r["miss"] for r in data["tests"]))
        self.assertTrue(
            all(not r["foam"] and not r["miss"] for r in data["tests"] if r["passed"])
        )

    def test_partial_speed_and_shaft(self):
        for name in ("6i", "PW", "GW", "SW", "LW"):
            full = sample(name, "full", 4)
            self.assertLess(sample(name, "choke-down", 4)["length"], full["length"])
            for pct in [25, 50, 75] if name == "6i" else [10, 25, 35, 50, 60, 75, 90]:
                s = sample(name, f"{pct}%", 4)
                self.assertAlmostEqual(s["speed"], full["speed"] * pct / 100)

    def test_contact_and_motion(self):
        for kind in ("toe", "heel", "high-face", "low-face"):
            s = sample("7i", kind, 378)
            swing = MatrixSwing(s)
            displacement = swing.basis.T @ (swing.origin - swing.contact)
            np.testing.assert_allclose(
                displacement, [swing.radius, s["side"] / 1000, s["height"] / 1000]
            )
            self.assertGreater(swing.samples[5, 0], 0)
        miss = MatrixSwing(sample("Driver", "whiff", 55))
        self.assertTrue(np.all(miss.samples == miss.origin))

    def test_launch_conditions(self):
        for kind, sign in [("draw", -1), ("hook", -1), ("fade", 1), ("slice", 1)]:
            s = sample("Driver", kind, 47)
            self.assertGreater(s["shot"][4] * sign, 0)
            self.assertLess(s["path"] * sign, 0)
            self.assertGreater((s["face"] - s["path"]) * sign, 0)
        self.assertGreater(sample("6i", "shank", 2)["shot"][2], 30)
        self.assertLess(sample("6i", "chunk", 2)["loss"], 0.62)
        self.assertGreater(sample("LW", "flop", 2)["loft"], 60)
        self.assertLess(sample("4i", "stinger", 2)["loft"], 14)
        self.assertTrue(sample("SW", "chip", 4, True)["foam"])
        stress = sample("Driver", "400-yard", 27, True)
        self.assertFalse(stress["foam"])
        self.assertGreater(stress["shot"][0], 205)
        self.assertEqual(stress["wind"], 15)
