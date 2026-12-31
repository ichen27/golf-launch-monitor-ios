"""Synthetic club log checks, including the private replay boundary."""

import csv
import hashlib
import json
import os
import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tests.test_trackman_inputs import stroke
from vision.equipment_study import assign
from vision.trackman_inputs import read_exports
from vision.trackman_replay import _correction_audit, bake, forward

HEADER = "measurement_id,expected_club,replacement_club,evidence\n"
CHANGE = "private-id,7Iron,4Iron,equipment_log\n"


class CorrectionTests(unittest.TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.log = self.folder / "private.csv"
        self.log.write_text(HEADER + CHANGE)
        self.source = self.activity(stroke(), name="original.json")

    def activity(self, *shots, name="shots.json", kind="VIRTUAL_RANGE"):
        path = self.folder / name
        path.write_text(json.dumps(dict(kind=kind, strokes=shots)))
        return path

    def test_by_id_preserves_every_reading_and_hides_the_join_key(self):
        item = stroke()
        item["measurement"].update(
            detectedClubCategory="Driver", dynamicLie=60, swingRadius=1
        )
        path = self.activity(stroke("other"), item, None)
        before = read_exports([path])
        after = read_exports([path], club_corrections=self.log)
        self.assertEqual(before[::2], after[::2])
        self.assertEqual(before[1]["club"], "7 Iron")
        self.assertNotIn("private-id", json.dumps(after))
        self.assertEqual(read_exports([path]), before)
        delivery = dict(before[1]["delivery"], club="4 Iron")
        audit = dict(
            expected_club="7Iron",
            replacement_club="4Iron",
            evidence="equipment_log",
            map_sha256=hashlib.sha256(self.log.read_bytes()).hexdigest(),
        )
        self.assertEqual(
            after[1],
            dict(before[1], club="4 Iron", delivery=delivery, club_correction=audit),
        )
        with patch("vision.trackman_replay.subprocess.run") as run:
            run.return_value.stdout = json.dumps(
                dict(revision="test", simulations=[{"fps": 240}, None])
            )
            forward("arc", [after[1]], {})
            self.assertEqual(
                json.loads(run.call_args.kwargs["input"]),
                {"requests": [{"launch": before[1]["launch"]}, {"delivery": delivery}]},
            )

    def test_duplicate_or_ineligible_source_cannot_silently_match(self):
        flagged = stroke()
        flagged["measurement"]["reducedAccuracy"] = ["SpinRate"]
        unpaired = stroke("another")
        unpaired["normalizedMeasurement"]["id"] = "private-id"
        missing = stroke()
        del missing["measurement"]["attackAngle"]
        for shots in (
            [stroke(), stroke()],
            [flagged, stroke()],
            [stroke(), flagged],
            [unpaired, stroke()],
            [missing],
            [stroke("wrong-id")],
        ):
            with self.subTest(shots=shots), self.assertRaises(ValueError):
                read_exports([self.activity(*shots)], club_corrections=self.log)
        for kind in ("VIRTUAL_RANGE", "OTHER"):
            extra = self.activity(stroke(), name="again.json", kind=kind)
            with self.subTest(kind=kind), self.assertRaises(ValueError):
                read_exports([self.source, extra], club_corrections=self.log)

    def test_csv_log_follows_id_across_files_and_keeps_shot_order(self):
        path = self.folder / "export.csv"
        path.write_text(
            "activity,club,measurement_id,normalized_measurement_id,"
            "reduced_accuracy,normalized_reduced_accuracy,player_dexterity,"
            "normalized_ball_speed_mph,normalized_launch_angle_deg,"
            "normalized_launch_direction_deg,normalized_spin_rate_rpm,"
            "normalized_spin_axis_deg,normalized_carry_yd,normalized_carry_side_yd,"
            "normalized_max_height_ft,normalized_hang_time_s,normalized_landing_angle_deg,"
            "club_speed_mph,attack_angle_deg,club_path_deg,face_angle_deg,"
            "dynamic_loft_deg,impact_offset_mm,impact_height_mm\n"
            "Virtual range,Driver,b,b,,,Right,120,14,1,2000,2,190,10,60,5,34,88,-1,2,3,15,4,5\n"
        )
        self.log.write_text(HEADER + CHANGE + "b,Driver,3Wood,player_recollection\n")
        for order in ([path, self.source], [self.source, path]):
            with self.subTest(order=order):
                rows = read_exports(order, club_corrections=self.log)
                for i, (r, p) in enumerate(zip(rows, order, strict=True), 1):
                    self.assertEqual((r["source"], r["shot"], r["row"]), (i, i, 1))
                    self.assertEqual(r["club"], "3 Wood" if p == path else "4 Iron")
                    self.assertEqual(r["delivery"]["club"], r["club"])

    def test_invalid_or_outcome_based_map_fails(self):
        for text in (
            HEADER,
            HEADER + CHANGE + CHANGE,
            HEADER + CHANGE.replace("private-id", ""),
            HEADER + CHANGE.replace("7Iron", "6Iron"),
            HEADER + CHANGE.replace("4Iron", "2Hybrid"),
            HEADER + CHANGE.replace("4Iron", "7Iron"),
            HEADER + CHANGE.replace("equipment_log", "closest_carry"),
            HEADER + CHANGE.replace(",equipment_log", ""),
            HEADER + CHANGE.strip() + ",unexpected",
            HEADER.replace("evidence", "ball_speed") + CHANGE,
        ):
            with self.subTest(text=text), self.assertRaises(ValueError):
                self.log.write_text(text)
                read_exports([self.source], club_corrections=self.log)

    def test_setup_selection_uses_corrected_club_and_preserves_exclusions(self):
        rows = read_exports([self.source], club_corrections=self.log)
        routed, _ = assign(rows, {"new": {"club": "4 Iron", "id": "new"}})
        self.assertEqual(routed[0]["setupId"], "new")
        old = {"old": {"club": "7 Iron", "id": "old"}}
        skipped, _ = assign(rows, old, subset=True)
        self.assertEqual(
            _correction_audit(skipped, [])[0]["club_status"], "unsupported_setup_club"
        )
        path = self.folder / "setup.csv"
        path.write_text("source,row,setup_id\n1,1,old\n")
        with self.assertRaisesRegex(ValueError, "mismatched"):
            assign(rows, old, path)

    @unittest.skipUnless(
        find_spec("pxr")
        and os.environ.get("ARC_MATERIAL_CHECKOUT")
        and os.environ.get("COUPLED_SCENES"),
        "Requires pinned engine, USD and release",
    )
    def test_private_bake_records_both_clubs_and_status_without_ids(self):
        path = self.activity(stroke("untouched"), stroke())
        rows = read_exports([path], club_corrections=self.log)
        out = self.folder / "review"
        report = bake(
            os.environ["COUPLED_SCENES"], os.environ["ARC_MATERIAL_CHECKOUT"], out, rows
        )
        audit = report["club_corrections"]
        self.assertEqual(audit["count"], 1)
        self.assertEqual(audit["club_status"], {"available": 1})
        self.assertEqual(audit["evidence"], {"equipment_log": 1})
        with (out / "ClubCorrections.csv").open() as f:
            (change,) = csv.DictReader(f)
        self.assertEqual(change["expected_club"], "7Iron")
        self.assertEqual(change["replacement_club"], "4Iron")
        self.assertEqual(change["shot"], "2")
        with (out / "Replay.csv").open() as f:
            self.assertEqual(
                [r["club"] for r in csv.DictReader(f)], ["7 Iron", "4 Iron"]
            )
        for file in out.iterdir():
            if file.suffix in (".csv", ".json", ".txt"):
                self.assertNotIn("private-id", file.read_text())
