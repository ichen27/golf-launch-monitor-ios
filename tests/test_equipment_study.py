"""Direct equipment routing and optional integration with the pinned checkout."""

import csv
import hashlib
import json
import math
import os
import subprocess
import unittest
from copy import deepcopy
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from vision.equipment_study import assign, registry
from vision.material_review import _provenance
from vision.trackman_replay import bake, forward

ARC = os.environ.get("ARC_MATERIAL_CHECKOUT")
RELEASE = os.environ.get("COUPLED_SCENES")


def record(row=1, club="Driver"):
    return dict(
        shot=row,
        source=1,
        row=row,
        reason=None,
        club=club,
        launch=dict(speed=130, loft=14, direction=2, spin=3000, axis=1),
        delivery=dict(
            club=club,
            clubSpeed=92,
            attack=2,
            path=0,
            face=0,
            dynamicLoft=14,
            side=13,
            height=-2,
        ),
        target=dict(forward=195, right=8, peak=24, hang=5.7, descent=34),
        total=None,
    )


def setup(key):
    return dict(
        id=key,
        club="Driver",
        headId=key,
        head={},
        ballId="ball",
        ball={"radiusM": 0.021335},
        shaftId="shaft",
        evidence=dict(
            head="illustrative",
            face="illustrative",
            shaft="illustrative",
            ball="illustrative",
        ),
    )


class EquipmentTests(unittest.TestCase):
    def test_route_only_unique_matches_and_keep_coverage(self):
        a, b = setup("a"), setup("b")
        with self.assertRaises(ValueError):
            registry({"setups": [a, a]})
        with self.assertRaises(ValueError):
            registry({"setups": [a], "impact": {}})
        original = record()
        rows = [original, record(2, "7 Iron"), dict(record(3), reason="duplicate")]
        indexed = registry({"setups": [a]})
        routed, _ = assign(rows, indexed, subset=True)
        self.assertNotIn("setupId", original)
        self.assertEqual(routed[0]["setupId"], "a")
        self.assertEqual(routed[1]["reason"], "unsupported_setup_club")
        self.assertEqual(routed[2]["reason"], "duplicate")
        with self.assertRaisesRegex(ValueError, "matching"):
            assign([original], registry({"setups": [a, b]}), subset=True)
        for invalid in (dict(original, setupId="unknown"), dict(rows[1], setupId="a")):
            with self.assertRaisesRegex(ValueError, "mismatched"):
                assign([invalid], indexed, subset=True)
        with self.assertRaisesRegex(ValueError, "requires"):
            assign([dict(original, setupId="a")], None)

    def test_explicit_assignment_is_preimpact_only(self):
        base = record()
        study = {"setups": [setup("a"), setup("b")]}
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "map.csv"
            path.write_text(
                "source,row,setup_id,normal_rad_s,toe_rad_s,up_rad_s\n1,1,b,0,-12,35\n"
            )
            assigned, digest = assign([base, record(2)], registry(study), path)
            self.assertEqual(digest, hashlib.sha256(path.read_bytes()).hexdigest())
            self.assertEqual(assigned[1]["reason"], "no_setup_assignment")
            self.assertNotIn("headOmegaRadS", base["delivery"])
            with patch("vision.trackman_replay.subprocess.run") as run:
                sim = {"fps": 240, "setupId": "b"}
                run.return_value.stdout = json.dumps(
                    dict(revision="abc", simulations=[sim, sim])
                )
                forward("arc", assigned[:1], {"golfStudy": study})
                payload = json.loads(run.call_args.kwargs["input"])
                self.assertEqual(
                    payload["requests"],
                    [
                        {"launch": base["launch"], "setupId": "b"},
                        {
                            "delivery": dict(
                                base["delivery"], headOmegaRadS=[0, -12, 35]
                            ),
                            "setupId": "b",
                        },
                    ],
                )
                run.return_value.stdout = json.dumps(
                    dict(revision="abc", simulations=[sim, dict(sim, setupId="a")])
                )
                with self.assertRaisesRegex(ValueError, "different equipment"):
                    forward("arc", assigned[:1], {"golfStudy": study})

    def test_reject_incomplete_unmatched_or_outcome_columns(self):
        indexed = registry({"setups": [setup("a")]})
        abc = "source,row,setup_id"
        omega = abc + ",normal_rad_s,toe_rad_s,up_rad_s"
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "map.csv"
            for content in [
                f"{abc}\n1,1,a\n1,1,a",
                f"{abc}\n1,2,a",
                f"{abc}\n1,1,unrecognized",
                f"{abc},speed\n1,1,a,120",
                f"{omega}\n1,1,a,0,,10",
                f"{omega}\n1,1,a,0,3,nan",
                f"{omega}\n1,1,a,501,0,0",
            ]:
                path.write_text(content)
                with self.subTest(content=content), self.assertRaises(ValueError):
                    assign([record()], indexed, path)

    def test_material_provenance_reports_selected_components(self):
        a, b = setup("a"), setup("b")
        req = {
            "delivery": record()["delivery"],
            "setupId": "b",
            "golfStudy": {"setups": [a, b]},
        }
        props = {
            "ball": dict(b["ball"], material={}),
            "club": {"rotation": {}},
            "ground": {"material": {}},
        }
        info = _provenance(req, {}, props, "b")["study_source"]
        self.assertEqual(info["equipment"]["headId"], "b")
        self.assertEqual(info["stages"], ["impact", "ballProperties"])
        with self.assertRaisesRegex(ValueError, "different equipment"):
            _provenance(req, {}, props, "a")


@unittest.skipUnless(ARC, "Requires pinned Arc Lab")
class EquipmentReplayTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        module = Path(__file__).resolve().parents[1] / "vision" / "material_replay.mjs"
        script = """
         const {loadEngine} = await import(process.argv[1])
         const {exampleSetups} = await loadEngine(process.argv[2])
         console.log(JSON.stringify({setups:exampleSetups}))
        """
        cls.study = json.loads(
            subprocess.check_output(
                ["node", "--input-type=module", "-e", script, module.as_uri(), ARC],
                timeout=15,
            )
        )

    def test_short_loading_curve_preserves_launch_and_flags_club_no_read(self):
        setup = deepcopy(self.study["setups"][0])
        setup["ball"]["compression"] = setup["ball"]["compression"][:2]
        _, [(launch, club)] = forward(
            ARC, [record()], {"golfStudy": {"setups": [setup]}}
        )
        self.assertIsNotNone(launch)
        self.assertIsNone(club)

    def test_same_club_uses_different_properties_and_ignores_launch(self):
        a, b = self.study["setups"]
        first = dict(record(), setupId=a["id"])
        second = dict(record(2), setupId=b["id"])
        changed = dict(first, launch=dict(first["launch"], speed=150), target={})
        _, [(pathA, clubA), (pathB, clubB), (pathC, again)] = forward(
            ARC, [first, second, changed], {"golfStudy": self.study}
        )
        self.assertEqual(clubA, again)
        # TrackMan reports face and loft at the strike. Even a profile
        # designed for a center-referenced rig must not add curvature twice.
        for frame in ("center", "strike"):
            alternate = deepcopy(a)
            alternate["head"]["curvature"]["frame"] = frame
            _, [(_, same)] = forward(
                ARC, [first], {"golfStudy": {"setups": [alternate]}}
            )
            self.assertEqual(same, clubA)
            x, y, z = same["events"][0]["normal"]
            self.assertAlmostEqual(
                math.degrees(math.atan2(y, x)), first["delivery"]["face"]
            )
            self.assertAlmostEqual(
                math.degrees(math.asin(z)), first["delivery"]["dynamicLoft"]
            )

        self.assertNotEqual(pathA["launch"], pathC["launch"])
        self.assertNotEqual(clubA["launch"], clubB["launch"])
        for path, club, selected in ((pathA, clubA, a), (pathB, clubB, b)):
            self.assertEqual(path["setupId"], selected["id"])
            self.assertNotIn("club", path["properties"])
            self.assertEqual(path["properties"]["ball"], club["properties"]["ball"])
            self.assertEqual(
                path["properties"]["ball"]["material"]["rebound"],
                selected["ball"]["rebound"],
            )
            self.assertIn("compressionEstimate", club["events"][0])

    @unittest.skipUnless(RELEASE and find_spec("pxr"), "Requires release and USD")
    def test_equipment_export_keeps_mixed_balls_on_the_mat(self):
        from pxr import Usd, UsdGeom

        a, b = self.study["setups"]
        b = dict(b, ball=dict(b["ball"], radiusM=0.0214))
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            profile, mapping, dest = (
                root / "profile.json",
                root / "map.csv",
                root / "review",
            )
            profile.write_text(json.dumps({"setups": [a, b]}))
            mapping.write_text(
                f"source,row,setup_id,normal_rad_s,toe_rad_s,up_rad_s\n1,1,{a['id']},0,-5,10\n1,2,{b['id']},,,\n"
            )
            summary = bake(
                RELEASE, ARC, dest, [record(), record(2), record(3)], profile, mapping
            )
            self.assertIsNone(summary["ball_radius_m"])
            self.assertEqual(summary["face_frame"], "strike")
            self.assertEqual(summary["excluded"], {"no_setup_assignment": 1})
            self.assertEqual(summary["counts"]["ClubContact"], 2)
            contacts = json.loads((dest / "ClubContact.json").read_text())
            self.assertEqual(
                contacts["1"]["event"]["contactStudy"]["shaft"]["initialRadS"],
                [0, -5, 10],
            )
            with (dest / "Replay.csv").open() as handle:
                rows = list(csv.DictReader(handle))
            mat = []
            for row, equipment in zip(rows, [a, b], strict=True):
                self.assertEqual(row["setup_id"], equipment["id"])
                name = f"{int(row['shot']):04d}.usdc"
                for folder in ("Matched", "Launch", "Club"):
                    stage = Usd.Stage.Open(str(dest / folder / name))
                    sphere = UsdGeom.Sphere.Get(stage, "/World/ShotBall")
                    radius = sphere.GetRadiusAttr().Get()
                    self.assertEqual(radius, equipment["ball"]["radiusM"])
                    center = sphere.GetPrim().GetAttribute("xformOp:translate").Get(0)
                    mat.append(center[2] - radius)
            self.assertLess(max(mat) - min(mat), 1e-10)
