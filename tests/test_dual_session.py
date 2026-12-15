import csv
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from vision.dual_session import FIELDS, infer, read, score


class FieldTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.ledger = self.root / "ledger.json"
        self.csv = self.root / "ref.csv"
        self.cfg = dict(session="fresh", lastDevelopmentDay="2026-01-11", attempts=[])
        self.pred = dict(self.cfg, frozen={})
        self.row = dict(
            session_id="fresh",
            activity_date_et="2026-01-12",
            activity="Virtual range",
            measurement_id="one",
            reduced_accuracy="",
            player_dexterity="Right",
            ball_speed_mph=110,
            launch_angle_deg=16,
            launch_direction_deg=0,
            spin_axis_deg=179,
            carry_yd=160,
        )
        self.second = dict(self.row, measurement_id="two")
        self.ids = {"first": "one", "second": "two"}
        self.record = dict(
            mode="portrait",
            status="read",
            prediction=dict(speed=113, loft=15, direction=-1.5, axis=-179, carry=164),
            calibratedLanding=[161, 5],
        )
        self.pred["attempts"] = {
            "first": self.record,
            "second": dict(mode="portrait", status="noClip"),
        }
        self.write(self.row, self.second)

    def write(self, *rows):
        with self.csv.open("w") as fp:
            writer = csv.DictWriter(
                fp, fieldnames=sorted(set(self.row) | set(FIELDS.values()))
            )
            writer.writeheader()
            writer.writerows(rows)

    def test_opportunities_and_independent_metric_denominators(self):
        r = score(self.pred, self.ids, self.csv)["stations"]["portrait"]
        self.assertEqual(
            (r["attempts"], r["noReads"], r["launchEligible"], r["launchPassed"]),
            (2, 1, 2, 1),
        )
        self.assertEqual(r["errors"]["axis"]["mae"], 2)
        self.assertEqual(r["errors"]["calibrated_carry"]["mae"], 1)
        self.assertEqual(r["errors"]["carry"]["mae"], 4)
        self.assertNotIn("spin", r["errors"])
        self.write(dict(self.row, reduced_accuracy="flag"), self.second)
        r = score(self.pred, self.ids, self.csv)["stations"]["portrait"]
        self.assertEqual(
            (r["attempts"], r["flaggedOrUnsupported"], r["launchEligible"]), (2, 1, 1)
        )
        self.assertFalse(r["errors"])

    def test_no_cherry_picking_or_old_sessions(self):
        for bad in ({"first": "one"}, {"first": "one", "second": None}):
            with self.assertRaises(ValueError):
                score(self.pred, bad, self.csv)
        for row in (
            self.row,
            dict(self.second, activity_date_et=self.cfg["lastDevelopmentDay"]),
        ):
            self.write(self.row, row)
            with self.assertRaises(ValueError):
                score(self.pred, self.ids, self.csv)
        self.ledger.write_text('{"id":1,"id":2}')
        with self.assertRaises(ValueError):
            read(self.ledger)

    def test_only_synchronized_stations_can_share_a_measurement(self):
        self.write(self.row)
        links = dict(first="one", second="one")
        for simultaneous in [False, True]:
            self.pred["simultaneous"] = simultaneous
            with self.assertRaises(ValueError):
                score(self.pred, links, self.csv)
        self.pred["attempts"]["second"]["mode"] = "horizontal"
        with self.assertRaises(ValueError):
            score(dict(self.pred, simultaneous=False), links, self.csv)
        r = score(self.pred, links, self.csv)
        self.assertEqual(r["measurements"], 1)
        self.assertEqual(r["stations"]["horizontal"]["noReads"], 1)

    @patch("vision.dual_session.load")
    @patch("vision.dual_session.sha", return_value="test")
    @patch("vision.dual_session.take")
    def test_blind_ledger(self, take, *_):
        for i in range(5):
            item = dict(
                id=str(i),
                mode="portrait",
                folder=str(i),
                impact=2.0,
                calibration="setup.json",
            )
            if i:
                folder = self.root / str(i)
                folder.mkdir()
                (folder / "swing.mov").touch()
            if i == 1:
                item["impact"] = None
            self.cfg["attempts"].append(item)
        self.ledger.write_text(json.dumps(self.cfg))
        take.side_effect = [
            ValueError("bad clock"),
            dict(mode="portrait", prediction=None),
            dict(mode="horizontal", prediction=None),
        ]
        out = infer(self.root, self.ledger)
        self.assertEqual(
            [r["status"] for r in out["attempts"].values()],
            ["noClip", "noImpact", "invalid", "abstained", "invalid"],
        )
        self.assertEqual(take.call_count, 3)
