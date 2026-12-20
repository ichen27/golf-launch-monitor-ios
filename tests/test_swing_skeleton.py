"""Bare iron rig tests using a synthetic rotating T-pose and a small club."""

import json
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision.swing_skeleton import export, hand_frames
from vision.video_swing_bind import _joints
from vision.video_swing_rig import _NAMES, _OFFSET, _PARENT


def hands():
    data = dict(names=[], parents=[], role=[], xyz_m=[])
    for side, sign in (("Left", 1), ("Right", -1)):
        root = len(data["names"])
        wrist = np.array([sign * 0.794, 0.52, 0])
        data["names"].append(side + "Wrist")
        data["parents"].append(-1)
        data["role"].append("wrist")
        data["xyz_m"].append(wrist.tolist())
        for j in range(5):
            count = 4 if not j else 5
            for k in range(count):
                i = len(data["names"])
                data["names"].append(f"{side}Finger{j}_{k}")
                data["parents"].append(root if k == 0 else i - 1)
                data["role"].append("tip" if k == count - 1 else "base")
                data["xyz_m"].append(
                    (
                        wrist
                        + [sign * (k + 1) * 0.01, 0.002 * k * k if j else 0, 0.01 * j]
                    ).tolist()
                )
    return data


def source(folder):
    from pxr import Gf, Usd, UsdGeom, UsdSkel, Vt

    stage = Usd.Stage.CreateInMemory()
    stage.SetStartTimeCode(0)
    stage.SetEndTimeCode(2)
    UsdGeom.SetStageUpAxis(stage, "Y")
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    UsdSkel.Root.Define(stage, "/Golfer")
    sk = UsdSkel.Skeleton.Define(stage, "/Golfer/Skeleton")
    sk.CreateJointsAttr(_joints())
    sk.CreateJointNamesAttr(list(_NAMES))
    rest = np.tile(np.eye(4), (len(_NAMES), 1, 1))
    rest[:, 3, :3] = _OFFSET
    bind = rest.copy()
    for i, p in enumerate(_PARENT[1:], 1):
        bind[i] = rest[i] @ bind[p]
    sk.CreateRestTransformsAttr(Vt.Matrix4dArray.FromNumpy(rest))
    sk.CreateBindTransformsAttr(Vt.Matrix4dArray.FromNumpy(bind))
    anim = UsdSkel.Animation.Define(stage, "/Golfer/ClubAnimation")
    anim.CreateJointsAttr(_joints())
    UsdSkel.BindingAPI.Apply(sk.GetPrim()).CreateAnimationSourceRel().SetTargets(
        [anim.GetPath()]
    )
    anim.CreateScalesAttr(Vt.Vec3hArray(len(_NAMES), Gf.Vec3h(1)))
    club = UsdGeom.Xform.Define(stage, "/Equipment")
    tr, rot = club.AddTranslateOp(), club.AddOrientOp()
    for t in range(3):
        offset = _OFFSET.astype("f")
        offset[0] = [0, t * 0.1, 0]
        q = Vt.QuatfArray(len(_NAMES), Gf.Quatf(1))
        q[0] = Gf.Quatf(np.cos(t * 0.4), 0, np.sin(t * 0.4), 0)
        tr.Set(Gf.Vec3d(0, t * 0.1, 0), t)
        rot.Set(q[0], t)
        anim.CreateTranslationsAttr().Set(Vt.Vec3fArray.FromNumpy(offset), t)
        anim.CreateRotationsAttr().Set(q, t)
    for name, z in [("Butt", 0.1), ("Grip", -0.15), ("Hosel", -0.8)]:
        UsdGeom.Mesh.Define(stage, "/Equipment/Shaft/" + name).CreatePointsAttr(
            [(0, 0, z)]
        )
    UsdGeom.Mesh.Define(stage, "/Equipment/Head/Grooves").CreatePointsAttr(
        [(x, y, z) for z in [-0.82, -0.80] for y in [-0.07, -0.01] for x in [0, 0.01]]
    )
    (folder / "animated").mkdir()
    stage.GetRootLayer().Export(str(folder / "animated/Iron.usdc"))
    (folder / "hand_frame.json").write_text(json.dumps(hands()))


class FrameTests(unittest.TestCase):
    def test_straight_and_curled_fingers_have_right_handed_local_axes(self):
        data = hands()
        frames = hand_frames(data)
        np.testing.assert_allclose(np.linalg.det(frames), 1, atol=1e-12)
        for i, p in enumerate(data["parents"]):
            if p in (-1, 0, 25):
                continue
            v = frames[i, 3, :3] - frames[p, 3, :3]
            np.testing.assert_allclose(
                frames[p, 0, :3], v / np.linalg.norm(v), atol=1e-12
            )
            if data["role"][i] == "tip":
                np.testing.assert_allclose(frames[i, :3, :3], frames[p, :3, :3])

    def test_reject_crosshand_cycles_collapsed_bones_and_invalid_names(self):
        for field, i, value in [
            ("parents", 26, 0),
            ("parents", 4, 4),
            ("xyz_m", 2, hands()["xyz_m"][1]),
            ("names", 4, "Hips"),
            ("names", 10, "a/b"),
        ]:
            data = hands()
            data[field][i] = value
            with self.assertRaises(ValueError):
                hand_frames(data)


@unittest.skipUnless(find_spec("pxr"), "OpenUSD optional")
class SkeletonTests(unittest.TestCase):
    def test_rotating_source_round_trip_and_baked_guides(self):
        from pxr import Usd, UsdGeom, UsdSkel

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source(root)
            result = export(root)
            self.assertEqual(result["joints"], 69)
            self.assertEqual(result["keys"], 3)
            self.assertEqual(result["max_body_error"], 0)
            self.assertEqual(result["max_club_error"], 0)
            self.assertLess(result["max_hand_gap_m"], 1e-6)
            stage = Usd.Stage.Open(str(root / "Rig.usdc"))
            self.assertFalse(any(p.IsA(UsdGeom.Mesh) for p in stage.Traverse()))
            self.assertEqual(stage.GetRootLayer().GetExternalReferences(), ())
            sk = UsdSkel.Skeleton.Get(stage, "/Rig/Skeleton")
            lengths = np.asarray(sk.GetPrim().GetAttribute("rig:boneLengthsM").Get())
            np.testing.assert_allclose(
                lengths[1:],
                np.linalg.norm(
                    np.asarray(sk.GetRestTransformsAttr().Get())[1:, 3, :3], axis=1
                ),
            )
            for name, n in (("Lead", 24), ("Trail", 24), ("Body", 21)):
                pts = UsdGeom.Points.Get(
                    stage, "/Rig/" + name + "Joints"
                ).GetPointsAttr()
                self.assertEqual(len(pts.Get()), n)
                self.assertEqual(pts.GetTimeSamples(), [0.0, 1.0, 2.0])
                self.assertFalse(
                    np.allclose(np.asarray(pts.Get(2)), np.asarray(pts.Get(0)))
                )

    def test_slipped_hand_fails_before_replacing_existing_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source(root)
            bad = hands()
            bad["xyz_m"][25][0] += 0.008
            (root / "hand_frame.json").write_text(json.dumps(bad))
            (root / "Rig.usdc").write_bytes(b"previous")
            with self.assertRaisesRegex(ValueError, "wrist attachment"):
                export(root)
            self.assertEqual((root / "Rig.usdc").read_bytes(), b"previous")
