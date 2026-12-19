"""Synthetic fixtures for the full picker, tee support and face contact."""

import json
import os
import subprocess
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from flight import RADIUS
from vision.engine_video import EngineSwing, club_name, native_club
from vision.omni_contact import _sole
from vision.omni_equipment import club_spec, tee_height
from vision.omni_scenes import design, prepare_scene, sample, setup

ROOT = Path(__file__).resolve().parents[1]


def javascript(expression):
    return json.loads(
        subprocess.check_output(
            ["node", "--input-type=module", "-e", expression], cwd=ROOT, text=True
        )
    )


class PickerGeometry(unittest.TestCase):
    def test_exact_picker_round_trip_and_solid_dimensions(self):
        bag = javascript(
            "import {trainingBag} from './course/engine/trainingBag.js';"
            "console.log(JSON.stringify(trainingBag))"
        )
        self.assertEqual(len({club_name(label) for label in bag}), 39)
        for label, data in bag.items():
            with self.subTest(label=label):
                club = club_name(label)
                self.assertEqual(native_club(club), label)
                spec = club_spec(club)
                self.assertEqual(spec["loft_deg"], data["loft"])
                self.assertTrue(0.84 < spec["shaft_span_m"] < spec["playing_m"] < 1.2)
                points = _sole(club, spec["volume_cc"], True, level_driver=True)
                self.assertTrue(np.isfinite(points).all())
                self.assertGreater(np.ptp(points[:, 1]), 0.060)
        for suffix, first in (("W", 3), ("H", 2), ("i", 2)):
            lengths = [
                club_spec(f"{i}{suffix}")["shaft_span_m"] for i in range(first, 10)
            ]
            self.assertTrue((np.diff(lengths) < 0).all())
        for invalid in ("GW 44°", "SW 52°", "LW 57°", "PW 70°"):
            with self.assertRaises(ValueError):
                club_name(invalid)

    def test_integer_clearance_and_legacy_defaults(self):
        self.assertEqual(tee_height("Driver", {}), 0.035)
        self.assertEqual(tee_height("3W", {}), 0)
        for club in ("Driver", "7i", "9H", "PW44°"):
            for mm in range(103):
                self.assertEqual(tee_height(club, {"tee_mm": mm}), mm / 1000)
            for invalid in (-1, True, False, 35.0, 0.5, None, "1", 103):
                with self.assertRaisesRegex(ValueError, "tee_mm"):
                    tee_height(club, {"tee_mm": invalid})

    def test_setup_mismatch_fails_before_motion(self):
        event = dict(
            id="sample", club="Driver", delivery={"attack": 1}, teeMM=0, split="train"
        )
        spec = design(event, "range", 1)
        self.assertEqual(spec["tee_mm"], 0)
        row = dict(
            event="sample", family="sample", split="train", club="Driver", scene=spec
        )
        with self.assertRaisesRegex(ValueError, "tee height mismatch"):
            setup(event, dict(row, scene=dict(spec, tee_mm=35)), None)
        with self.assertRaisesRegex(ValueError, "delivery club mismatch"):
            setup(dict(event, delivery={"club": "8 wood"}), row, None)
        with self.assertRaisesRegex(ValueError, "flight tee height mismatch"):
            design(dict(event, config={"teeMM": 1}), "range", 1)
        with self.assertRaisesRegex(ValueError, "Camera and event tee"):
            EngineSwing(event, 1, 0.035)

    @unittest.skipUnless(
        os.getenv("ARC_LAB_ROOT") and find_spec("pxr"), "Arc Lab and OpenUSD"
    )
    def test_scene_contacts_and_support_at_actual_height(self):
        from pxr import Usd, UsdGeom

        from vision.omni_render import build_scene

        events = javascript(
            """
            import {bagEvent} from './course/bag_events.mjs';
            const names = ['Driver', '8 wood', '9 hybrid', '2 iron', 'LW 64°', '7 iron'];
            console.log(JSON.stringify(names.map((club, i) => bagEvent({
                club, teeMM: [0, 1, 91, 32, 102, 0][i],
                id: 'smoke'+i, split: 'train', seed: 'smoke-'+i
            }))));
            """
        )
        for e in events:
            with self.subTest(label=e["club"], height=e["teeMM"]):
                club = club_name(e["club"])
                spec = dict(design(e, "range", 101), ground="tee-grass")
                row = dict(
                    event=e["id"],
                    family=e["id"],
                    club=club,
                    scene=spec,
                    split="train",
                    control=False,
                )
                plan, _, swing = prepare_scene(
                    e,
                    row,
                    os.environ["ARC_LAB_ROOT"],
                    samples=1,
                    fidelity=True,
                    fit_arms=True,
                    review=True,
                    motion_profile="measured" if club == "7i" else None,
                )
                height = e["teeMM"] / 1000
                self.assertTrue(plan["interaction"]["training_ok"])
                self.assertEqual(plan["lie"]["support_m"], height)
                self.assertEqual(plan["lie"]["recess_m"], 0)
                contact = sample(swing, 0, spec["golfer"])
                np.testing.assert_allclose(contact["ball"], [0, 0, height + RADIUS])
                face_point = (np.asarray(contact["ball"]) - contact["head"]) @ contact[
                    "face"
                ]
                np.testing.assert_allclose(
                    face_point * 1000,
                    [RADIUS * 1000, e["delivery"]["side"], e["delivery"]["height"]],
                    atol=1e-6,
                )
                self.assertAlmostEqual(swing.pose(e["path"][-1][0])[0][2], RADIUS)
                stage = Usd.Stage.CreateInMemory()
                build_scene(stage, plan)(contact)
                support = UsdGeom.Cylinder.Get(stage, "/World/Tee")
                self.assertEqual(bool(support), height > 0)
                if support:
                    self.assertAlmostEqual(support.GetHeightAttr().Get(), height)
                    z = support.GetPrim().GetAttribute("xformOp:translate").Get()[2]
                    self.assertAlmostEqual(z, height / 2)
                if club in ("Driver", "8W", "9H"):
                    hull = np.asarray(
                        stage.GetAttributeAtPath("/World/Head/Crown.points").Get()
                    )
                    sole = _sole(
                        club, plan["equipment"]["volume_cc"], True, level_driver=True
                    )
                    np.testing.assert_allclose(
                        hull.reshape(16, 40, 3)[:, [*range(20, 40), 0]] * [1, -1, 1],
                        sole.reshape(16, 21, 3),
                        atol=1e-8,
                    )
