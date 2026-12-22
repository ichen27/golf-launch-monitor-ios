import csv
import json
import unittest
from pathlib import Path

import numpy as np

from vision.coverage_report import counts, examples, scene_rows
from vision.curriculum import (
    BAG,
    KINDS,
    MIN_MOTION,
    MIN_PAIRS,
    MIN_VIDEO,
    PAIRS,
    VERSION,
    VIDEO,
    block,
    capacity,
    check_cache,
    scenario,
    validate,
    verify_row,
    video_split,
)
from vision.models.deprecated import foam
from vision.paired_impact import generate, pairs
from vision.shot_matrix import MatrixSwing, training_plan


class CoverageTests(unittest.TestCase):
    def test_bag_and_shot_contract(self):
        expected = {"Driver", "PW"}
        expected.update(f"{loft}°" for loft in (48, 50, 52, 54, 56, 60))
        for letter, first in (("i", 4), ("H", 2), ("W", 3)):
            expected.update(f"{n}{letter}" for n in range(first, 10))
        self.assertEqual(set(BAG), expected)
        self.assertEqual(
            [BAG[f"{n}i"].loft for n in range(4, 10)], [22, 25, 28.5, 32.5, 37, 41.5]
        )
        self.assertEqual(
            set(KINDS),
            set(
                "full half three-quarter high stinger draw fade slice hook thin chunk shank chip open-face soft-high".split()
            ),
        )
        self.assertEqual((MIN_PAIRS, MIN_MOTION, MIN_VIDEO), (435, 870, 928))

    def test_realized_camera_blocks(self):
        for split, seed in VIDEO.items():
            with self.subTest(split=split):
                motion = split.startswith("motion-")
                a = block(split, 0)
                self.assertEqual(len(a["club"]), 870 if motion else 928)
                self.assertEqual(counts(a, True)["minimum_per_cell"], 1)
                self.assertEqual(
                    set(a["ground"]), {"mat", "fairway", "sand", "rough", "carpet"}
                )
                self.assertEqual(
                    set(a["color"]),
                    {"white", "yellow", "orange", "pink", "red", "lime"},
                )
                self.assertEqual(
                    set(a["light"]), {"day", "warm", "cool", "dim", "bright", "shade"}
                )
                self.assertEqual(
                    set(zip(a["venue"], a["net"])),
                    {
                        (v, d)
                        for v in ("room", "range", "simulator", "course")
                        for d in (0.0, 1.75, 2.5, 4.0)
                    },
                )
                self.assertEqual(video_split(seed), split)
                self.assertEqual(video_split(seed + capacity(split) - 1), split)
                with self.assertRaises(ValueError):
                    scenario(split, seed - 1)
        for split in ("train", "test"):
            extension = [
                row for row in training_plan(split) if row[0] >= VIDEO["shots-train"]
            ]
            self.assertEqual(len(extension), 928)
        for seed in (8000000, 10000000):
            with self.assertRaises(ValueError):
                generate(435, seed)

    def test_pairing_and_soft_iron_support(self):
        for key, (n, seed, extended) in PAIRS.items():
            with self.subTest(key=key):
                a = generate(n, seed, extended=extended)
                summary = counts(a, False)
                self.assertEqual(summary["cells"], 435)
                self.assertGreaterEqual(summary["minimum_per_cell"], n // 435)
                if key.startswith(("foam", "extended", "fusion")):
                    self.assertGreater(summary["soft_iron_EVA"]["7i"], 0)
                obs, real, _, _, _, delivery = pairs(a, True)
                np.testing.assert_allclose(delivery[:, 0], a["speed"] * a["loss"])
                np.testing.assert_array_equal(obs, a["observation"])
                np.testing.assert_array_equal(real, a["regulation"])
                self.assertGreater(
                    np.median(real[a["kind"] == "high", 1]),
                    np.median(real[a["kind"] == "stinger", 1]),
                )
                self.assertLess(
                    np.median(real[a["kind"] == "chip", 0]),
                    np.median(real[a["kind"] == "full", 0]),
                )
                self.assertTrue((a["side"][a["kind"] == "shank"] <= -41).all())

    def test_bad_data_cannot_pass_by_row_count(self):
        for name, tag, value in (
            ("kind", "draw", "fade"),
            ("contact", "shank", "face"),
            ("contact", "thin", "face"),
            ("loss", "chunk", 1.0),
            ("face", "open-face", -90.0),
        ):
            a = generate(MIN_PAIRS, 29)
            a[name][np.flatnonzero(a["kind"] == tag)[0]] = value
            with self.subTest(name=name, tag=tag), self.assertRaises(ValueError):
                validate(a)
        a = generate(MIN_PAIRS, 29)
        a["practice"][a["kind"] == "slice", 4] = -10
        with self.assertRaisesRegex(ValueError, "spin axis"):
            validate(a)
        for kwargs in ({}, {"images": True}, {"images": True, "misses": True}):
            with self.assertRaises(ValueError):
                generate(434, 4, **kwargs)
        with self.assertRaises(ValueError):
            foam._train_archived(434, [])
        with self.assertRaises(ValueError):
            foam.audit({}, 434)

    def test_metadata_cache_and_contact(self):
        split = "field-train"
        seed = VIDEO[split] + int(np.flatnonzero(block(split, 0)["kind"] == "shank")[0])
        row = scenario(split, seed)
        swing = MatrixSwing(row)
        np.testing.assert_allclose(
            swing.metrics, [row["speed"], row["path"], row["attack"]]
        )
        self.assertTrue(np.isfinite(swing.samples).all())
        verify_row(json.loads(json.dumps(row)), split, seed)
        for change in (
            dict(shot=None),
            dict(ground="ice"),
            dict(seed=seed + 1),
            dict(private_plate=True),
            dict(curriculum="v1"),
        ):
            with self.assertRaises(ValueError):
                verify_row(row | change, split, seed)
        with self.assertRaises(ValueError):
            verify_row(row, "field-test", seed)
        data = dict(
            curriculum=VERSION,
            counts=np.array([1, 1]),
            seeds=np.array([1, 2]),
            x=np.zeros(2),
            y=np.zeros(2),
        )
        check_cache(data)
        for change in (
            dict(counts=np.array([2, 0])),
            dict(curriculum="old"),
            dict(seeds=[1, 1]),
        ):
            with self.assertRaises(ValueError):
                check_cache(data | change)

    def test_published_schedules(self):
        root = Path(__file__).resolve().parents[1] / "examples/coverage"
        root = root / VERSION
        for split in ("foam-train", "foam-eval"):
            n, seed, extended = PAIRS[split]
            a = generate(n, seed, extended=extended)
            with (root / (split + ".csv")).open() as f:
                rows = list(csv.DictReader(f))
            for row, expected in zip(rows, examples(a), strict=True):
                self.assertEqual(row.keys(), expected.keys())
                for k, value in expected.items():
                    if isinstance(value, float):
                        self.assertAlmostEqual(float(row[k]), value, delta=1.1e-4)
                    else:
                        self.assertEqual(row[k], str(value))
        for split in ("field-train", "field-test"):
            with (root / (split + ".csv")).open() as f:
                rows = list(csv.DictReader(f))
            self.assertEqual(
                rows, [{k: str(v) for k, v in row.items()} for row in scene_rows(split)]
            )
        report = json.loads((root / "coverage.json").read_text())
        self.assertEqual(report["curriculum"], VERSION)
        self.assertEqual(report["lofts"], {name: c.loft for name, c in BAG.items()})

    def test_scene_bounds_and_control(self):
        from vision.scene_coverage import cutoff

        split = "field-test"
        a = block(split, 0)
        seed = VIDEO[split] + int(np.flatnonzero(a["kind"] == "whiff")[0])
        row = scenario(split, seed)
        swing = MatrixSwing(row)
        self.assertTrue(np.allclose(swing.samples, swing.origin))
        verify_row(row | dict(shot=None), split, seed)
        with self.assertRaises(ValueError):
            verify_row(row, split, seed)
        for swing.net in (1.75, 2.5, 4.0):
            self.assertEqual(cutoff(swing, False), swing.net)
            self.assertEqual(cutoff(swing, True), swing.net)
        swing.net = 0
        self.assertEqual(cutoff(swing, True), 5.1)
        self.assertTrue(np.isinf(cutoff(swing, False)))
        swing.net = None
        self.assertEqual(cutoff(swing, True), 2.5)

    def test_frozen_transfer_counts(self):
        root = Path(__file__).resolve().parents[1] / "examples/coverage"
        transfer = json.loads((root / "transfer.json").read_text())
        n, seed, extended = PAIRS["transfer-test"]
        self.assertEqual(transfer["seed"], seed)
        self.assertEqual(
            {r["curriculum"] for r in transfer["results"]}, {"legacy", "bag-v2"}
        )
        # Compare archived predictions to their own published input panel.
        frozen = json.loads((root / "coverage.json").read_text())
        self.assertEqual(frozen["curriculum"], "bag-v2")
        actual = frozen["paired_sets"]["transfer-test"]
        for row in transfer["results"]:
            self.assertEqual(row["all"]["attempts"], n)
            self.assertEqual(
                row["soft_EVA_7i"]["attempts"], actual["soft_iron_EVA"]["7i"]
            )
            for field, expected in (("club", BAG), ("shot", KINDS)):
                self.assertEqual(set(row[field]), set(expected))
                for stat in ("attempts", "returned", "within_10yd"):
                    self.assertEqual(
                        sum(t[stat] for t in row[field].values()), row["all"][stat]
                    )

    def test_every_camera_result_includes_abstentions(self):
        root = Path(__file__).resolve().parents[1] / "examples/coverage"
        report = json.loads((root / "evaluation.json").read_text())
        for name, n in (("development", 960), ("holdout", 1000)):
            s = report[name]["summary"]
            self.assertEqual(n, s["controls"] + s["foam"] + s["all"]["strikes"])
            for kind in ("regulation_launch", "foam_launch"):
                stats = s[kind]
                self.assertEqual(set(stats["club"]), set(BAG))
                self.assertEqual(set(stats["shot_type"]), set(KINDS))
                for axis, groups in stats.items():
                    if axis == "all":
                        continue
                    for k in ("strikes", "passed", "no_read"):
                        self.assertEqual(
                            sum(row[k] for row in groups.values()), stats["all"][k]
                        )
