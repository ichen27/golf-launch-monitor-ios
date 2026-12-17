import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from vision.measurement_replay import documents, main, prediction


class MeasurementReplayTests(unittest.TestCase):
    def test_behind_club_requires_motion_and_no_launch_fallback(self):
        raw = dict(values=[107, 21, 1, 82, 26, 4, 2, -5, -7, 3, 6200, -4])

        def readings():
            return prediction("a", "Behind", raw)["values"]

        self.assertEqual(readings()["club_mph"]["source"], "unknown")
        raw["station"] = [0] * 128
        self.assertEqual(readings()["lateral_mm"], dict(value=-7, source="inferred"))
        raw["station"][56] = 1
        v = readings()
        self.assertEqual(v["loft_deg"], dict(value=26, source="image"))
        self.assertEqual(v["attack_deg"], dict(value=-5, source="image"))
        self.assertEqual(v["axis_deg"], dict(value=-4, source="inferred"))
        raw["station"][39] = 1
        self.assertEqual(readings()["height_mm"]["source"], "inferred")
        self.assertEqual(readings()["ball_mph"], dict(value=107, source="image"))

    def test_trail_preserves_raw_club_even_when_evidence_fails(self):
        club = dict(speed=90, count=8, speedError=4, path=0, attack=-1)
        raw = dict(launch=dict(mph=110, direction=0, elevation=17), club=club)
        v = prediction("b", "Trail", raw)["values"]
        self.assertEqual(v["club_mph"], dict(value=90, source="image"))
        self.assertEqual(v["path_deg"], dict(value=0, source="unknown"))
        self.assertEqual(v["attack_deg"], dict(value=-1, source="unknown"))
        for error in (None, 10):
            club["speedError"] = error
            v = prediction("b", "Trail", raw)["values"]
            self.assertEqual(v["club_mph"], dict(value=90, source="unknown"))

    def test_trail_distinguishes_spin_sources(self):
        spin = dict(rpm=4011, axisDegrees=12)
        for source, tag in [
            (None, "unknown"),
            ("estimated", "inferred"),
            ("optical", "optical"),
        ]:
            raw = dict(spin=dict(spin, source=source))
            self.assertEqual(
                prediction("b", "Trail", raw)["values"]["spin_rpm"]["source"], tag
            )
        with self.assertRaises(ValueError):
            prediction("b", "Trail", dict(spin=dict(spin, source="unavailable")))

    def test_lead_converts_speed_and_separates_edge_projections(self):
        raw = dict(
            speed_mps=44.704,
            elevation_deg=16,
            azimuth_deg=2,
            club_mps=22.352,
            path_deg=4,
            face_deg=3,
            lateral_mm=-7,
            spin_rpm=4211,
        )
        v = prediction("c", "Lead", raw)["values"]
        self.assertAlmostEqual(v["ball_mph"]["value"], 100)
        self.assertAlmostEqual(v["club_mph"]["value"], 50)
        self.assertEqual(v["spin_rpm"]["source"], "inferred")
        self.assertEqual(v["projected_face_deg"], dict(value=3, source="projected"))
        self.assertEqual(v["edge_mm"], dict(value=-7, source="projected"))
        self.assertNotIn("face_deg", v)
        self.assertNotIn("lateral_mm", v)

    def test_no_reference_or_trigger_in_predictions(self):
        for view in ("Lead", "Behind", "Trail"):
            empty = prediction("d", view, {})
            self.assertEqual(
                empty,
                prediction("d", view, dict(reference=[120, 16, 1], group="control")),
            )
            self.assertEqual(set(empty), {"event_id", "view", "values", "reason"})
            self.assertEqual(empty["values"], {})
            self.assertTrue(empty["reason"])
        partial = prediction("d", "Trail", dict(launch=dict(direction=0)))
        self.assertTrue(partial["reason"])
        self.assertEqual(set(partial["values"]), {"direction_deg"})

    def test_rejects_malformed_native_data_and_partial_rosters(self):
        for raw in (dict(values=[3]), dict(station=[0] * 127)):
            with self.assertRaises(ValueError):
                prediction("e", "Behind", raw)
        with (
            patch("vision.paired_score.read", return_value=[]),
            self.assertRaises(ValueError),
        ):
            documents(Path("render"), Path("results"), "test")

    def test_documents_join_by_roster_identity_and_keep_every_control(self):
        # The paired reader requires the entire v1 roster. Supply just one
        # launch and one control template with distinct synthetic event IDs.
        launch = [110, 16, 0]
        cases = [
            dict(
                id=f"e{i}",
                family=f"f{i % 500}",
                grams=45.93,
                group="core" if i < 500 else "control",
                reference=launch if i < 500 else None,
                kind="Stock",
                club="7i",
                environment="outdoor",
                exposure_ms=1,
            )
            for i in range(550)
        ]

        def read(path):
            if path.name == "roster.json":
                return cases
            if path.name == "truth.json":
                c = cases[int(path.parent.name)]
                return dict(
                    trial=dict(key=c["id"], family=c["family"], scan=0),
                    spec=dict(
                        miss=c["group"] == "control",
                        shot=[*launch, 6100, -4],
                        speed=82,
                        loft=26,
                        path=4,
                        face=2,
                        attack=-5,
                        side=3,
                        height=-7,
                    ),
                )
            return {}

        with TemporaryDirectory() as tmp, patch("vision.paired_score.read", read):
            out = Path(tmp) / "replay"
            with patch(
                "sys.argv", ["replay", "render", "results", str(out), "--run", "test"]
            ):
                main()
            roster = json.loads((out / "roster.json").read_bytes())
            predictions = json.loads((out / "predictions.json").read_bytes())
            report = json.loads((out / "score.json").read_bytes())
        self.assertEqual(report["run"], "test")
        self.assertEqual(len(report["panels"]), 3)
        self.assertEqual(len(roster["rows"]), 1650)
        self.assertEqual(len(predictions["rows"]), 1650)
        self.assertEqual(roster["rows"][0]["reference"]["lateral_mm"], 3)
        self.assertEqual(roster["rows"][0]["reference"]["ball_mph"], 110)
        self.assertEqual(roster["rows"][-1]["family_id"], "f49")
        self.assertEqual(roster["rows"][-1]["reference"], {})
        self.assertEqual(roster["rows"][-1]["kind"], "control")
        self.assertEqual(predictions["rows"][-1], prediction("e549", "Lead", {}))
