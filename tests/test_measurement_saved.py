"""Synthetic saved shots only. No device or private shot archive is required."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from uuid import uuid4

from iOS.Tools.measurement_saved import export, load
from iOS.Tools.validate_shared import VIEWS
from vision.measurement_score import score

META = dict(
    schema=1, dataset="fixtures", version="1", mode="live", split="dev", stage="saved"
)


def reading(value, source="tracked"):
    return dict(value=value, source=source)


BALL = dict(mph=reading(110), elevation=reading(13), direction=reading(-2))


def row(uid="", view="lead", event="a"):
    return dict(event_id=event, view=view, shot_id=uid)


class SavedTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def save(self, view, readings=None, *, foam=None, demo=False, **impact):
        uid = str(uuid4()).upper()
        folder = self.root / uid
        folder.mkdir()
        shot = dict(
            id=uid,
            capture=dict(demo=demo),
            calibration=dict(foam=foam),
            impactCamera=VIEWS[view],
            reference=dict(speed=900),
        )
        if readings is not None:
            shot["sharedImpact"] = dict(view=view, readings=readings, **impact)
        (folder / "shot.json").write_text(json.dumps(shot))
        return uid

    def predict(self, *rows):
        return export(self.root, dict(META, rows=list(rows)), "saved-1")["rows"]

    def test_cli_to_scorer_preserves_attempts_without_trigger_claims(self):
        uid = self.save(
            "lead",
            dict(
                BALL, face=reading(-2, "projected"), lateralMM=reading(5, "projected")
            ),
            candidate=dict(rpm=9999),
            spin=dict(source="optical", rpm=3300, axisDegrees=-10),
        )
        rows = [row(uid.lower()), row(event="b"), row(self.save("lead"), event="c")]
        source, out = self.root / "index.json", self.root / "returns.json"
        source.write_text(json.dumps(dict(META, rows=rows)))
        command = [
            sys.executable,
            "-m",
            "iOS.Tools.measurement_saved",
            str(self.root),
            str(source),
            str(out),
            "--run",
            "saved-1",
        ]
        subprocess.run(command, check=True)
        predictions = load(out)
        a, b, c = predictions["rows"]
        self.assertEqual(b["reason"], "no_shot")
        self.assertEqual(c["reason"], "no_shared_impact")
        self.assertEqual(b["values"], c["values"])
        self.assertFalse(c["values"])
        self.assertEqual(a["values"]["projected_face_deg"], reading(-2, "projected"))
        self.assertEqual(a["values"]["edge_mm"], reading(5, "projected"))
        self.assertEqual(a["values"]["spin_rpm"], reading(3300, "optical"))
        self.assertFalse({"face_deg", "lateral_mm", "club_mph"} & a["values"].keys())
        self.assertNotIn(uid, out.read_text().upper())
        self.assertNotIn("triggered", out.read_text())
        roster = dict(
            META,
            rows=[
                dict(
                    event_id=e,
                    family_id=e,
                    view="lead",
                    kind="strike",
                    ball="regulation",
                    reference={},
                )
                for e in "abc"
            ],
        )
        panel = score(roster, predictions)["panels"][0]
        self.assertEqual(panel["strikes"], 3)
        self.assertEqual(panel["strike_triggers"]["known"], 0)
        self.assertNotEqual(subprocess.run(command, capture_output=True).returncode, 0)

    def test_sources_and_incomplete_launch(self):
        behind = self.save(
            "behind",
            dict(
                BALL,
                speed=reading(79, "estimated"),
                path=reading(3, "inferred"),
            ),
            spin=dict(source="estimated", rpm=4000, axisDegrees=170),
            optical=dict(source="optical", rpm=4500, axisDegrees=1),
        )
        trail = self.save(
            "trail",
            dict(
                mph=reading(99),
                speed=reading(75, "estimated"),
                lateralMM=reading(-1),
                heightMM=reading(3),
            ),
        )
        close = self.save(
            "close", dict(face=reading(2, "estimated"), loft=reading(18, "inferred"))
        )
        a, b, c = self.predict(
            row(behind, "behind"), row(trail, "trail"), row(close, "close")
        )
        self.assertEqual(a["values"]["club_mph"], reading(79, "unknown"))
        self.assertEqual(a["values"]["path_deg"], reading(3, "inferred"))
        self.assertEqual(a["values"]["spin_rpm"], reading(4000, "inferred"))
        self.assertEqual(b["reason"], "partial_launch")
        self.assertEqual(b["values"]["club_mph"], reading(75, "image"))
        self.assertEqual(b["values"]["lateral_mm"], reading(-1, "image"))
        self.assertEqual(c["reason"], "missing_launch")
        self.assertEqual(c["values"]["face_deg"], reading(2, "image"))
        self.assertEqual(c["values"]["loft_deg"], reading(18, "inferred"))

    def test_bad_binding_or_evidence(self):
        for bad in [
            row(self.save("lead", BALL, foam={})),
            row(self.save("lead", BALL, demo=True)),
            row(self.save("trail", BALL)),
            row(self.save("lead", {"mph": reading(True)})),
            row(self.save("lead", {"mph": reading(float("nan"))})),
            row(self.save("lead", {"face": reading(2)})),
            row(self.save("trail", {"face": reading(2, "projected")}), "trail"),
            row(
                self.save(
                    "close", BALL, spin=dict(source="optical", rpm=2, axisDegrees=1)
                ),
                "close",
            ),
            row(self.save("lead", BALL, spin=dict(source="estimated", rpm=3))),
        ]:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                self.predict(bad)

    def test_index_rejects_labels_duplicates_and_malformed_fields(self):
        uid = self.save("lead")
        for rows in (
            [],
            [row(), row()],
            [row(uid), row(uid.lower(), event="b")],
            [row("../path")],
            [row(None)],
            [row(view="side")],
            [row(event=" ")],
            [dict(row(), reference={})],
            [dict(row(), kind="strike")],
            [{}],
        ):
            with self.subTest(rows=rows), self.assertRaises(ValueError):
                self.predict(*rows)
        for change in (
            dict(mode="replay"),
            dict(schema=True),
            dict(split="train"),
            dict(labels=[]),
        ):
            with self.assertRaises(ValueError):
                export(self.root, dict(META, rows=[row()]) | change, "saved-1")
        path = self.root / "duplicate.json"
        path.write_text('{"shot_id":"", "shot_id":"other"}')
        with self.assertRaises(ValueError):
            load(path)
