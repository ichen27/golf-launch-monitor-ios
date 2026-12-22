"""Check the full-scene rig and its private answer key without a GPU."""

import json
import os
import unittest
from importlib.util import find_spec
from pathlib import Path
from types import SimpleNamespace

import numpy as np

from flight import RADIUS
from vision.omni_eval_motion import CLUBS, _frame, motion
from vision.omni_stage import pose_transforms
from vision.tee_study import engine

ARC = os.getenv("ARC_LAB_ROOT")


class MotionContract(unittest.TestCase):
    def test_complete_picker(self):
        self.assertEqual(len(set(CLUBS)), 39)
        self.assertEqual(CLUBS, tuple(engine(None)))

    def test_bad_requests_fail_before_loading_rig(self):
        valid = dict(
            club="7 iron",
            seed=0,
            split="dev",
            control=False,
            arc=None,
            ticks=range(-1, 2),
        )
        for change in (
            dict(club="6 wood typo"),
            dict(split="train"),
            dict(control=1),
            dict(seed=-1),
            dict(seed=True),
            dict(ticks=[]),
            dict(ticks=[0, 1, 1]),
            dict(ticks=[0, 2]),
            dict(ticks=[0, 1.0]),
            dict(ticks=[-481]),
            dict(ticks=[481]),
        ):
            with self.subTest(change=change), self.assertRaises(ValueError):
                motion(**(valid | change))

    def test_key_matches_render_shaft_endpoints_and_has_its_own_storage(self):
        rig = SimpleNamespace(
            grip_length=0.91,
            body=lambda t: ({"leftWrist": np.array([0.0, 0.0, t])}, None),
        )
        pose = dict(
            ball=[0, 0, RADIUS],
            head=[-0.02, -0.01, 0.012],
            shaft=[0, -0.6, 0.8],
            socket=[-0.037, -0.049, 0.011],
            face=np.eye(3).tolist(),
            spin=np.eye(3).tolist(),
        )
        frame = _frame(rig, 24, pose)
        self.assertAlmostEqual(frame["seconds"], 0.1)
        pts = frame["points"]
        self.assertAlmostEqual(pts["leftWrist"][2], 0.1)
        # Reproject both ends of the actual tube via the USD row transform.
        _, _, shaft = pose_transforms(pose, False)
        for name, z in (("shaftSocket", 0), ("shaftButt", rig.grip_length)):
            usd = np.array([0, 0, z, 1]) @ shaft
            np.testing.assert_allclose(pts[name], usd[:3] * [1, -1, 1])
        pose["ball"][2] = -1
        pose["face"][0][0] = 0
        pose["spin"][0][0] = 0
        self.assertEqual(pts["ball"][2], RADIUS)
        self.assertEqual(frame["face"][0][0], 1)
        self.assertEqual(frame["spin"][0][0], 1)


@unittest.skipUnless(ARC, "Requires local Arc Lab")
class MotionIntegration(unittest.TestCase):
    def test_all_clubs_tee_support_contact_and_motion(self):
        families = set()
        for i, club in enumerate(CLUBS):
            with self.subTest(club=club):
                plan, key = motion(
                    club, 111245 + i, "dev", False, Path(ARC), range(-1, 3)
                )
                self.assertNotIn(key["family"], families)
                families.add(key["family"])
                self.assertTrue(plan["interaction"]["training_ok"])
                self.assertEqual(plan["tee"], key["teeMM"] / 1000)
                self.assertEqual(plan["lie"]["support_m"], plan["tee"])
                self.assertEqual(plan["scene"]["tee_mm"], key["teeMM"])
                self.assertEqual(
                    bool(key["rejectedSupports"]), club != "Driver" and key["teeMM"] > 0
                )
                self.assertEqual(plan["scene"]["ball"], "white")
                self.assertEqual(plan["scene"]["ground"], "mat")
                self.assertGreater(key["launch"]["spin"], 0)
                self.assertGreater(key["flight"]["carryYards"], 0)
                self.assertFalse(
                    {"delivery", "launch", "flight", "control", "split"} & plan.keys()
                )
                json.dumps([plan, key], allow_nan=False)
                before, at, after, last = key["frames"]
                self.assertEqual(before["points"]["ball"], at["points"]["ball"])
                self.assertEqual(at["points"]["ball"], [0, 0, RADIUS + plan["tee"]])
                self.assertGreater(
                    last["points"]["ball"][0], after["points"]["ball"][0]
                )
                self.assertGreater(after["points"]["ball"][0], 0)
                for (pose,), frame in zip(plan["frames"], key["frames"], strict=True):
                    pts = frame["points"]
                    self.assertEqual(pts["clubface"], pts["club"])
                    self.assertEqual(pose["seconds"], frame["seconds"])
                    self.assertEqual(pts["ball"], pose["ball"])
                    for side in ("left", "right"):
                        for joint in ("Shoulder", "Wrist", "Hip", "Ankle", "Toe"):
                            self.assertIn(side + joint, pts)
                    center = (np.array(pts["leftWrist"]) + pts["rightWrist"]) / 2
                    np.testing.assert_allclose(pts["grip"], center, atol=1e-8)
                    np.testing.assert_allclose(
                        center,
                        np.array(pts["shaftButt"]) - 0.1 * np.array(pose["shaft"]),
                        atol=1e-6,
                    )

    def test_full_clock_and_control_pair(self):
        ticks = range(-240, 37)
        p, hit = motion("7 iron", 111265, "dev", False, Path(ARC), iter(ticks))
        _, miss = motion("7 iron", 111265, "dev", True, Path(ARC), ticks)
        self.assertEqual(hit["family"], miss["family"])
        self.assertEqual(hit["teeMM"], miss["teeMM"])
        self.assertEqual([f["tick"] for f in hit["frames"]], list(ticks))
        self.assertEqual(len(p["frames"]), 277)
        self.assertNotEqual(p["frames"][0][0]["golfer"], p["frames"][240][0]["golfer"])
        self.assertGreater(hit["frames"][-1]["points"]["ball"][0], 1)
        for field in ("delivery", "launch", "flight"):
            self.assertIsNone(miss[field])
        for a, b in zip(hit["frames"], miss["frames"], strict=True):
            self.assertEqual(b["points"]["ball"], hit["frames"][0]["points"]["ball"])
            self.assertEqual(b["spin"], miss["frames"][0]["spin"])
            for point in ("shaftSocket", "shaftButt", "clubface", "grip"):
                np.testing.assert_allclose(
                    np.subtract(b["points"][point], a["points"][point]),
                    [0, -0.16, 0],
                    atol=1e-8,
                )

    @unittest.skipUnless(find_spec("pxr"), "Requires OpenUSD")
    def test_live_usd_stage_agrees_with_answer_key(self):
        from pxr import Usd, UsdGeom

        from vision.omni_render import build_scene

        for club, seed in (("7 iron", 111265), ("Driver", 1234)):
            with self.subTest(club=club):
                plan, key = motion(club, seed, "dev", False, Path(ARC), range(-1, 3))
                stage = Usd.Stage.CreateInMemory()
                update = build_scene(stage, plan)
                self.assertTrue(stage.GetPrimAtPath("/World/Golfer"))
                tee = UsdGeom.Cylinder.Get(stage, "/World/Tee")
                self.assertEqual(bool(tee), plan["tee"] > 0)
                if tee:
                    self.assertAlmostEqual(tee.GetHeightAttr().Get(), plan["tee"])
                for (pose,), frame in zip(plan["frames"], key["frames"], strict=True):
                    update(pose)
                    for node, name in [
                        ("Ball", "ball"),
                        ("Head", "clubface"),
                        ("Shaft", "shaftSocket"),
                    ]:
                        m = stage.GetAttributeAtPath(
                            f"/World/{node}.xformOp:transform"
                        ).Get()
                        np.testing.assert_allclose(
                            np.array(m)[3, :3] * [1, -1, 1], frame["points"][name]
                        )
