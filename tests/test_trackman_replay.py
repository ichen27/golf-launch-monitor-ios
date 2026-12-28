"""The prediction path must never consume the recorded flight outcome."""

import csv
import json
import os
import subprocess
import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import numpy as np

from vision.trackman_kit import ticks
from vision.trackman_replay import bake, compare, forward
from vision.trackman_stage import motion, verify_stage

BALL = dict(
    massKg=0.0457,
    radiusM=0.0214,
    inertiaFactor=0.4,
    friction=0.44,
    stiffnessNPerM=2e6,
    restitution=0.88,
    ratePerMps=0.003,
)


def example():
    return dict(
        shot=9,
        source=1,
        row=9,
        reason=None,
        club="7 Iron",
        launch=dict(speed=105, loft=18, direction=2, spin=4900, axis=4),
        delivery=dict(
            club="7 Iron",
            clubSpeed=80,
            attack=-3,
            path=1,
            face=2,
            dynamicLoft=22,
            side=0,
            height=0,
        ),
        target=dict(forward=131, right=7, peak=22, hang=5.4, descent=40),
        total=dict(forward=137, right=8),
    )


def impact(restitution):
    return {
        "iron": dict(
            depthM=0.004,
            centerToeM=0,
            centerUpM=0,
            inertiaKgM2=[0.0002, 0.0003, 0.0004],
            normalResponse=dict(restitution=restitution, ratePerMps=0.002),
        )
    }


def contact_study():
    alternate = impact(0.85)
    node = dict(stiffnessScale=1, restitutionScale=0.98, frictionScale=1)
    alternate["iron"].update(
        faceMap=dict(
            sideMm=[-25, 25], heightMm=[-15, 15], nodes=[[node, node], [node, node]]
        ),
        sole=dict(
            centerToSoleM=0.013,
            radiusM=1.1,
            stiffnessNPerM=35000,
            resistanceNPerM=4000,
        ),
        shaft=dict(
            contactTimeS=0.0005,
            stiffnessNmPerRad=[50, 60, 35],
            dampingNmsPerRad=[0.03, 0.04, 0.03],
            inertiaKgM2=[0.004] * 3,
            angularRatePerM=[0, -0.4, 0.1],
        ),
    )
    return dict(impact=impact(0.85), impactWithGeometry=alternate)


class ReplayTests(unittest.TestCase):
    def test_incomplete_bake_does_not_publish_or_overwrite(self):
        with TemporaryDirectory() as td:
            root = Path(td)
            out = root / "review"
            with patch(
                "vision.trackman_replay.forward", side_effect=ValueError("bad air")
            ):
                with self.assertRaisesRegex(ValueError, "bad air"):
                    bake(root / "release", "arc", out, [example()])
            self.assertEqual(list(root.iterdir()), [])
            out.mkdir()
            sentinel = out / "preserve"
            sentinel.write_text("original")
            with self.assertRaises(FileExistsError):
                bake(root / "release", "arc", out, [example()])
            self.assertEqual(sentinel.read_text(), "original")

    def test_only_the_start_state_reaches_the_solver(self):
        r = example()
        with patch("vision.trackman_replay.subprocess.run") as run:
            run.return_value.stdout = json.dumps(
                dict(revision="abc", simulations=[dict(fps=240), None])
            )
            self.assertEqual(forward("test", [r], {})[1], [({"fps": 240}, None)])
            self.assertEqual(
                json.loads(run.call_args.kwargs["input"]),
                {"requests": [{"launch": r["launch"]}, {"delivery": r["delivery"]}]},
            )

    def test_fractional_touchdown_keeps_its_time_and_sign(self):
        result = dict(
            positions_m=[[0, 0, 0], [1, 0.1, 1], [2, 0.2, 0.1], [2.1, 0.3, 0]],
            events=[dict(time=1.6 / 240, position=[1.6, 0.17, 0])],
            summary=dict(restS=2.5 / 240),
        )
        t, p = motion(result, np.array([2, -1, 0.021335]))
        np.testing.assert_allclose(t, [0, 1, 1.6, 2, 2.5])
        np.testing.assert_allclose(p[2], [3.6, -1.17, 0.021335])

    def test_invalid_destination_fails_closed(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            with self.assertRaisesRegex(ValueError, "outside"):
                bake(root, "missing", root / "nested", [example()])
            self.assertFalse((root / "nested").exists())
            with self.assertRaisesRegex(ValueError, "eligible"):
                bake(root, "missing", root / "nested", [dict(reason="duplicate")])

    @unittest.skipUnless(
        os.environ.get("ARC_MATERIAL_CHECKOUT"), "Requires pinned engine"
    )
    def test_no_clipping_or_posthoc_changes_to_prediction(self):
        arc = os.environ["ARC_MATERIAL_CHECKOUT"]
        base = example()
        edit = {
            **base,
            "target": {},
            "total": None,
            "launch": dict(base["launch"], speed=120),
        }
        outside = {**base, "delivery": dict(base["delivery"], side=45)}
        _, [(launch, club), (different, same), (repeat, rejected)] = forward(
            arc, [base, edit, outside], {}
        )
        self.assertEqual(launch, repeat)
        self.assertNotEqual(launch, different)
        self.assertTrue(club)
        self.assertEqual(club, same)
        self.assertIsNone(rejected)
        self.assertEqual(club["events"][0]["kind"], "club")
        self.assertEqual(launch["events"][0]["kind"], "ground")

    @unittest.skipUnless(
        os.environ.get("ARC_MATERIAL_CHECKOUT"), "Requires pinned engine"
    )
    def test_geometry_switch_only_selects_a_delivery_profile(self):
        arc = os.environ["ARC_MATERIAL_CHECKOUT"]
        base = example()

        def geometry(**fields):
            return dict(base, delivery=dict(base["delivery"], **fields))

        pair = geometry(dynamicLie=62, swingRadius=1.1)
        rows = [
            base,
            pair,
            geometry(dynamicLie=62),
            geometry(swingRadius=1.1),
            geometry(dynamicLie=1.08, swingRadius=1.1),
            geometry(dynamicLie=62, swingRadius=1000),
        ]
        _, controls = forward(arc, [base, pair], {})
        self.assertEqual(controls[0], controls[1])
        regular, alternate = impact(0.8), impact(0.9)
        _, ordinary = forward(arc, [base, pair], {"golfStudy": {"impact": regular}})
        self.assertEqual(ordinary[0], ordinary[1])
        _, special = forward(arc, [base], {"golfStudy": {"impact": alternate}})
        self.assertNotEqual(ordinary[0][1]["launch"], special[0][1]["launch"])
        study = dict(impact=regular, impactWithGeometry=alternate)
        _, results = forward(arc, rows, {"golfStudy": study})
        summary = compare(pair, *results[1])
        self.assertEqual(summary["delivery_dynamic_lie_deg"], 62)
        self.assertEqual(summary["delivery_swing_radius_m"], 1.1)
        for i, (launch, club) in enumerate(results):
            self.assertEqual(launch, controls[0][0])
            self.assertEqual(club, special[0][1] if i == 1 else ordinary[0][1])

    @unittest.skipUnless(
        os.environ.get("ARC_MATERIAL_CHECKOUT"), "Requires pinned engine"
    )
    def test_shared_ball_and_matching_head_overrides(self):
        arc = os.environ["ARC_MATERIAL_CHECKOUT"]
        base = example()
        pair = dict(base, delivery=dict(base["delivery"], dynamicLie=62, swingRadius=1))
        head = dict(impact(0.85)["iron"], massKg=0.27, friction=0.48)
        study = dict(
            ballProperties=BALL,
            impact=dict(impact(0.75), byClub={"7 Iron": head}),
            impactWithGeometry=dict(
                impact(0.75), byClub={"7 Iron": dict(head, massKg=0.28)}
            ),
        )
        _, [(control, _)] = forward(arc, [base], {})
        _, [(ball_only, _)] = forward(
            arc, [base], {"golfStudy": {"ballProperties": BALL}}
        )
        _, paths = forward(arc, [base, pair], {"golfStudy": study})
        self.assertEqual(control["launch"], ball_only["launch"])
        self.assertNotEqual(
            control["summary"]["carryM"], ball_only["summary"]["carryM"]
        )
        for (launch, club), mass in zip(paths, [0.27, 0.28], strict=True):
            self.assertEqual(launch, ball_only)
            ball = launch["properties"]["ball"]
            self.assertEqual(ball, club["properties"]["ball"])
            self.assertEqual(ball["radiusM"], BALL["radiusM"])
            self.assertEqual(ball["massKg"], BALL["massKg"])
            self.assertEqual(ball["material"]["friction"], BALL["friction"])
            self.assertEqual(club["properties"]["club"]["massKg"], mass)
            self.assertEqual(club["properties"]["club"]["material"]["friction"], 0.48)
        self.assertNotEqual(paths[0][1]["launch"], paths[1][1]["launch"])

    @unittest.skipUnless(
        os.environ.get("ARC_MATERIAL_CHECKOUT"), "Requires pinned engine"
    )
    def test_contact_effects_are_delivery_only_and_rejections_are_local(self):
        base = example()
        delivery = dict(base["delivery"], dynamicLie=62, swingRadius=1, height=4)
        paired = dict(base, delivery=delivery)
        changed = dict(paired, launch=dict(base["launch"], speed=120), target={})
        stopped = dict(delivery, clubSpeed=15, dynamicLoft=55, height=15)
        separating = dict(
            delivery, clubSpeed=15, side=30, height=0, headOmegaRadS=[0, 0, 500]
        )
        rows = [dict(base, delivery=d) for d in (stopped, separating)] + [
            paired,
            changed,
        ]
        _, [(first, no_hit), (second, missed), (launch, club), (other, same)] = forward(
            os.environ["ARC_MATERIAL_CHECKOUT"], rows, {"golfStudy": contact_study()}
        )
        self.assertEqual(first, launch)
        self.assertEqual(second, launch)
        self.assertIsNone(no_hit)
        self.assertIsNone(missed)
        self.assertNotEqual(other, launch)
        self.assertEqual(club, same)
        self.assertNotIn("contactStudy", launch["events"][0])
        contact = club["events"][0]["contactStudy"]
        self.assertEqual(set(contact), {"faceMap", "sole", "shaft"})
        self.assertGreater(contact["sole"]["lossJ"], 0)

    @unittest.skipUnless(
        os.environ.get("ARC_MATERIAL_CHECKOUT"), "Requires pinned engine"
    )
    def test_nonapproaching_aligned_strike_skips_only_one_club(self):
        regular = impact(0.85)
        regular["iron"]["strike"] = dict(
            alignment=dict(faceDeg=1, loftDeg=1.5, faceDegPerMm=0.1, loftDegPerMm=0.1)
        )
        edge = example()
        edge["delivery"].update(
            face=20, path=-20, dynamicLoft=67, attack=-15, side=16, height=15.4
        )
        _, [(launch, skipped), (repeat, good)] = forward(
            os.environ["ARC_MATERIAL_CHECKOUT"],
            [edge, example()],
            {"golfStudy": {"impact": regular}},
        )
        self.assertEqual(launch, repeat)
        self.assertIsNone(skipped)
        self.assertIsNotNone(good)

    @unittest.skipUnless(
        os.environ.get("ARC_MATERIAL_CHECKOUT"), "Requires pinned engine"
    )
    def test_geometry_validation_precedes_even_empty_batches(self):
        bridge = Path(__file__).resolve().parents[1] / "vision" / "trackman_forward.mjs"
        head = impact(0.8)["iron"]
        custom = dict(impact(0.8), byClub={"7 Iron": head})
        for study, expected in (
            (dict(impactWithGeometry=impact(0.9)), "requires a base impact"),
            (
                dict(
                    impact=impact(0.8), impactWithGeometry={"wood": impact(0.9)["iron"]}
                ),
                "identical club families",
            ),
            (
                dict(impact=impact(0.8), impactWithGeometry=custom),
                "identical club overrides",
            ),
            (
                dict(
                    impact=custom,
                    impactWithGeometry=dict(impact(0.8), byClub={"8 Iron": head}),
                ),
                "identical club overrides",
            ),
            (dict(ballProperties={"radiusM": 0.0214}), "Invalid golf ball properties"),
            (
                dict(impact=impact(0.8), impactWithGeometry=impact(2)),
                "Invalid golf impact",
            ),
            (
                dict(impact=impact(2), impactWithGeometry=impact(0.9)),
                "Invalid golf impact",
            ),
        ):
            with self.subTest(expected=expected):
                result = subprocess.run(
                    ["node", bridge, os.environ["ARC_MATERIAL_CHECKOUT"]],
                    input=json.dumps(dict(study=study, requests=[])),
                    text=True,
                    capture_output=True,
                    timeout=30,
                )
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(expected, result.stderr)

    @unittest.skipUnless(
        find_spec("pxr")
        and os.environ.get("ARC_MATERIAL_CHECKOUT")
        and os.environ.get("COUPLED_SCENES"),
        "Requires pinned engine, USD and release",
    )
    def test_private_contact_report_only_contains_enabled_club_shots(self):
        arc = os.environ["ARC_MATERIAL_CHECKOUT"]
        base = example()
        delivery = dict(base["delivery"], dynamicLie=62, swingRadius=1)
        paired = dict(base, shot=10, delivery=delivery)
        records = [base, paired, dict(base, shot=11, delivery=None)]
        profile = contact_study()
        _, [(_, club)] = forward(arc, [paired], {"golfStudy": profile})
        with TemporaryDirectory() as folder:
            dest = Path(folder) / "out"
            study = Path(folder) / "study.json"
            study.write_text(json.dumps(profile))
            report = bake(os.environ["COUPLED_SCENES"], arc, dest, records, study)
            self.assertEqual(report["counts"]["Club"], 2)
            self.assertEqual(report["counts"]["ClubContact"], 1)
            self.assertEqual(
                json.loads((dest / "ClubContact.json").read_text()),
                {"10": club["events"][0]["contactStudy"]},
            )

    @unittest.skipUnless(
        find_spec("pxr")
        and os.environ.get("ARC_MATERIAL_CHECKOUT")
        and os.environ.get("COUPLED_SCENES"),
        "Requires pinned engine, USD and release",
    )
    def test_custom_ball_touches_the_mat_in_each_replay(self):
        from pxr import Usd, UsdGeom

        with TemporaryDirectory() as folder:
            dest = Path(folder) / "out"
            study = Path(folder) / "study.json"
            study.write_text(json.dumps({"ballProperties": BALL}))
            report = bake(
                os.environ["COUPLED_SCENES"],
                os.environ["ARC_MATERIAL_CHECKOUT"],
                dest,
                [example()],
                study,
            )
            radius = BALL["radiusM"]
            self.assertEqual(report["ball_radius_m"], radius)
            for mode in ("Matched", "Launch", "Club"):
                path = dest / mode / "0009.usdc"
                stage = Usd.Stage.Open(str(path))
                mat = stage.GetPrimAtPath("/World/Venue/Set")
                z = mat.GetAttribute("xformOp:translate").Get()[2]
                ball = UsdGeom.Sphere.Get(stage, "/World/ShotBall")
                self.assertEqual(ball.GetRadiusAttr().Get(), radius)
                np.testing.assert_allclose(
                    ball.GetExtentAttr().Get(), [[-radius] * 3, [radius] * 3]
                )
                motion = ball.GetPrim().GetAttribute("xformOp:translate")
                for tick in (0, stage.GetEndTimeCode()):
                    self.assertAlmostEqual(motion.Get(tick)[2] - z, radius, places=10)

    @unittest.skipUnless(
        find_spec("pxr")
        and os.environ.get("ARC_MATERIAL_CHECKOUT")
        and os.environ.get("COUPLED_SCENES"),
        "Requires pinned engine, USD and release",
    )
    def test_portable_playback_has_correct_landing_and_clock(self):
        from pxr import Usd, UsdGeom

        with TemporaryDirectory() as folder:
            dest = Path(folder) / "out"
            r = example()
            report = bake(
                os.environ["COUPLED_SCENES"],
                os.environ["ARC_MATERIAL_CHECKOUT"],
                dest,
                [r],
            )
            self.assertTrue(report["review_only"])
            self.assertNotIn("ClubContact", report["counts"])
            self.assertFalse((dest / "ClubContact.json").exists())
            with (dest / "Replay.csv").open() as f:
                row = next(csv.DictReader(f))
            self.assertEqual(row["club_status"], "available")
            self.assertNotEqual(row["tm_forward_m"], row["launch_forward_m"])
            overview = Usd.Stage.Open(str(dest / "Compare/0009.usdc"))
            marker = overview.GetPrimAtPath("/World/Matched").GetAttribute(
                "xformOp:translate"
            )
            for probe in (True, False):
                keys = ticks(marker, probe, overview.GetEndTimeCode())
                self.assertGreater(keys[-1], marker.GetTimeSamples()[-1])
                self.assertEqual(keys[-1], overview.GetEndTimeCode())
            self.assertEqual(float(row["delivery_speed_mph"]), 80.0)
            self.assertEqual(float(row["delivery_offset_mm"]), 0.0)
            for mode in ("Matched", "Launch", "Club"):
                path = dest / mode / "0009.usdc"
                stage = Usd.Stage.Open(str(path))
                attr = stage.GetPrimAtPath("/World/ShotBall").GetAttribute(
                    "xformOp:translate"
                )
                times = ticks(attr, False)
                self.assertEqual(times[0], 0)
                self.assertEqual(times[-1], stage.GetEndTimeCode())
                np.testing.assert_allclose(np.diff(times[:-1]), 8)
                self.assertLessEqual(times[-1] - times[-2], 8)
                for t in ticks(attr, True):
                    camera = UsdGeom.Camera.Get(stage, "/World/Follow").GetCamera(t)
                    self.assertTrue(camera.frustum.Intersects(attr.Get(t)))
                if mode == "Matched":
                    self.assertAlmostEqual(times[-1] / 240, 5.4)
                    np.testing.assert_allclose(
                        np.array(attr.Get(times[-1])) - attr.Get(0), [131, -7, 0]
                    )
                    self.assertAlmostEqual(
                        max(attr.Get(t)[2] for t in attr.GetTimeSamples())
                        - attr.Get(0)[2],
                        22,
                    )
                    with self.assertRaisesRegex(ValueError, "position"):
                        verify_stage(
                            path,
                            attr.GetTimeSamples(),
                            np.zeros((len(attr.GetTimeSamples()), 3)),
                        )
                else:
                    self.assertGreater(
                        stage.GetEndTimeCode() / 240,
                        float(row[mode.lower() + "_hang_s"]),
                    )
