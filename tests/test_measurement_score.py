import json
import unittest
from copy import deepcopy
from pathlib import Path

from vision.measurement_score import score

EXAMPLE = Path(__file__).resolve().parents[1] / "examples" / "measurement"


class ScoreTests(unittest.TestCase):
    def setUp(self):
        self.roster = json.loads((EXAMPLE / "roster.json").read_bytes())
        self.run = json.loads((EXAMPLE / "returns.json").read_bytes())
        self.a, self.b, self.c = self.run["rows"]

    def panel(self, baseline=None):
        return score(self.roster, self.run, baseline)["panels"][0]

    def test_denominators_and_inclusive_thresholds(self):
        self.run["rows"].reverse()
        panel = self.panel()
        self.assertEqual(panel["strikes"], 2)
        self.assertEqual(panel["controls"]["n"], 1)
        self.assertEqual(panel["controls"]["known"], 0)
        launch, contact, spin = (
            panel["joint"][k] for k in ("launch", "contact", "spin")
        )
        self.assertEqual(
            (launch["passed"], launch["no_read"], launch["outside"]), (1, 1, 0)
        )
        self.assertEqual(launch["supported_passed"], 1)
        self.assertEqual((contact["missing_reference"], contact["passed"]), (1, 1))
        self.assertEqual((contact["supported_reads"], spin["supported_passed"]), (0, 0))
        self.assertEqual(spin["passed"], 1)
        self.assertEqual(panel["fields"]["axis_deg"]["paired"]["bias"], -2)
        self.assertIn("inferred", panel["fields"]["club_mph"]["by_source"])
        self.a["values"]["direction_deg"]["value"] += 0.001
        self.assertEqual(self.panel()["joint"]["launch"]["outside"], 1)

    def test_partial_contact_and_optical_spin(self):
        del self.a["values"]["height_mm"]
        for k in ("axis_deg", "spin_rpm"):
            self.a["values"][k]["source"] = "optical"
        p = self.panel()
        self.assertEqual(p["joint"]["contact"]["no_read"], 1)
        self.assertEqual(p["fields"]["lateral_mm"]["paired"]["n"], 1)
        self.assertEqual(p["joint"]["spin"]["supported_passed"], 1)

    def test_derived_values_need_both_sides(self):
        ref = self.roster["rows"][0]["reference"]
        ref.update(face_deg=-2, path_deg=3)
        self.a["values"].update(
            face_deg=dict(value=-3, source="image"),
            path_deg=dict(value=1, source="image"),
        )
        fields = self.panel()["fields"]
        self.assertAlmostEqual(
            fields["smash"]["paired"]["mae"], abs(103 / 82 - 100 / 80)
        )
        self.assertEqual(fields["face_to_path_deg"]["paired"]["bias"], 1)
        ref["club_mph"] = 0
        self.assertEqual(self.panel()["fields"]["smash"]["paired"], {"n": 0})

    def test_controls_and_trigger_denominators(self):
        self.roster["mode"] = self.run["mode"] = "live"
        self.a["triggered"] = True
        self.b["triggered"] = False
        self.c.update(triggered=True, values=self.a["values"])
        p = self.panel()
        self.assertEqual(p["strike_triggers"], dict(known=2, triggered=1))
        self.assertEqual(p["controls"]["false_launch"], 1)
        self.assertEqual(p["controls"]["false_spin"], 1)
        self.assertEqual(p["fields"]["ball_mph"]["reads"], 1)
        self.a["triggered"] = False
        with self.assertRaises(ValueError):
            self.panel()

    def test_pairing_separates_accuracy_from_abstention(self):
        baseline = deepcopy(self.run)
        baseline["run"] = "old"
        baseline["rows"][0]["values"]["ball_mph"]["value"] = 108
        baseline["rows"][1]["values"] = {
            k: dict(value=v, source="image")
            for k, v in self.roster["rows"][1]["reference"].items()
        }
        p = self.panel(baseline)
        changes = p["fields"]["ball_mph"]["comparison"]
        self.assertEqual(changes["lost"], 1)
        self.assertEqual(changes["candidate_common"]["mae"], 3)
        self.assertEqual(changes["baseline_common"]["mae"], 8)
        joint = p["joint"]["launch"]["comparison"]
        self.assertEqual((joint["gained"], joint["lost"]), (1, 1))

    def test_views_and_ball_types_never_pool(self):
        self.roster["rows"][1]["ball"] = "foam"
        self.roster["rows"][2]["view"] = self.c["view"] = "lead"
        panels = score(self.roster, self.run)["panels"]
        self.assertEqual(len(panels), 3)
        self.assertEqual(len(score(self.roster, self.run, by=["scene"])["panels"]), 3)
        with self.assertRaises(ValueError):
            score(self.roster, self.run, by=["shape"])

    def test_rejects_incomplete_contaminated_or_mismatched_runs(self):
        for change in [
            dict(rows=self.run["rows"][:-1]),
            dict(rows=[self.a, self.b, self.a]),
            dict(rows=[self.a, self.b, dict(self.c, view="trail")]),
            dict(version="2"),
            dict(rows=[self.a, self.b, dict(self.c, reason="")]),
            dict(stage="saved"),
            dict(rows=[self.a, self.b, dict(self.c, reference={})]),
            dict(mode="live"),
            dict(split="test"),
            dict(schema=True),
        ]:
            with self.subTest(change=list(change)), self.assertRaises(ValueError):
                score(self.roster, dict(self.run, **change))
        self.roster["rows"][2]["reference"]["club_mph"] = 12
        with self.assertRaises(ValueError):
            self.panel()

    def test_views_share_physical_event_and_reference(self):
        second = dict(self.roster["rows"][0], view="close", reference={"ball_mph": 100})
        self.roster["rows"].append(second)
        self.run["rows"].append(dict(self.a, view="close"))
        close = score(self.roster, self.run)["panels"][1]
        self.assertEqual(close["joint"]["launch"]["references"], 0)
        second["reference"]["ball_mph"] = 99
        with self.assertRaisesRegex(ValueError, "ball_mph"):
            self.panel()
        second.update(reference={}, club="PW")
        with self.assertRaisesRegex(ValueError, "club"):
            self.panel()

    def test_bad_measurements_and_projections(self):
        for k, x, tag in [
            ("ball_mph", -1, "image"),
            ("path_deg", True, "image"),
            ("height_mm", float("nan"), "image"),
            ("lateral_mm", 2, "projected"),
            ("spin_rpm", 5000, "image"),
            ("face_deg", 0, "optical"),
            ("club_mph", 0, "derived"),
            ("smash", 1.2, "image"),
            ("edge_mm", 0, "image"),
        ]:
            self.b["values"] = {k: dict(value=x, source=tag)}
            with self.subTest(k), self.assertRaises(ValueError):
                self.panel()
        self.b["values"] = {"edge_mm": dict(value=-8, source="projected")}
        p = self.panel()
        self.assertEqual(p["fields"]["edge_mm"]["reads"], 1)
        self.assertEqual(p["fields"]["lateral_mm"]["reads"], 1)
