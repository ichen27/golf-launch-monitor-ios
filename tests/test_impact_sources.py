"""Synthetic coverage for the original-measurement readers."""

import csv
import json
import tempfile
import unittest
from pathlib import Path

from vision.impact_sources import read_shots


class ImpactSources(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.csv_path = Path(directory.name) / "shots.csv"
        self.json_path = Path(directory.name) / "shots.json"
        self.record = {
            "activity": "Range practice",
            "activity_date_et": "2026-06-01",
            "shot_key": "fallback",
            "measurement_id": "",
            "reduced_accuracy": "",
            "club": "",
            "player_dexterity": "",
            "club_speed_mph": "",
            "attack_angle_deg": "",
            "club_path_deg": "",
            "face_angle_deg": "",
            "dynamic_loft_deg": "",
            "impact_offset_mm": "",
            "impact_height_mm": "",
            "ball_speed_mph": "120",
            "launch_angle_deg": "12",
            "launch_direction_deg": "0",
            "spin_rate_rpm": "",
            "spin_axis_deg": "-1",
            "normalized_spin_rate_rpm": "4500",
            "impact_location_offset_mm": "22",
        }
        self.raw = {
            "id": "example",
            "reducedAccuracy": None,
            "playerDexterity": "Left",
            "clubSpeed": 44.704,
            "attackAngle": -1,
            "clubPath": 0,
            "faceAngle": 1,
            "dynamicLoft": 15,
            "impactOffset": -0.003,
            "impactHeight": None,
            "ballSpeed": 53.6448,
            "launchAngle": 12,
            "launchDirection": 0,
            "spinRate": 3200,
            "spinAxis": -1,
        }
        stroke = {
            "club": "7Iron",
            "measurement": self.raw,
            "normalizedMeasurement": {"ballSpeed": 999, "reducedAccuracy": ["Carry"]},
            "impactLocation": {"height": 0.02},
        }
        self.export = {
            "kind": "SIMULATOR",
            "time": "2026-06-02T03:45:00.0000001Z",
            "strokes": [stroke],
            "strokeCount": 1,
        }

    def csv_file(self, *records):
        with self.csv_path.open("w", newline="", encoding="utf-8-sig") as out:
            writer = csv.DictWriter(out, fieldnames=self.record)
            writer.writeheader()
            writer.writerows(records or [self.record])
        return self.csv_path

    def json_file(self):
        self.json_path.write_text(json.dumps(self.export))
        return self.json_path

    def test_raw_units_provenance_and_missing_fields(self):
        second = dict(
            self.record, shot_key="second", reduced_accuracy='["SpinRateFit"]'
        )
        a, b, c = read_shots([self.csv_file(self.record, second), self.json_file()])
        self.assertEqual(
            [(s["source"], s["row"]) for s in (a, b, c)], [(1, 1), (1, 2), (2, 1)]
        )
        self.assertEqual([s["flags"] for s in (a, b, c)], [[], ["SpinRateFit"], []])
        self.assertEqual(a["launch"]["speed_mph"], 120)
        self.assertEqual(a["launch"]["direction_deg"], 0)
        self.assertIsNone(a["launch"]["spin_rpm"])
        self.assertIsNone(a["delivery"]["toe_mm"])
        self.assertIsNone(a["club"])
        self.assertIsNone(a["hand"])
        self.assertEqual(c["date"], "2026-06-01")
        self.assertEqual(
            (c["activity"], c["club"], c["hand"]), ("Course play", "7Iron", "Left")
        )
        self.assertAlmostEqual(c["delivery"]["club_mph"], 100)
        self.assertAlmostEqual(c["launch"]["speed_mph"], 120)
        self.assertEqual(c["delivery"]["toe_mm"], -3)
        self.assertIsNone(c["delivery"]["high_mm"])
        self.assertEqual(c["launch"]["axis_deg"], -1)
        self.assertEqual(c["launch"]["spin_rpm"], 3200)
        self.assertRegex(c["key"], r"^[0-9a-f]{64}$")
        self.assertEqual(c["key"], next(read_shots([self.json_path]))["key"])

    def test_unknown_quality_is_not_clean(self):
        del self.record["reduced_accuracy"], self.raw["reducedAccuracy"]
        self.export["kind"] = "VIRTUAL_RANGE"
        a, b = read_shots([self.csv_file(), self.json_file()])
        self.assertIsNone(a["flags"])
        self.assertIsNone(b["flags"])
        self.assertEqual(b["activity"], "Virtual range")

    def test_duplicate_primary_and_fallback_keys(self):
        self.record["shot_key"] = self.raw["id"]
        self.assertEqual(len(list(read_shots([self.csv_file(), self.json_file()]))), 2)
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            list(read_shots([self.csv_path, self.csv_path]))
        self.record["measurement_id"] = self.raw["id"]
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            list(read_shots([self.csv_file(), self.json_file()]))

    def test_missing_key_and_unsupported_schema(self):
        self.record["shot_key"] = ""
        with self.assertRaises(ValueError):
            list(read_shots([self.csv_file()]))
        del self.raw["id"]
        with self.assertRaises(ValueError):
            list(read_shots([self.json_file()]))
        self.export["kind"] = "other"
        with self.assertRaisesRegex(ValueError, "activity"):
            list(read_shots([self.json_file()]))
        self.record = {"shot_key": "abc", "normalized_ball_speed_mph": "120"}
        with self.assertRaises(ValueError):
            list(read_shots([self.csv_file()]))

    def test_reject_corrupt_values(self):
        for value in ["nan", "-Inf", "bogus"]:
            with self.subTest(value=value), self.assertRaises(ValueError):
                list(
                    read_shots([self.csv_file(dict(self.record, ball_speed_mph=value))])
                )
        for value in [False, float("inf"), "78", []]:
            self.raw["clubSpeed"] = value
            with self.subTest(value=value), self.assertRaises(ValueError):
                list(read_shots([self.json_file()]))

    def test_invalid_warnings(self):
        for flags in ["SpinRate", [""], [True], ["Carry", "Carry"], {}]:
            self.record["reduced_accuracy"] = json.dumps(flags)
            self.raw["reducedAccuracy"] = flags
            for path in [self.csv_file(), self.json_file()]:
                with (
                    self.subTest(flags=flags, file=path.name),
                    self.assertRaises(ValueError),
                ):
                    list(read_shots([path]))
