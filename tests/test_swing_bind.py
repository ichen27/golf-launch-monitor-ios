"""Synthetic body and finger skinning checks, independent of private assets."""

import json
import shutil
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from tests.test_swing_skeleton import hands, source
from vision.swing_bind import export, influences
from vision.swing_skeleton import export as bare


class WeightTests(unittest.TestCase):
    def test_all_joints_receive_weights_and_neighboring_vertices_blend(self):
        data = hands()
        xyz = np.array(data["xyz_m"][:25])
        parents = data["parents"][:25]
        points = np.vstack(
            [xyz, 0.5 * (xyz[3] + xyz[4]), 0.51 * xyz[3] + 0.49 * xyz[4]]
        )
        ids, w = influences(points, xyz, parents)
        self.assertEqual(ids.shape, (27, 4))
        self.assertEqual(set(ids[w > 0.001]), set(range(25)))
        self.assertTrue(np.all(w >= 0))
        np.testing.assert_allclose(w.sum(1), 1, atol=1e-6)
        self.assertTrue((w[:, 1] > 0.05).any())
        self.assertEqual(ids[-1, 0], ids[-2, 0])
        np.testing.assert_allclose(w[-1], w[-2], atol=0.015)
        # Influence maps depend on distances, not a particular world origin.
        moved, weights = influences(points + [2, 3, 4], xyz + [2, 3, 4], parents)
        np.testing.assert_allclose(weights, w, atol=1e-7)
        np.testing.assert_array_equal(moved[:, 0], ids[:, 0])

    def test_invalid_inputs_raise(self):
        data = hands()
        xyz = np.array(data["xyz_m"][:25])
        p = data["parents"][:25]
        for points, parents in [
            (xyz * float("nan"), p),
            (xyz, [-1, 2] + p[2:]),
            (xyz[:-1], p),
            (xyz * 0, p),
        ]:
            with self.assertRaises(ValueError):
                influences(xyz, points, parents)


def fixture(folder):
    from pxr import Gf, Sdf, Usd, UsdGeom, UsdSkel

    source(folder)
    f = Usd.Stage.Open(str(folder / "animated/Iron.usdc"))
    mesh = UsdGeom.Mesh.Define(f, "/Golfer/Skin")
    mesh.CreatePointsAttr([(0, 0, 0), (0.12, 0.45, 0), (0.15, 1.1, 0.2)])
    api = UsdSkel.BindingAPI.Apply(mesh.GetPrim())
    api.CreateSkeletonRel().SetTargets(["/Golfer/Skeleton"])
    api.CreateGeomBindTransformAttr(Gf.Matrix4d(1))
    api.CreateJointIndicesPrimvar(False, 1).Set([0, 1, 2])
    api.CreateJointWeightsPrimvar(False, 1).Set([1.0, 1.0, 1.0])
    xyz = hands()["xyz_m"]
    for name, pts in (
        ("Lead", xyz[:25]),
        ("Trail", xyz[25:]),
        ("GloveTab", xyz[4:7]),
        ("TrailNail", xyz[27:30]),
    ):
        UsdGeom.Mesh.Define(f, "/Equipment/Hands/" + name).CreatePointsAttr(pts)
    f.GetRootLayer().Save()
    (folder / "assets").mkdir()
    for asset, root, children in [
        ("blue_R", "Golfer", ["Skin"]),
        ("7i_R", "Equipment", ["Shaft", "Head", "Hands"]),
    ]:
        s = Usd.Stage.CreateInMemory()
        s.SetDefaultPrim(
            s.DefinePrim("/" + root, "SkelRoot" if root == "Golfer" else "Xform")
        )
        for name in children:
            path = "/" + root + "/" + name
            Sdf.CopySpec(f.GetRootLayer(), path, s.GetRootLayer(), path)
        s.GetRootLayer().Export(str(folder / "assets" / (asset + ".usdc")))
    bare(folder)


@unittest.skipUnless(find_spec("pxr"), "OpenUSD optional")
class FittedTests(unittest.TestCase):
    def test_relocatable_overlay_and_articulated_session_edits(self):
        from pxr import Usd, UsdGeom, UsdSkel

        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            fixture(folder)
            result = export(folder)
            self.assertEqual(result["keys"], 3)
            self.assertEqual(result["hand_meshes"], 4)
            self.assertLess(result["max_hand_gap_m"], 1e-6)
            self.assertLess(result["max_body_gap_m"], 1e-6)
            for side in ("Lead", "Trail"):
                self.assertGreater(result["test_knuckle_max_motion_m"][side], 0.001)
            moved = folder / "relocated"
            moved.mkdir()
            for asset in ["Fitted.usdc", "Rig.usdc", "assets"]:
                shutil.move(str(folder / asset), str(moved / asset))
            stage = Usd.Stage.Open(str(moved / "Fitted.usdc"))
            self.assertFalse(
                any(
                    p.IsA(UsdGeom.BasisCurves) or p.IsA(UsdGeom.Points)
                    for p in stage.Traverse()
                )
            )
            self.assertTrue(stage.GetPrimAtPath("/Rig/Equipment/Iron/Shaft/Butt"))
            prim = stage.GetPrimAtPath("/Rig/Gloves/Hands/GloveTab")
            self.assertEqual(
                str(UsdSkel.BindingAPI(prim).GetInheritedSkeleton().GetPath()),
                "/Rig/Skeleton",
            )
            # A temporary knuckle edit must not persist in either layer.
            bare_stage = Usd.Stage.Open(str(moved / "Rig.usdc"))
            for t in range(3):

                def rotations(scene):
                    return np.asarray(
                        UsdSkel.Animation.Get(scene, "/Rig/Animation")
                        .GetRotationsAttr()
                        .Get(t)
                    )

                np.testing.assert_array_equal(rotations(bare_stage), rotations(stage))

    def test_mismatched_bare_rig_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            fixture(folder)
            changed = hands()
            changed["xyz_m"][6][0] += 0.001
            (folder / "hand_frame.json").write_text(json.dumps(changed))
            with self.assertRaisesRegex(ValueError, "rebuild"):
                export(folder)
            self.assertFalse((folder / "Fitted.usdc").exists())
