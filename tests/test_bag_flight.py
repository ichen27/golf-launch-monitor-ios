"""Structural tests use invented measurements. No benchmark or private data."""

import csv
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision import bag_flight as study


def samples(n=12):
    rng = np.random.default_rng(701)
    club = np.repeat(np.arange(study.CLUBS), n)
    gap = np.tile(np.arange(n), study.CLUBS)
    readings = rng.normal(0, 1, (len(club), 7))
    readings[:, 0] += 81
    obs = study.observe(709, club, gap, readings)
    truth = np.column_stack((readings[:, 0], 4000 + club, 120 + club))
    return obs, np.repeat(truth, 3, axis=0)


class BagFlightTests(unittest.TestCase):
    def test_plan_has_no_repeated_seeds_or_tee_bins(self):
        counts = {}
        seen = set()
        for split, (start, repeats) in study.SPLITS.items():
            count = study.CLUBS * study.HEIGHTS * repeats
            seeds = set(range(start, start + count))
            self.assertFalse(seen.intersection(seeds))
            seen |= seeds
            counts[split] = count
        self.assertEqual(counts, {"train": 16068, "dev": 4017, "test": 4017})
        self.assertAlmostEqual(counts["test"] / len(seen), 1 / 6)
        gaps = [x for lo, hi in study.BANDS for x in range(lo, hi + 1)]
        self.assertEqual(gaps, list(range(103)))

    def test_wire_rejects_duplicate_assignment(self):
        n = study.HEIGHTS * study.CLUBS
        rows = np.ones((n, len(study.COLUMNS)), dtype="<f8")
        ids = np.arange(n)
        rows[:, 0] = study.SPLITS["dev"][0] + ids
        rows[:, 1] = ids // study.HEIGHTS
        rows[:, 2] = ids % study.HEIGHTS
        header = json.dumps(dict(fields=study.COLUMNS, labels=list(range(study.CLUBS))))
        with patch.object(study.subprocess, "check_output") as gen:
            gen.return_value = (header + "\n").encode() + rows.tobytes()
            _, actual = study.generate("dev")
            np.testing.assert_array_equal(rows, actual)
            rows[0] = rows[1]
            gen.return_value = (header + "\n").encode() + rows.tobytes()
            with self.assertRaisesRegex(ValueError, "bad shot schedule"):
                study.generate("dev")

    def test_no_ball_fields_or_inferred_measurements(self):
        obs, _ = samples()
        self.assertEqual(
            set(obs), {"club", "gap", "view", "values", "sigma", "quality"}
        )
        for key in ("values", "sigma", "quality"):
            self.assertEqual(obs[key].shape[1], 7)
            # Trail does not observe face or dynamic loft. Lead does not
            # supply attack, dynamic loft or vertical offset.
            self.assertTrue(np.isnan(obs[key][1::3, 3:5]).all())
            self.assertTrue(np.isnan(obs[key][2::3][:, [2, 4, 6]]).all())
        self.assertTrue(np.isfinite(obs["values"][:, 0]).any())

    def test_inference_is_row_local_and_abstains(self):
        obs, truth = samples()
        model = study._train_archived(obs, truth)
        for i in range(study.CLUBS):
            np.testing.assert_array_equal(
                model["prior"][i], np.median(truth[obs["club"] == i], axis=0)
            )
        p = study.predict(obs, model)
        no_speed = ~np.isfinite(obs["values"][:, 0])
        self.assertTrue(no_speed.any())
        np.testing.assert_array_equal(no_speed, np.isnan(p["estimate"]).all(axis=1))
        subset = np.arange(len(truth))[::-7]
        other = study.predict({k: v[subset] for k, v in obs.items()}, model)
        np.testing.assert_allclose(
            other["estimate"], p["estimate"][subset], equal_nan=True
        )
        self.assertTrue(np.isfinite(p["baseline"]).all())

    def test_scores_keep_misses_and_use_same_reads(self):
        truth = np.zeros((3, 3))
        gate = np.array([[2, 5, 6], [np.nan] * 3, [4, 7, 8]])
        prior = np.array([[1, 2, 3], [101, 102, 103], [3, 4, 5]])
        result = study.metrics(truth, gate, prior)
        self.assertEqual(result["no_reads"], 1)
        self.assertEqual(result["ball_mph_mae"], 3)
        self.assertEqual(result["spin_rpm_prior_same_reads_mae"], 3)
        self.assertEqual(result["carry_yd_prior_all_mae"], 37)
        self.assertIsNone(
            study.metrics(truth[1:2], gate[1:2], prior[1:2])["spin_rpm_mae"]
        )

    def test_private_report_uses_families_and_all_club_camera_cells(self):
        features, y = samples(n=103)
        keys = np.column_stack(
            (
                np.arange(len(y) // 3),
                features["club"][::3],
                features["gap"][::3],
                y[::3],
            )
        )
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            (out / "keys").mkdir()
            study.save(out / "keys/dev.npz", dict(events=keys))
            study.save(
                out / "dev-predictions.npz", dict(estimate=y + 1, baseline=y + 2)
            )
            agg = study.report(out, "dev", [f"C{i}" for i in range(39)])
            self.assertEqual(agg["families"], 4017)
            self.assertEqual(agg["reads"], 12051)
            with (out / "dev-metrics.csv").open() as f:
                cells = list(csv.DictReader(f))
            self.assertEqual(len(cells), 4 * 40 * 7)
            self.assertTrue(all(float(c["carry_yd_mae"]) == 1 for c in cells))
            self.assertEqual(
                len(
                    [
                        c
                        for c in cells
                        if c["gap_mm"] == "0-0" and int(c["attempts"]) == 1
                    ]
                ),
                39 * 3,
            )
            with self.assertRaises(FileExistsError):
                study.save(out / "dev-predictions.npz", dict(estimate=y))
