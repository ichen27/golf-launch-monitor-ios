"""Synthetic range exports only. Never commit private TrackMan records."""

import csv
import json
import tempfile
import unittest
from pathlib import Path

from vision.trackman_inputs import read_exports


def stroke(identity="private-id"):
    return {
        "club": "7Iron",
        "measurement": {
            "id": identity,
            "reducedAccuracy": None,
            "playerDexterity": "Right",
            "ballSpeed": 54,
            "clubSpeed": 35.7632,
            "attackAngle": -2,
            "clubPath": 3,
            "faceAngle": 1,
            "dynamicLoft": 24,
            "impactOffset": 0.004,
            "impactHeight": -0.002,
        },
        "normalizedMeasurement": {
            "id": identity,
            "reducedAccuracy": [],
            "ballSpeed": 44.704,
            "launchAngle": 19,
            "launchDirection": -1,
            "spinRate": 4500,
            "spinAxis": -8,
            "carry": 125,
            "carrySide": -35,
            "maxHeight": 17,
            "hangTime": 4,
            "landingAngle": 33,
            "total": 130,
            "totalSide": -50,
            "clubSpeed": 42,
        },
    }


class TrackmanInputsTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)

    def activity(self, *strokes, kind="VIRTUAL_RANGE"):
        path = self.folder / (kind + ".json")
        path.write_text(
            json.dumps({"kind": kind, "strokeCount": len(strokes), "strokes": strokes})
        )
        return path

    def test_paired_launch_and_delivery(self):
        (row,) = read_exports([self.activity(stroke())])
        self.assertIsNone(row["reason"])
        self.assertNotIn("private-id", json.dumps(row, allow_nan=False))
        self.assertEqual(
            row["launch"], dict(speed=100, loft=19, direction=-1, spin=4500, axis=-8)
        )
        self.assertEqual(
            row["target"], dict(forward=120, right=-35, peak=17, hang=4, descent=33)
        )
        self.assertEqual(row["total"], dict(forward=120, right=-50))
        self.assertEqual(
            row["delivery"],
            dict(
                club="7 Iron",
                clubSpeed=80,
                attack=-2,
                path=3,
                face=1,
                dynamicLoft=24,
                side=4,
                height=-2,
            ),
        )

    def test_reject_incomplete_and_flagged_rows_without_fallback(self):
        for field, key, value, reason in (
            ("measurement", "id", "mismatch", "unpaired_measurement"),
            ("measurement", "reducedAccuracy", ["ClubSpeed"], "reduced_accuracy"),
            (
                "normalizedMeasurement",
                "reducedAccuracy",
                ["SpinRate"],
                "reduced_accuracy",
            ),
            ("normalizedMeasurement", "spinRate", None, "incomplete_launch"),
            ("normalizedMeasurement", "ballSpeed", False, "incomplete_launch"),
            ("normalizedMeasurement", "launchAngle", float("nan"), "incomplete_launch"),
            ("normalizedMeasurement", "ballSpeed", -1, "invalid_launch"),
            ("normalizedMeasurement", "carrySide", -126, "invalid_landmarks"),
            ("normalizedMeasurement", "hangTime", 91, "invalid_landmarks"),
            ("normalizedMeasurement", "maxHeight", float("inf"), "invalid_landmarks"),
        ):
            with self.subTest(field=field, key=key, value=value):
                item = stroke()
                item[field][key] = value
                (row,) = read_exports([self.activity(item)])
                self.assertEqual(row["reason"], reason)
                for section in ("launch", "target", "delivery", "total"):
                    self.assertIsNone(row[section])

    def test_missing_flags_and_missing_normalization(self):
        a, b = stroke(), stroke()
        del a["measurement"]["reducedAccuracy"]
        del b["normalizedMeasurement"]
        rows = read_exports([self.activity(a, b, None, stroke())])
        self.assertEqual(
            [row["reason"] for row in rows],
            ["unknown_quality", "missing_measurement", "invalid_stroke", None],
        )

    def test_bad_club_units_do_not_poison_valid_launch(self):
        item = stroke()
        item["measurement"]["impactHeight"] = 1e308
        (row,) = read_exports([self.activity(item)])
        self.assertIsNone(row["reason"])
        self.assertIsNone(row["delivery"])
        json.dumps(row, allow_nan=False)

    def test_only_valid_paired_raw_geometry_accompanies_delivery(self):
        (base,) = read_exports([self.activity(stroke())])
        for lie, radius, use in (
            (62.5, 1.12, True),
            (20, 0.25, True),
            (90, 3, True),
            (None, 1, False),
            (62, None, False),
            (1.08, 1, False),
            (91, 1, False),
            (62, 0, False),
            (62, 1000, False),
            (62, True, False),
            (float("nan"), 1, False),
            (62, float("inf"), False),
        ):
            with self.subTest(lie=lie, radius=radius):
                item = stroke()
                item["measurement"].update(dynamicLie=lie, swingRadius=radius)
                item["normalizedMeasurement"].update(dynamicLie=65, swingRadius=1.3)
                item["impactLocation"] = dict(dynamicLie=64, swingRadius=1.2)
                (row,) = read_exports([self.activity(item)])
                expected = dict(base["delivery"])
                if use:
                    expected.update(dynamicLie=lie, swingRadius=radius)
                self.assertEqual(row, dict(base, delivery=expected))

    def test_optional_fields_are_never_guessed(self):
        a, b, c, d = [stroke(str(i)) for i in range(4)]
        a["measurement"]["playerDexterity"] = "Left"
        b["club"] = "4Hybrid"
        c["club"] = "../private-label"
        del d["measurement"]["impactHeight"]
        d["normalizedMeasurement"]["totalSide"] = 135
        rows = read_exports([self.activity(a, b, c, d)])
        self.assertTrue(
            all(row["reason"] is None and row["delivery"] is None for row in rows)
        )
        self.assertEqual(rows[1]["club"], "4 Hybrid")
        self.assertEqual(rows[2]["club"], "Unknown")
        self.assertNotIn("private-label", json.dumps(rows))
        self.assertIsNone(rows[3]["total"])

    def test_csv_units_quality_and_cross_file_duplicates(self):
        path = self.folder / "Trackman-Shots.csv"
        record = dict(
            activity="Virtual range",
            club="Driver",
            player_dexterity="Right",
            measurement_id="private-id",
            normalized_measurement_id="private-id",
            reduced_accuracy="",
            normalized_reduced_accuracy="[]",
            normalized_ball_speed_mph=110,
            normalized_launch_angle_deg=17,
            normalized_launch_direction_deg=0,
            normalized_spin_rate_rpm=3000,
            normalized_spin_axis_deg=0,
            normalized_carry_yd=125,
            normalized_carry_side_yd=35,
            normalized_max_height_ft=50,
            normalized_hang_time_s=4,
            normalized_landing_angle_deg=40,
            normalized_total_yd=130,
            normalized_total_side_yd=50,
            club_speed_mph=83,
            attack_angle_deg=-3,
            club_path_deg=2,
            face_angle_deg=0,
            dynamic_loft_deg=15,
            impact_offset_mm=-6,
            impact_height_mm=0,
            dynamic_lie_deg=58.75,
            swing_radius_m=1.07,
            impact_location_dynamic_lie_deg=1.02,
            normalized_dynamic_lie_deg=65,
            normalized_swing_radius_m=1.31,
        )
        with path.open("w", newline="", encoding="utf-8-sig") as f:
            writer = csv.DictWriter(f, fieldnames=list(record))
            writer.writeheader()
            writer.writerow(dict(record, activity="Course"))
            writer.writerow(dict(record, normalized_reduced_accuracy="Spin Rate"))
            writer.writerow(record)
        rows = read_exports(
            [path, self.activity(stroke()), self.activity(stroke(), kind="SIMULATOR")]
        )
        self.assertEqual(
            [row["reason"] for row in rows],
            ["other_activity", "reduced_accuracy", None, "duplicate", "other_activity"],
        )
        self.assertEqual(
            [(r["shot"], r["source"], r["row"]) for r in rows],
            [(1, 1, 1), (2, 1, 2), (3, 1, 3), (4, 2, 1), (5, 3, 1)],
        )
        row = rows[2]
        self.assertAlmostEqual(row["launch"]["speed"], 110)
        self.assertAlmostEqual(row["target"]["forward"], 120 * 0.9144)
        self.assertAlmostEqual(row["target"]["right"], 35 * 0.9144)
        self.assertAlmostEqual(row["target"]["peak"], 50 * 0.3048)
        self.assertAlmostEqual(row["total"]["forward"], 120 * 0.9144)
        self.assertAlmostEqual(row["delivery"]["clubSpeed"], 83)
        self.assertEqual(row["delivery"]["side"], -6)
        self.assertEqual(row["delivery"]["height"], 0)
        self.assertEqual(row["delivery"]["dynamicLie"], 58.75)
        self.assertEqual(row["delivery"]["swingRadius"], 1.07)
        self.assertNotIn("private-id", json.dumps(rows))

    def test_invalid_export_raises(self):
        for name, data in [
            ("bad.json", '{"kind":"VIRTUAL_RANGE","strokes":[],"strokes":[]}'),
            ("bad.json", '{"kind":"VIRTUAL_RANGE","strokeCount":1,"strokes":[]}'),
            ("bad.csv", "club,club\nDriver,Driver\n"),
        ]:
            with self.subTest(data=data):
                path = self.folder / name
                path.write_text(data)
                with self.assertRaises(ValueError):
                    read_exports([path])
