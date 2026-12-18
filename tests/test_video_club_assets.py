"""Grip anatomy, T-pose skin and mirrored face geometry, with no camera data."""

import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision.omni_equipment import club_spec
from vision.video_club_assets import (
    make_character,
    make_equipment,
    sweet_spot,
    wrist_offsets,
)
from vision.video_swing_bind import _rest
from vision.video_swing_rig import _NAMES, _OFFSET


class PlacementTests(unittest.TestCase):
    def test_anatomical_wrist_order_and_body_side(self):
        right = wrist_offsets(False)
        np.testing.assert_allclose(
            right, [[0.035, 0.034, 0.064], [-0.036, 0.039, -0.019]]
        )
        np.testing.assert_allclose(wrist_offsets(True), right[::-1] * [1, -1, 1])
        for club in ("Driver", "3W", "7i", "PW"):
            face = sweet_spot(club, False)
            self.assertLess(face[1], 0)
            self.assertGreater(face[0], 0)
            np.testing.assert_allclose(sweet_spot(club, True), face * [1, -1, 1])


@unittest.skipUnless(find_spec("pxr"), "requires OpenUSD")
class AssetTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.grasp = self.root / "grasp.npz"
        # A single marked triangle for each wrist distinguishes reflections
        # from rotations without requiring the optional marching-cubes bake.
        parts = {}
        for side, wrist in zip(
            ("Lead", "Trail"), wrist_offsets(True)[::-1], strict=True
        ):
            parts[side + "points"] = wrist + np.array(
                [[0, 0, 0], [0.01, 0, 0], [0, 0.01, 0]]
            )
            parts[side + "faces"] = np.array([[0, 1, 2]])
            parts[side + "normals"] = np.tile([0.0, 0.0, 1.0], (3, 1))
        np.savez(self.grasp, **parts)

    def test_grasp_reflection_preserves_winding_and_attachment(self):
        from pxr import Usd, UsdGeom, UsdShade

        before = self.grasp.read_bytes()
        for lefty in (False, True):
            path = self.root / f"grip-{lefty}.usdc"
            make_equipment(path, "7i", lefty, self.grasp)
            stage = Usd.Stage.Open(str(path))
            self.assertEqual(str(stage.GetDefaultPrim().GetPath()), "/Equipment")
            self.assertEqual(UsdGeom.GetStageMetersPerUnit(stage), 1)
            self.assertEqual(UsdGeom.GetStageUpAxis(stage), "Y")
            for part, material, index in (
                ("Lead", "Glove", int(lefty)),
                ("Trail", "Skin", 1 - int(lefty)),
            ):
                mesh = UsdGeom.Mesh.Get(stage, "/Equipment/Hands/" + part)
                points = np.asarray(mesh.GetPointsAttr().Get())
                np.testing.assert_allclose(points[0], wrist_offsets(lefty)[index])
                a, b, c = points[np.asarray(mesh.GetFaceVertexIndicesAttr().Get())]
                normal = np.asarray(mesh.GetNormalsAttr().Get())[0]
                self.assertGreater(np.cross(b - a, c - a) @ normal, 0)
                paint = UsdShade.MaterialBindingAPI(
                    mesh.GetPrim()
                ).ComputeBoundMaterial()[0]
                self.assertEqual(paint.GetPrim().GetName(), material)
        self.assertEqual(self.grasp.read_bytes(), before)

    def test_actual_faces_lie_loft_taper_and_lateral_clearance(self):
        from pxr import Usd, UsdGeom

        for club in ("Driver", "3W", "7i", "PW"):
            spec = club_spec(club)
            lie, loft = np.deg2rad([spec["lie_deg"], spec["loft_deg"]])
            for lefty in (False, True):
                with self.subTest(club=club, lefty=lefty):
                    path = self.root / f"{club}-{lefty}.usdc"
                    make_equipment(path, club, lefty, self.grasp)
                    stage = Usd.Stage.Open(str(path))

                    def points(name):
                        m = UsdGeom.Mesh.Get(stage, "/Equipment/" + name)
                        return np.asarray(m.GetPointsAttr().Get(), dtype=float)

                    up = np.array([0, (1 if lefty else -1) * np.cos(lie), np.sin(lie)])
                    normal = np.array([np.cos(loft), 0, 0]) + np.sin(loft) * up
                    spot = sweet_spot(club, lefty)
                    if club in ("Driver", "3W"):
                        face = points("Head/Face")
                        body = points("Head/Crown")
                    else:
                        body = points("Head/Blade")
                        face = body[:40]
                        self.assertEqual(
                            bool(stage.GetPrimAtPath("/Equipment/Head/Cavity")),
                            club == "7i",
                        )
                    np.testing.assert_allclose((face - spot) @ normal, 0, atol=1e-7)
                    self.assertGreater(np.ptp((face - spot)[:, 1]), 0.055)
                    base = np.array([0, 0, 0.1 - spec["shaft_span_m"]])
                    clearance = (
                        np.min((body - base) @ up) + spec["assumed_socket_height_m"]
                    )
                    self.assertTrue(-0.0001 <= clearance < 0.002)
                    self.assertAlmostEqual(points("Shaft/Butt")[:, 2].max(), 0.100)
                    wrap = points("Shaft/Winding")
                    radius = np.linalg.norm(wrap[:, :2], axis=1)
                    self.assertGreater(radius[-2], radius[1])
                    self.assertLess(radius.max(), 0.0144)

    def test_common_scale_and_no_old_hand_vertices(self):
        from pxr import Usd, UsdGeom, UsdSkel

        colors = set()
        for variant, lefty in (("blue", False), ("coral", True), ("pine", False)):
            path = self.root / f"{variant}.usdc"
            make_character(path, variant, lefty)
            stage = Usd.Stage.Open(str(path))
            skel = UsdSkel.Skeleton.Get(stage, "/Golfer/Skeleton")
            np.testing.assert_allclose(_rest(skel)[1:], _OFFSET[1:])
            colors.add(
                tuple(
                    UsdGeom.Mesh.Get(stage, "/Golfer/Polo")
                    .GetDisplayColorAttr()
                    .Get()[0]
                )
            )
            for prim in stage.Traverse():
                if not prim.IsA(UsdGeom.Mesh):
                    continue
                p = np.asarray(UsdGeom.Mesh(prim).GetPointsAttr().Get())
                self.assertLess(abs(p[:, 0]).max(), 0.803)
                api = UsdSkel.BindingAPI(prim)
                bones = np.asarray(api.GetJointIndicesPrimvar().Get())
                for hand in ("LeftHand", "RightHand"):
                    self.assertNotIn(_NAMES.index(hand), bones)
                if prim.GetName() == "White":
                    cuff = p[abs(p[:, 0]) > 0.75]
                    self.assertTrue(len(cuff) > 0)
                    self.assertTrue((cuff[:, 0] * (-1 if lefty else 1) > 0).all())
        self.assertEqual(len(colors), 3)
