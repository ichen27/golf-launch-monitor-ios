import io
import json
import tempfile
import unittest
from pathlib import Path
from uuid import uuid4

from vision.field_live3d import MODEL, audit


def new_id():
    return str(uuid4()).upper()


class LiveFieldTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.key = new_id()
        self.record = dict(
            shotID=self.key,
            model=MODEL,
            position="trail",
            weightsSHA256="a" * 64,
            calibration="Ball",
        )
        self.shot = dict(
            id=self.key,
            capture=dict(demo=False),
            analysis=dict(
                live3D=self.record, launch=dict(mph=95, elevation=20, direction=1)
            ),
        )
        self.stroke = dict(id=self.key, source="capture")
        self.path = f"SwingScope/{self.key}/shot.json"

    def save(self, path, data):
        f = self.root / path
        f.parent.mkdir(exist_ok=True, parents=True)
        f.write_text(json.dumps(data))

    def review(self, lines):
        return audit(
            self.root, io.StringIO("attempt,position,outcome,capture\n" + lines)
        )

    def test_roster_separates_controls_missed_and_unexported(self):
        self.record["issue"] = "Insufficient evidence"
        self.shot["analysis"].pop("launch")
        self.save(self.path, self.shot)
        rows = self.review(
            f"a,trail,strike,\nb,trail,strike,{new_id()}\nc,trail,control,{self.key}"
        )
        self.assertEqual(
            rows["trail"]["strike"], dict(attempts=2, unlinked=1, missing_metadata=1)
        )
        panel = rows["trail"]["control"]
        self.assertEqual(panel["no_read"], 1)
        self.assertEqual(panel["ball_setup"], 1)
        self.assertEqual(panel["weights:" + "a" * 64], 1)
        self.assertEqual(panel["read"], 0)

    def test_behind_automatic_fit_and_shot_only_count_once(self):
        self.record["position"] = "behind"
        side = dict(
            clipID=self.key,
            model=MODEL,
            manual=False,
            live3D=self.record,
            values=[95, 20, 1],
        )
        path = f"FullSwings/{self.key}/{MODEL}.json"
        self.save(path, side)
        row = f"a,behind,strike,{self.key}"
        self.assertEqual(self.review(row)["behind"]["strike"]["read"], 1)
        self.save(path, dict(side, manual=True))
        self.assertEqual(self.review(row)["behind"]["strike"]["unknown"], 1)
        self.save(path, side)
        self.save(self.path, dict(self.shot, portraitClipID=self.key, game=self.stroke))
        panel = self.review(row)["behind"]["strike"]
        self.assertEqual(
            (panel["read"], panel["committed"], panel["saved_metadata"]), (1, 1, 1)
        )
        self.save(path, dict(side, values=[95, 20, -1]))
        with self.assertRaisesRegex(ValueError, "Conflicting launch"):
            self.review(row)

    def test_lead_retained_raw_burst_and_later_shot(self):
        self.record.update(
            position="lead", calibration="Manual", airborne={"velocity": [1, 0, 0]}
        )
        self.save(f"Strike/{self.key}/capture.json", dict(live3D=self.record))
        row = f"a,lead,strike,{self.key}"
        panel = self.review(row)["lead"]["strike"]
        self.assertEqual((panel["unknown"], panel["ball_setup"]), (1, 0))
        self.shot["impactCamera"] = "lead"
        self.save(self.path, self.shot)
        self.assertEqual(self.review(row)["lead"]["strike"]["read"], 1)
        self.record["weightsSHA256"] = "c" * 64
        self.save(self.path, self.shot)
        with self.assertRaisesRegex(ValueError, "Conflicting copies"):
            self.review(row)

    def test_committed_only_after_matching_receipt(self):
        rid, receipt = new_id(), new_id()
        self.shot.update(
            roundID=rid, stagedGame=dict(stroke=self.stroke, receipt=receipt)
        )
        self.save(self.path, self.shot)

        def tally():
            return self.review(f"x,trail,strike,{self.key}")["trail"]["strike"]

        self.assertEqual(tally()["game_unknown"], 1)
        for actual in [new_id(), receipt]:
            self.save(
                f"SwingScope/Sessions/{rid}.json",
                dict(id=rid, gameReceipts={self.key: actual}),
            )
            self.assertEqual(tally()["committed"], int(actual == receipt))
        self.stroke["mulligan"] = True
        self.save(self.path, self.shot)
        self.assertEqual(tally()["committed"], 0)

    def test_reject_wrong_id_position_and_duplicate_links(self):
        self.save(self.path, self.shot)
        row = f"x,trail,strike,{self.key}"
        for wrong in [
            row + "\n" + row,
            row + f"\ny,trail,strike,{self.key.lower()}",
            row.replace("trail", "lead"),
        ]:
            with self.assertRaises(ValueError):
                self.review(wrong)
        self.record["shotID"] = new_id()
        self.save(self.path, self.shot)
        with self.assertRaisesRegex(ValueError, "Wrong native"):
            self.review(row)
