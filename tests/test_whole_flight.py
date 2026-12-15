"""Synthetic fixtures for the measured-launch transfer gate."""

import csv
import json
import tempfile
import unittest
from dataclasses import replace
from datetime import date
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision.whole_flight import (
    FIELDS,
    Attempt,
    compare,
    fit,
    improves,
    metrics,
    partition,
    predict,
    read_history,
    read_later,
    run,
)


class WholeFlightTests(unittest.TestCase):
    def setUp(self):
        self.rows = [
            Attempt(
                date(2025, 1, i),
                str(i),
                f"row{i}",
                True,
                (112, 17, -1, 4500, -6, 165, -8),
            )
            for i in range(1, 5)
        ]
        self.cuts = (self.rows[1].day, self.rows[2].day)

    def test_disjoint_sessions_and_measurements(self):
        split = partition(self.rows, *self.cuts)
        self.assertEqual(split["test"], self.rows[2:])
        for bad in (
            replace(self.rows[2], session="1"),
            replace(self.rows[2], measurement="row2"),
        ):
            with self.assertRaises(ValueError):
                partition([*self.rows[:2], bad], *self.cuts)
        with self.assertRaises(ValueError):
            partition(self.rows, *self.cuts, later=[self.rows[-1]])
        with self.assertRaises(ValueError):
            fit(self.rows)

    def test_fit_receives_training_only(self):
        with (
            patch("vision.whole_flight.fit", return_value={"lift": 101}) as calibrate,
            patch(
                "vision.whole_flight.predict", return_value=np.array([[160.0, -10.0]])
            ),
        ):
            report = run(self.rows[:3], *self.cuts, later=self.rows[3:])
        calibrate.assert_called_once_with(self.rows[:1])
        self.assertFalse(report["passes_test"])

    def test_raw_versus_normalized_and_followup_units(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "history.csv"
            row = dict(
                activity_date_et="2025-01-01",
                session_id="a",
                measurement_id="1",
                activity="Virtual range",
                player_dexterity="Right",
                reduced_accuracy="",
                normalized_carry_yd=890,
            )
            row.update(dict(zip(FIELDS, self.rows[0].values, strict=True)))
            with path.open("w") as f:
                out = csv.DictWriter(f, list(row))
                out.writeheader()
                out.writerow(row)
                out.writerow(dict(row, activity="Course play"))
            self.assertEqual(read_history(path)[0].values, self.rows[0].values)
            later = Path(d) / "strokes.json"
            m = dict(
                id="2",
                playerDexterity="Right",
                reducedAccuracy=None,
                ballSpeed=44.704,
                launchAngle=20,
                launchDirection=2,
                spinRate=5200,
                spinAxis=-8,
                carry=91.44,
                carrySide=-9.144,
            )
            later.write_text(
                json.dumps(
                    dict(
                        kind="VIRTUAL_RANGE",
                        sessionId="b",
                        strokes=[dict(time="2025-03-04T01:00:00Z", measurement=m)],
                    )
                )
            )
            record = read_later(later)[0]
            self.assertEqual(record.day, date(2025, 3, 3))
            np.testing.assert_allclose(record.values, [100, 20, 2, 5200, -8, 100, -10])

    def test_shared_solver_and_no_reads(self):
        rows = np.array(
            [
                [112, 17, 1, 4500, 6],
                [112, 17, -1, 4500, -6],
                [0, 10, 0, 0, 0],
                [np.nan, 17, 0, 0, 0],
            ]
        )
        base = predict(rows)
        altered = predict(rows, {"drag": 110, "lift": 105})
        self.assertAlmostEqual(base[0, 0], base[1, 0])
        self.assertAlmostEqual(base[0, 1], -base[1, 1])
        self.assertGreater(base[0, 1], 0)
        self.assertNotAlmostEqual(base[0, 0], altered[0, 0])
        self.assertTrue(np.isnan(base[2:]).all())
        with self.assertRaises(ValueError):
            predict(rows, {"wind": 20})

    def test_paired_screening_and_refusal_to_reward_dropped_read(self):
        a = self.rows[0]
        rows = [
            *self.rows[:2],
            replace(a, approved=False),
            replace(a, values=(*a.values[:4], np.nan, 120, -1)),
            replace(a, values=(*a.values[:5], 10, -15)),
        ]
        base = np.array([[166.0, -7.0], [200.0, 30.0]])
        new = np.array([[165.0, -8.0], [np.nan, np.nan]])
        with patch("vision.whole_flight.predict", side_effect=[base, new]):
            result = compare(rows, {"lift": 102})
        self.assertEqual(result["attempts"], 5)
        self.assertEqual(
            result["screening"],
            dict(
                quality_or_handedness=1,
                no_usable_launch=1,
                missing_or_invalid_target=1,
                usable=2,
            ),
        )
        self.assertEqual(result["paired"], 1)
        self.assertEqual(result["baseline"]["carry_mae_yd"], 1.0)
        self.assertFalse(improves(result))

    def test_landing_miss_uses_forward_geometry(self):
        s = metrics(np.array([[5.0, 3.0]]), np.array([[4.0, 0.0]]))
        self.assertEqual(s["mean_miss_yd"], 3.0)
        self.assertEqual(s["carry_mae_yd"], 1.0)
        self.assertEqual(s["side_mae_yd"], 3.0)
