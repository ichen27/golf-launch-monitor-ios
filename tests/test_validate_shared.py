"""Synthetic metadata fixtures exercise the scorer, without measuring a camera."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from uuid import uuid4

from iOS.Tools.validate_shared import VIEWS, evaluate, read_impact

HEADER = "attempt_id,view,shot_id,spin_rpm,axis_deg\n"


class SharedValidationTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.csv = self.root / "roster.csv"

    def save(self, view, *, demo=False, camera=None, **data):
        uid = str(uuid4()).upper()
        directory = self.root / uid
        directory.mkdir()
        shot = dict(id=uid, capture=dict(demo=demo))
        if view or camera:
            shot["impactCamera"] = VIEWS[camera or view]
        if view:
            shot["sharedImpact"] = dict(view=view, **data)
        (directory / "shot.json").write_text(json.dumps(shot))
        return uid

    def test_flight_counts_selections_fallbacks_and_absent_projections(self):
        def case(rpm, selected):
            uid = self.save(
                "trail",
                modelID="v2",
                spin=dict(rpm=4600, axisDegrees=0, source="estimated"),
                readings={
                    k: dict(value=v)
                    for k, v in zip(
                        ("mph", "elevation", "direction"), (110, 20, 0), strict=True
                    )
                },
                candidate=dict(rpm=9000, axis=0, delivery={}),
            )
            path = self.root / uid / "shot.json"
            shot = json.loads(path.read_text())
            if rpm:
                shot["rangeFlight"] = dict(
                    launch=dict(mph=110, elevation=20, direction=0, rpm=rpm, axis=0),
                    usedOpticalSpin=False,
                )
            if selected:
                shot["sharedImpact"]["selected"] = dict(
                    calibrationID="one", prediction=dict(rpm=5000, axis=0, delivery={})
                )
            path.write_text(json.dumps(shot))
            return uid

        shots = [case(5000, True), case(4600, False), case(None, False)]
        self.csv.write_text(
            HEADER + "".join(f"{i},trail,{uid},5000,0\n" for i, uid in enumerate(shots))
        )
        report = evaluate(self.root, self.csv, flight=True)
        self.assertEqual(report["calibration_id"], "one")
        view = report["views"]["trail"]
        self.assertEqual(
            view["status"], dict(shared_flight=1, camera_flight=1, no_flight=1)
        )
        self.assertEqual(view["common"]["gained"], 1)
        self.assertEqual(
            evaluate(self.root, self.csv)["views"]["trail"]["common"]["gained"], 0
        )
        with self.assertRaisesRegex(ValueError, "does not match flight"):
            read_impact(self.root, case(4500, True), "trail", flight=True)
        with self.assertRaisesRegex(ValueError, "without a flight"):
            read_impact(self.root, case(None, True), "trail", flight=True)

    def test_absent_camera_is_independent_of_requested_view(self):
        uid = self.save(None)
        self.assertEqual(read_impact(self.root, uid, "trail")[1], "no_shared_impact")
        for view in ("behind", "close", "lead"):
            with self.assertRaisesRegex(ValueError, "camera"):
                read_impact(self.root, uid, view)
        path = self.root / uid / "shot.json"
        path.write_text(
            json.dumps(dict(json.loads(path.read_text()), portraitClipID="clip"))
        )
        self.assertEqual(read_impact(self.root, uid, "behind")[1], "no_shared_impact")

    def test_camera_confidence_uses_direct_evidence_and_matches_returns(self):
        def save(weight, source="estimated", read=True):
            prediction = (
                dict(rpm=2200, axis=0, delivery=dict(speed=93)) if read else None
            )
            return self.save(
                "lead",
                modelID="v2",
                candidate=prediction,
                readings=dict(
                    speed=dict(
                        value=92 if read else 97, source=source, confidence=weight
                    )
                ),
            )

        shots = [
            save(0.75),
            save(1, read=False),
            save(0),
            save(0.9, "inferred"),
            save(0.9, "projected"),
            save(None),
        ]
        header = HEADER.rstrip() + ",club_mph\n"
        self.csv.write_text(
            header
            + "".join(f"{i},lead,{uid},2200,0,90\n" for i, uid in enumerate(shots))
        )
        metrics = evaluate(self.root, self.csv)["views"]["lead"]["confidence_by_field"][
            "club_mph"
        ]
        high = metrics["atLeast0.75"]
        self.assertEqual(high["observed"]["pairs"], 2)
        self.assertEqual(high["observed"]["mae"], 4.5)
        self.assertEqual(high["paired_observed"]["mae"], 2)
        self.assertEqual(high["paired_candidate"]["mae"], 3)
        self.assertEqual(metrics["below0.75"]["observed"]["pairs"], 1)
        self.csv.write_text(header + f"x,lead,{save(1.1)},2200,0,90\n")
        with self.assertRaisesRegex(ValueError, "invalid confidence"):
            evaluate(self.root, self.csv)

    def test_cli_pairs_same_strikes_keeps_no_reads_and_separates_views(self):
        gain = self.save(
            "lead",
            modelID="v1",
            candidate=dict(rpm=2300, axis=-176, delivery=dict(speed=93, lateralMM=-1)),
            spin=dict(source="estimated", rpm=2301, axisDegrees=179),
        )
        loss = self.save(
            "lead",
            modelID="v1",
            candidate=dict(rpm=1600, axis=-4, delivery=dict(speed=87)),
            spin=dict(source="optical", rpm=1900, axisDegrees=0),
        )
        no_read = self.save(None, camera="lead")
        original_only = self.save(
            "lead", spin=dict(source="estimated", rpm=2000, axisDegrees=0)
        )
        self.csv.write_text(
            "attempt_id,view,shot_id,spin_rpm,axis_deg,club_mph,lateral_mm\n"
            f"a,lead,{gain.lower()},2000,179,90,3\n"
            f"b,lead,{loss},2000,0,90,\n"
            f"c,lead,{no_read},2000,0,,\n"
            f"d,lead,{original_only},2000,0,,\n"
            "e,lead,,2000,0,,\n"
            "a,trail,,,,,\n"
        )
        tool = Path(__file__).resolve().parents[1] / "iOS/Tools/validate_shared.py"
        result = subprocess.run(
            [sys.executable, tool, self.root, self.csv, "--details"],
            check=True,
            capture_output=True,
            text=True,
        )
        report = json.loads(result.stdout)
        self.assertEqual(report["model_id"], "v1")
        trail, lead = report["views"]["trail"], report["views"]["lead"]
        self.assertEqual(trail["attempts"], 1)
        self.assertIsNone(trail["candidate"]["axis_deg"]["mae"])
        self.assertEqual(lead["status"], dict(saved=3, no_shot=1, no_shared_impact=1))
        self.assertEqual(lead["recorded"]["reads"], 3)
        self.assertEqual(lead["recorded"]["strict_passes"], 1)
        self.assertEqual(lead["candidate"]["reads"], 2)
        self.assertEqual(lead["candidate"]["no_reads"], 3)
        self.assertEqual(lead["candidate"]["return_rate"], 2 / 5)
        self.assertEqual(lead["candidate"]["passes_per_strike"], 1 / 5)
        self.assertEqual(
            lead["candidate"]["spin_rpm"], dict(pairs=2, bias=-50, mae=350, p90_abs=390)
        )
        self.assertEqual(lead["residuals"][0]["candidate"]["axis_deg"], 5)
        self.assertEqual(lead["delivery"]["club_mph"]["bias"], 0)
        self.assertEqual(lead["delivery"]["lateral_mm"]["bias"], -4)
        self.assertEqual(lead["common"]["recorded"]["pairs"], 2)
        self.assertEqual(lead["common"]["gained"], 1)
        self.assertEqual(lead["common"]["lost"], 1)

    def test_incomplete_reference_whiff_and_supplemental_optical(self):
        saved = dict(
            candidate=dict(rpm=4000, axis=0, delivery={}),
            modelID="v2",
            optical=dict(source="optical", rpm=4000, axisDegrees=0),
            readings=dict(speed=dict(value=90, source="tracked")),
        )
        hit, whiff = [self.save("behind", **saved) for _ in range(2)]
        self.csv.write_text(
            "attempt_id,view,shot_id,spin_rpm,axis_deg,outcome,club_mph\n"
            f"a,behind,{hit},4100,,strike,90\n"
            f"b,behind,{whiff},,,whiff,\n"
            "c,close,,,,strike,\n"
        )
        view = evaluate(self.root, self.csv)["views"]["behind"]
        self.assertNotIn("residuals", view)
        self.assertEqual(view["attempts"], 2)
        self.assertEqual(view["strikes"], 1)
        self.assertEqual(view["whiffs"]["candidate_reads"], 1)
        self.assertEqual(view["recorded"]["reads"], 0)
        self.assertEqual(view["candidate"]["spin_rpm"]["bias"], -100)
        self.assertEqual(view["candidate"]["pairs"], 0)
        self.assertEqual(view["delivery"]["club_mph"]["pairs"], 0)

    def test_strict_bounds_contact_and_absent_reference(self):
        def save(prediction):
            return self.save("close", modelID="v1", candidate=prediction)

        a = save(dict(rpm=4000, axis=1, delivery=dict(lateralMM=-5, heightMM=5)))
        b = save(dict(rpm=4000, axis=0, delivery=dict(lateralMM=6, heightMM=0)))
        c = save(dict(rpm=4000, axis=0, delivery={}))
        self.csv.write_text(
            "attempt_id,view,shot_id,spin_rpm,axis_deg,lateral_mm,height_mm\n"
            f"a,close,{a},4000,0,0,0\n"
            f"b,close,{b},4099,0,0,0\n"
            f"c,close,{c},,,,\n"
        )
        view = evaluate(self.root, self.csv)["views"]["close"]
        self.assertEqual(view["contact"], dict(pairs=2, passes_5mm=1))
        self.assertEqual(view["spin_references"], 2)
        self.assertEqual(view["candidate"]["strict_passes"], 1)
        self.assertEqual(view["candidate"]["passes_per_strike"], 2 / 3)
        self.assertEqual(view["candidate"]["return_rate"], 1)

    def test_reject_bad_matches_invalid_labels_and_mixed_builds(self):
        first = self.save("lead", modelID="v1")
        second = self.save("close", modelID="v2")
        demo = self.save("trail", demo=True)
        unversioned = self.save("lead", candidate=dict(rpm=4000, axis=0, delivery={}))
        for rows in (
            "",
            "a,lead,,nan,3",
            "a,lead,,1,181",
            "a,lead,,1",
            f"a,trail,{demo},100,0",
            f"a,lead,{unversioned},100,0",
            f"a,behind,{first},100,0",
            f"a,lead,{first},100,0\nb,lead,{first},100,0",
            f"a,lead,{first},100,0\nb,close,{second},100,0",
            "a,lead,,100,0\na,lead,,100,0",
        ):
            with self.subTest(rows=rows), self.assertRaises(ValueError):
                self.csv.write_text(HEADER + rows)
                evaluate(self.root, self.csv)
