import json
import tempfile
import unittest
from hashlib import sha256
from pathlib import Path

from vision.impact_dataset import evidence, inventory, write_inventory
from vision.impact_sources import read_shots


def shot(**updates):
    return {
        "delivery": dict(
            club_mph=90,
            attack_deg=-4,
            path_deg=1,
            face_deg=2,
            loft_deg=26,
            toe_mm=35,
            high_mm=0,
        ),
        "launch": dict(
            speed_mph=122, elevation_deg=21, direction_deg=3, spin_rpm=5000, axis_deg=0
        ),
        "club": "7Iron",
        "flags": [],
        **updates,
    }


class EvidenceTests(unittest.TestCase):
    def test_legacy_limits_never_gate_raw_measurements(self):
        raw = shot()
        self.assertTrue(evidence(raw)["impact_full_candidate"])
        self.assertEqual(evidence(raw)["strike"], "unknown")
        self.assertEqual(evidence(raw)["delivery"]["toe_mm"], 35)
        survey = dict(
            head_id="A",
            source="fixture",
            vertices_mm=[[-20, -20], [20, -20], [20, 20], [-20, 20]],
            uncertainty_mm=1,
        )
        for x, expected in [(20, "edge"), (35, "outside")]:
            raw["delivery"]["toe_mm"] = x
            row = evidence(raw, head_id="A", outline=survey)
            self.assertEqual(row["strike"], expected)
            self.assertTrue(row["impact_full_candidate"])
            self.assertEqual(row["delivery"]["toe_mm"], x)

    def test_velocity_label_with_missing_or_flagged_spin(self):
        for warning in ("SpinRate", "SpinRateFit", "SpinAxis"):
            row = evidence(shot(flags=[warning]))
            self.assertTrue(row["impact_velocity_candidate"])
            self.assertFalse(row["impact_full_candidate"])
            field = "axis_deg" if warning == "SpinAxis" else "spin_rpm"
            self.assertFalse(row["launch_mask"][field])
        raw = shot(flags=["Carry", "MaxHeight"])
        raw["launch"]["axis_deg"] = None
        row = evidence(raw)
        self.assertFalse(row["launch_mask"]["axis_deg"])
        self.assertTrue(row["impact_velocity_candidate"])

    def test_unknown_quality_or_suspected_ghost(self):
        for flags in [None, ["PotentialGhost"], ["newWarning", "SpinRate"]]:
            row = evidence(shot(flags=flags))
            self.assertFalse(any(row["launch_mask"].values()))

    def test_incomplete_inputs_and_targets(self):
        raw = shot()
        raw["delivery"]["toe_mm"] = None
        row = evidence(raw)
        self.assertTrue(row["velocity_candidate"])
        self.assertFalse(row["impact_velocity_candidate"])
        self.assertFalse(evidence(shot(club=None))["impact_full_candidate"])
        row = evidence(shot(flags=["LaunchAngle"]))
        self.assertFalse(row["velocity_candidate"])
        self.assertTrue(row["launch_mask"]["speed_mph"])
        self.assertFalse(row["launch_mask"]["elevation_deg"])

    def test_course_inventory_with_independent_head_log(self):
        with tempfile.TemporaryDirectory() as tmp:
            file = Path(tmp) / "source.json"
            values = dict(
                id="one",
                clubSpeed=35,
                attackAngle=-4,
                clubPath=0,
                faceAngle=1,
                dynamicLoft=20,
                impactHeight=0,
                impactOffset=0.035,
                ballSpeed=50,
                launchAngle=12,
                launchDirection=1,
                spinRate=2800,
                spinAxis=0,
                reducedAccuracy=None,
                playerDexterity="Right",
            )
            file.write_text(
                json.dumps(
                    dict(
                        kind="SIMULATOR",
                        time="2025-05-01T18:00:00Z",
                        strokes=[
                            dict(club="Driver", measurement=values),
                            dict(
                                club="Driver",
                                measurement=values
                                | dict(id="two", reducedAccuracy=["SpinRate"]),
                            ),
                        ],
                    )
                )
            )
            key = next(read_shots([file]))["key"]
            folder = Path(tmp) / "first"
            survey = dict(
                head_id="H",
                source="fixture",
                vertices_mm=[[-40, -20], [40, -20], [40, 20], [-40, 20]],
                uncertainty_mm=1,
            )
            report = write_inventory(
                [file], folder, heads={key: "H"}, outlines={"H": survey}
            )
            data = (folder / "shots.jsonl").read_bytes()
            self.assertEqual(sha256(data).hexdigest(), report["shots_sha256"])
            self.assertEqual(report, json.loads((folder / "summary.json").read_text()))
            self.assertEqual(
                report["by_activity"]["Course play"]["impact_full_candidate"], 1
            )
            self.assertEqual(report["by_date"], {"2025-05-01": 2})
            self.assertEqual(
                [json.loads(s)["strike"] for s in data.splitlines()],
                ["inside", "unknown"],
            )
            with self.assertRaises(FileExistsError):
                write_inventory([file], folder)
            with self.assertRaises(ValueError):
                list(inventory([file], heads={"missing": "H"}))
            with self.assertRaises(ValueError):
                list(inventory([file], heads={key: "B"}, outlines={"B": survey}))
