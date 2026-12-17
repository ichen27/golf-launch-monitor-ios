import json
import shutil
import subprocess
import unittest
from dataclasses import fields
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision import shared_data as data


class SplitTests(unittest.TestCase):
    def test_reserved_disjoint_event_ranges_and_invalid_requests(self):
        self.assertEqual(
            set(data.SEEDS),
            {
                "train",
                "dev",
                "test",
                "train2",
                "dev2",
                "test2",
                "train3",
                "dev3",
                "test3",
            },
        )
        for i, name in enumerate(
            ("train2", "dev2", "test2", "train3", "dev3", "test3")
        ):
            self.assertEqual(data.SEEDS[name], (133 + i) * 1_000_000)
        ranges = sorted(data.SEEDS.values())
        self.assertGreater(min(ranges), 122_010_000)
        self.assertTrue(all(b - a >= 100_000 for a, b in zip(ranges, ranges[1:])))
        for bad in (True, 0, -1, 1.2, 100_001):
            with self.assertRaises(ValueError):
                data.generate("train", bad)
        with self.assertRaises(ValueError):
            data.generate("training", 10)
        with self.assertRaises(ValueError):
            data.generate("train", 10, control="false")
        with self.assertRaises(ValueError):
            data.generate("train2", 10, offset=1)
        with self.assertRaises(ValueError):
            data.generate("train2", 10, control=True, offset=True)


@unittest.skipUnless(shutil.which("node"), "requires the JS impact engine")
class PairedMeasurementsTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.count = 44 * 30
        cls.sample = data.generate("train", cls.count)
        cls.control = data.generate("train", cls.count, control=True)

    def test_event_grouping_and_supported_clubs(self):
        s = self.sample
        seeds, first, inverse, counts = np.unique(
            s.seed, return_index=True, return_inverse=True, return_counts=True
        )
        self.assertEqual(len(seeds), self.count)
        self.assertEqual(len(s.seed), self.count * 7 // 2)
        self.assertEqual(s.truth.shape, (len(s.seed), 12))
        for a in (s.values, s.sigma, s.source):
            self.assertEqual(a.shape, (len(s.seed), 10))
        for a in (s.club, s.truth, s.whiff):
            np.testing.assert_array_equal(a, a[first][inverse])
        self.assertEqual(set(s.club), set(data.CLUBS))
        for name in data.CLUBS:
            expected = 330 if name in ("7 iron", "Driver") else 60
            self.assertEqual((s.club[first] == name).sum(), expected)
        close = np.isin(s.club[first], ["Driver", "7 iron"])
        np.testing.assert_array_equal(counts, np.where(close, 4, 3))
        for i, name in enumerate(data.VIEWS):
            np.testing.assert_array_equal(s.seed[s.view == name], seeds[counts > i])

    def test_exact_canonical_events_and_column_order(self):
        # An independent call checks unit conversions, signs, and both laws.
        values = subprocess.check_output(
            [
                "node",
                "--input-type=module",
                "-e",
                'import { event } from "./course/contact_data.js";'
                "const start = Number(process.argv[1]);"
                "console.log(JSON.stringify([event(start),event(start + 1)]));",
                str(data.SEEDS["train"]),
            ],
            cwd=Path(__file__).resolve().parents[1],
        )
        for row in json.loads(values):
            for table, index in ((self.sample, 9), (self.control, 14)):
                at = np.flatnonzero(table.seed == row[0])[0]
                self.assertEqual(table.club[at], ("7 iron", "Driver")[row[1]])
                expected = [
                    *row[index : index + 3],
                    row[2],
                    row[6],
                    row[4],
                    row[5],
                    row[3],
                    row[7],
                    row[8],
                    *row[index + 3 : index + 5],
                ]
                np.testing.assert_array_equal(table.truth[at], expected)

    def test_prefix_stability_and_synchronized_transfer(self):
        small = data.generate("train", 53)
        s, c = self.sample, self.control
        for field in fields(s):
            np.testing.assert_array_equal(
                getattr(small, field.name), getattr(s, field.name)[: len(small.seed)]
            )
        for name in ("seed", "view", "club", "whiff", "source", "sigma"):
            np.testing.assert_array_equal(getattr(s, name), getattr(c, name))
        np.testing.assert_array_equal(s.truth[:, 3:10], c.truth[:, 3:10])
        # Derived angles may change with the launch. Direct measurement
        # residuals must stay paired, including under a different impact law.
        direct = s.source != "inferred"
        np.testing.assert_allclose(
            (s.values - s.truth[:, :10])[direct],
            (c.values - c.truth[:, :10])[direct],
            atol=1e-12,
        )
        self.assertTrue(np.any(abs(s.truth[:, 10] - c.truth[:, 10]) > 500))

    def test_no_reads_whiffs_and_missing_evidence(self):
        s = self.sample
        self.assertTrue(s.whiff.any())
        self.assertTrue(np.isnan(s.truth[s.whiff]).all())
        self.assertTrue(np.isfinite(s.truth[~s.whiff]).all())
        self.assertTrue(np.isnan(s.values[s.whiff, :3]).all())
        np.testing.assert_array_equal(np.isnan(s.values), s.source == "missing")
        for name in data.VIEWS:
            a = s.values[(s.view == name) & ~s.whiff]
            self.assertTrue(np.isnan(a[:, :3]).all(1).any())
            self.assertTrue(np.isfinite(a[:, :3]).all(1).any())
            self.assertTrue(np.any(np.isnan(a[:, 3]) & np.isfinite(a[:, 0])))
        self.assertTrue(np.isnan(s.values[s.view == "lead", 9]).all())
        self.assertTrue(np.isnan(s.values[np.isin(s.view, ["lead", "close"]), 5]).all())
        rows, columns = np.where(s.source == "projected")
        self.assertEqual(set(s.view[rows]), {"lead"})
        self.assertEqual(set(columns), {6, 8})
        self.assertEqual(set(s.source[s.view == "trail", 6]), {"missing", "inferred"})
        rows, columns = np.where(np.isfinite(s.sigma))
        self.assertEqual(set(s.view[rows]), {"trail"})
        self.assertEqual(set(columns), {3, 4, 5})
        self.assertTrue((s.sigma[rows, columns] > 0).all())
        self.assertTrue((s.source[rows, columns] == "estimated").all())

    def test_no_target_leakage(self):
        # Perturb the answer key. Neither predicted uncertainty nor the
        # measurements can change, even for derived proxies.
        start, n = data.SEEDS["train"], 64
        raw = data._events(start, n).copy()
        raw[:, [12, 13, 17, 18]] += 100
        with patch.object(data, "_events", return_value=raw):
            for control, base in ((False, self.sample), (True, self.control)):
                changed = data.generate("train", n, control=control)
                end = len(changed.seed)
                for name in ("values", "source", "sigma"):
                    np.testing.assert_array_equal(
                        getattr(base, name)[:end], getattr(changed, name)
                    )
                self.assertFalse(
                    np.array_equal(changed.truth, base.truth[:end], equal_nan=True)
                )

    def test_unseen_contact_fields_cannot_drive_inferred_angles(self):
        # Trail has no face/loft observation. Changing those reference
        # columns alone must leave its noisy inputs and derived angles intact.
        n = 64
        raw = data._events(data.SEEDS["train"], n).copy()
        raw[:, [3, 5]] += 10
        with patch.object(data, "_events", return_value=raw):
            changed = data.generate("train", n)
        trail = changed.view == "trail"
        original = self.sample.values[: len(trail)][trail]
        np.testing.assert_array_equal(changed.values[trail], original)
        self.assertTrue((changed.source[trail, 6] == "inferred").any())

    def test_measurement_errors_are_correlated_and_mount_specific(self):
        s = self.sample
        keep = (s.view == "behind") & np.isfinite(s.values[:, 3])
        errors = s.values[keep] - s.truth[keep, :10]
        for i, j in ((0, 3), (1, 5), (2, 4)):
            self.assertGreater(np.corrcoef(errors[:, i], errors[:, j])[0, 1], 0.2)
        # Listwise masking of a failed mount must not drop the entire swing.
        a = s.values[s.view == "behind", 0]
        b = s.values[s.view == "trail", 0]
        self.assertTrue((np.isnan(a) & np.isfinite(b)).any())
        self.assertGreater(np.nanstd(a - b), 1.0)


@unittest.skipUnless(shutil.which("node"), "requires the JS impact engine")
class OffsetTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.count = 264
        cls.sample = data.generate("train2", cls.count, offset=True)

    def test_paired_evidence_and_fresh_split_prefix(self):
        s = self.sample
        short = data.generate("train2", 47, offset=True)
        for field in fields(s):
            np.testing.assert_array_equal(
                getattr(short, field.name), getattr(s, field.name)[: len(short.seed)]
            )
        base = data.generate("train2", self.count)
        for key in ("seed", "club", "view", "source", "sigma", "whiff"):
            np.testing.assert_array_equal(getattr(base, key), getattr(s, key))
        np.testing.assert_array_equal(s.truth[:, 3:10], base.truth[:, 3:10])
        direct = s.source[:, 3:] != "inferred"
        np.testing.assert_array_equal(
            s.values[:, 3:][direct], base.values[:, 3:][direct]
        )
        np.testing.assert_allclose(
            s.values[:, :3] - s.truth[:, :3],
            base.values[:, :3] - base.truth[:, :3],
            rtol=0,
            atol=1e-12,
        )
        self.assertTrue(np.isnan(s.truth[s.whiff]).all())
        self.assertGreater(np.nanmedian(abs(s.truth[:, 10] - base.truth[:, 10])), 100)

    def test_scalar_camera_law_including_sticking_and_sliding(self):
        from vision.impact import direction, offset_strike
        from vision.paired_contact import launch_values
        from vision.shot_matrix import CLUBS

        s = self.sample
        once = s.view == "behind"
        laws = np.random.default_rng([data.SEEDS["train2"], 4]).uniform(
            [0.72, 0.14], [0.82, 0.28], (self.count, 2)
        )
        clubs, sliding = set(), set()
        expected, observed = [], []
        for name, row, (restitution, friction) in zip(
            s.club[once], s.truth[once], laws
        ):
            if np.isnan(row[0]):
                continue
            clubs.add(name)
            speed, path, attack, face, loft, side, height = row[3:10]
            wood = name == "Driver" or name.endswith(" wood")
            normal = direction(face, loft)
            toe = direction(face + 90, 0)
            arm = (
                (0.04 if wood else 0.008) * normal
                + 0.001 * side * toe
                + (0.001 * height - (0 if wood else 0.013)) * np.cross(normal, toe)
            )
            mass = CLUBS[name.replace(" iron", "i").replace(" wood", "W")].mass
            moments = [0.0003, 0.0003, 0.00045] if wood else [0.00025, 0.00009, 0.00024]
            velocity, spin, _, _ = offset_strike(
                direction(path, attack) * speed * 0.44704,
                normal,
                mass,
                moments,
                arm,
                restitution,
                friction,
            )
            normal_speed = velocity @ normal
            slip_speed = np.linalg.norm(velocity - normal * normal_speed)
            sliding.add(np.isclose(slip_speed, friction * normal_speed))
            expected.append(launch_values(velocity[None], spin[None])[0])
            observed.append(row[[0, 1, 2, 10, 11]])
        self.assertEqual(clubs, set(data.CLUBS))
        self.assertEqual(sliding, {False, True})
        np.testing.assert_allclose(observed, expected, rtol=0, atol=1e-9)
