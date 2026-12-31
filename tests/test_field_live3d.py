import io
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from uuid import uuid4

from vision.field_live3d import LEAD_MODEL, MODEL, audit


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

    def ultra_wide(self):
        lens = dict(
            isUltraWide=True,
            width=1920,
            height=1080,
            fps=240,
            distortionCorrection=False,
            fx=360,
            fy=360,
            cx=479.5,
            cy=269.5,
            focalSource="format",
            formatFOV=106.26,
        )
        session = new_id()
        self.record.update(position="lead", model=LEAD_MODEL, leadOptics=lens)
        self.shot.update(impactCamera="lead", roundID=session)
        self.shot["capture"]["leadOptics"] = lens
        self.save(self.path, self.shot)
        tick = 1 / 240
        burst = dict(
            live3D=self.record,
            leadOptics=lens,
            requestedClipID=self.key,
            sessionID=session,
            width=960,
            height=540,
            teeMM=0,
            club="7 iron",
            timesSeconds=[42 + i * tick for i in range(4)],
            detections=[dict(time=42 + tick)],
        )
        clip = dict(
            id=self.key,
            mount="landscape",
            impactPosition="Lead side",
            automatic=dict(session=session, offsetSeconds=2 * tick, reviewOnly=True),
            clock=dict(seconds=[i * tick for i in range(6)]),
            capture=dict(
                demo=False,
                width=1920,
                height=1080,
                fps=240,
                iso=800,
                exposure=0.0005,
                leadOptics=lens,
            ),
        )
        self.save(f"Strike/{self.key}/capture.json", burst)
        self.save(f"FullSwings/{self.key}/capture.json", clip)
        return burst, clip

    def lead_sheet(self):
        rows = []
        roster = io.StringIO(
            "attempt,position,outcome,capture\n"
            f"1,lead,strike,{self.key}\n2,lead,strike,\n3,lead,control,"
        )
        panel = audit(self.root, roster, lead_rows=rows)["lead"]["strike"]
        return panel, rows

    def test_lead_packet_clock_is_anchored_to_last_sighting(self):
        _, clip = self.ultra_wide()
        (self.root / f"FullSwings/{self.key}/swing.mov").touch()
        stream = dict(
            codec_type="video",
            codec_name="h264",
            width=1920,
            height=1080,
            has_b_frames=0,
            nb_frames=6,
            time_base="1/60000",
            bit_rate="72000000",
        )
        packets = [
            dict(pts=50 + i * 250, flags="K_" if not i else "__") for i in range(6)
        ]
        with patch(
            "vision.recorded_camera.probe_movie",
            return_value=dict(streams=[stream], packets=packets),
        ):
            panel, rows = self.lead_sheet()
            self.assertEqual(panel["attempts"], 2)
            self.assertEqual(panel["read"], 1)
            self.assertEqual(panel["ultra_wide"], 1)
            self.assertEqual(panel["focal_source:format"], 1)
            self.assertEqual(rows[0]["movie"], "aligned")
            self.assertEqual(rows[0]["matched_frames"], 4)
            self.assertEqual(rows[0]["raw_luma"], "missing_or_partial")
            self.assertEqual(
                [r["result"] for r in rows], ["read", "unlinked", "unlinked"]
            )
            self.assertTrue(all(not r.get("measurement_id") for r in rows))
            del packets[3]
            stream["nb_frames"] -= 1
            with self.assertRaisesRegex(ValueError, "Timestamp mismatch"):
                self.lead_sheet()
            del clip["clock"]["seconds"][3]
            self.save(f"FullSwings/{self.key}/capture.json", clip)
            _, rows = self.lead_sheet()
            self.assertEqual(rows[0]["movie"], "partial")
            self.assertEqual(rows[0]["matched_frames"], 3)
            self.assertEqual(rows[0]["movie_gaps"], 1)

    def test_lead_video_is_optional_and_cannot_change_the_launch(self):
        burst, clip = self.ultra_wide()
        _, rows = self.lead_sheet()
        self.assertEqual(rows[0]["movie"], "missing")
        clip["automatic"]["session"] = new_id()
        self.save(f"FullSwings/{self.key}/capture.json", clip)
        with self.assertRaisesRegex(ValueError, "companion"):
            self.lead_sheet()
        (self.root / f"FullSwings/{self.key}/capture.json").unlink()
        del burst["requestedClipID"]
        self.record["issue"] = "Uncertain trajectory"
        self.shot["analysis"].pop("launch")
        self.save(self.path, self.shot)
        self.save(f"Strike/{self.key}/capture.json", burst)
        panel, rows = self.lead_sheet()
        self.assertEqual(rows[0]["movie"], "not_requested")
        self.assertEqual(panel["no_read"], 1)
        self.assertEqual(panel["read"], 0)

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
