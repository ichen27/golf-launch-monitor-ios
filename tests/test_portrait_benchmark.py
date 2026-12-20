"""Exercise paired scoring with generated, non-personal launch windows."""

import json
import math
import tempfile
import unittest
from pathlib import Path

import numpy as np

from flight import INITIAL, simulate
from vision.portrait_benchmark import coefficients, score
from vision.portrait_residual import WIDTH


class PortraitBenchmarkTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        self.answers = root / "answers"
        self.answers.mkdir()
        self.profile = root / "Flight.json"
        self.profile.write_text(json.dumps(dict(drag=110, lift=80)))
        self.prediction = root / "native.jsonl"
        self.values = [100, 20, 3, 84, 24, -2, 1, -3, 0, 0, 4000, -179]
        self.station = self.values + [0] * (WIDTH - 12)
        self.ref = self.values + [150, -12]
        self.add("first", "family", self.ref)

    def add(self, key, family, values):
        (self.answers / (key + ".json")).write_text(
            json.dumps(dict(family=family, miss=values is None, values=values))
        )

    def run_score(self, rows, exclude=()):
        self.prediction.write_text("".join(json.dumps(row) + "\n" for row in rows))
        return score(self.prediction, self.answers, self.profile, exclude)

    def test_shared_flight_profile_and_circular_axis(self):
        self.ref[11] = 179
        self.add("first", "family", self.ref)
        prior = self.station.copy()
        prior[0] += 4
        report = self.run_score([dict(id="first", station=prior, values=self.values)])
        params = INITIAL * [1.1, 1.1, 1.1, 0.8, 1]
        np.testing.assert_allclose(coefficients(self.profile), params)
        for key, speed in [("baseline", 104), ("current", 100)]:
            error = report[key]["mae"]
            result = simulate([speed, 20, 3, 4000, -179], params, include_forward=True)[
                0
            ]
            self.assertAlmostEqual(error["carry"], abs(result[0] - 150))
            self.assertAlmostEqual(error["offline"], abs(result[1] + 12))
            distance = math.hypot(result[5] - math.sqrt(150**2 - 12**2), result[1] + 12)
            self.assertAlmostEqual(error["landingYards"], distance)
            self.assertEqual(error["axis"], 2)
        self.assertEqual(report["paired95"], [1, 1])

    def test_gains_losses_no_reads_and_whiffs(self):
        self.add("other", "family2", self.ref)
        self.add("missed", "family3", self.ref)
        self.add("practice", "family", None)
        regression = self.values.copy()
        regression[1] += 1.51
        boundary = self.values.copy()
        boundary[:3] = [103, 21.5, 1.5]
        rows = [
            dict(id="practice", station=self.station, values=self.values),
            dict(id="missed", station=None, values=None),
            dict(id="other", station=self.station, values=regression),
            dict(id="first", station=[104] + self.station[1:], values=boundary),
        ]
        report = self.run_score(rows)
        self.assertEqual((report["gains"], report["losses"]), (1, 1))
        for tag in ("current", "baseline"):
            p = report[tag]
            self.assertEqual((p["attempts"], p["reads"], p["noReads"]), (3, 2, 1))
            self.assertEqual((p["whiffs"], p["falseLaunches"]), (1, 1))
            self.assertEqual(p["passRate"], 1 / 3)
        self.assertEqual(report["passRateDifference"], 0)
        self.assertEqual(report, self.run_score(rows))

    def test_no_reads_have_no_error_estimate(self):
        result = self.run_score([dict(id="first", station=None, values=None)])
        self.assertEqual(result["current"]["mae"], {})
        self.assertEqual(result["paired95"], [0, 0])

    def test_rejects_incomplete_or_invalid_rows_and_overlap(self):
        row = dict(id="first", station=self.station, values=self.values)
        for invalid in (
            [],
            [row, row],
            [row | {"id": "unknown"}],
            [{"id": "first"}],
            [row | {"station": None}],
            [row | {"station": self.values}],
            [row | {"values": [True] * 12}],
            [row | {"values": [math.nan] * 12}],
            [row | {"values": [0] * 12}],
        ):
            with self.subTest(rows=invalid), self.assertRaises(ValueError):
                self.run_score(invalid)
        with self.assertRaisesRegex(ValueError, "overlapping"):
            self.run_score([row], [self.answers])
        with self.assertRaisesRegex(ValueError, "strike"):
            self.run_score([row], [self.answers / "absent"])
        self.profile.write_text('{"drag":101,"lift":128}')
        with self.assertRaisesRegex(ValueError, "percentages"):
            self.run_score([row])
