"""Checks for portable static indoor sets and their shared surface origin."""

import json
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision import omni_interiors as interior
from vision.shared_bay import COURSE


class InteriorTests(unittest.TestCase):
    def test_only_set_objects(self):
        for name, kind, hidden, groups in (
            ("Blade", "MESH", False, ["Player and cameras"]),
            ("Skeleton", "ARMATURE", False, []),
            ("Bay ball", "MESH", False, []),
            ("Home ball", "MESH", False, []),
            ("View Lead", "CAMERA", False, []),
            ("Bottle", "MESH", True, []),
        ):
            with self.subTest(name=name):
                self.assertFalse(interior.include_object(name, kind, hidden, groups))
        self.assertTrue(interior.include_object("Spare white ball", "MESH", False, []))
        self.assertTrue(interior.include_object("Screen bounce", "LIGHT", False, []))

    def test_world_uv_on_floor_and_wall(self):
        points = np.array([[0.0, 0, 0], [1.15, 0, 0], [0, 1.15, 0], [0, 0, 1.15]])
        indices = np.array([0, 1, 2, 0, 2, 3])
        uv = interior.surface_uv(
            points, indices, np.array([3, 3]), "Olive hitting carpet"
        )
        np.testing.assert_allclose(uv, [[0, 0], [1, 0], [0, 1]] * 2)

    @unittest.skipUnless(find_spec("pxr"), "Requires OpenUSD")
    def test_relocated_screen_and_panel(self):
        from pxr import Usd, UsdGeom, UsdUtils

        temp = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        panel = np.eye(4)
        panel[:3, 3] = [0, -1, 2]
        scene = dict(
            lights=[
                dict(
                    name="Camera fill",
                    color=[1.0, 0.98, 0.96],
                    transform=panel.tolist(),
                )
            ],
            materials={
                interior.SCREEN: dict(color=[0.04] * 3, roughness=0.96, metal=0)
            },
            objects=[dict(name="Screen", material=interior.SCREEN, file="screen.npz")],
        )
        (temp / "Bay.json").write_text(json.dumps(scene))
        (temp / "screen.png").write_bytes(COURSE.read_bytes())
        np.savez(
            temp / "screen.npz",
            points=[[0, 3, 0], [1, 3, 0], [0, 3, 1]],
            counts=np.array([3], "i"),
            indices=np.arange(3, dtype="i"),
            normals=[[0, -1, 0]] * 3,
            uv=[[0, 0], [1, 0], [0, 1]],
        )
        interior.author(temp, temp, "Bay", panel_gain=2, projector=1.2)
        fresh = temp / "relocated"
        (temp / "Bay").rename(fresh)
        path = str(fresh / "Set.usdc")
        stage = Usd.Stage.Open(path)
        self.assertEqual(UsdGeom.GetStageMetersPerUnit(stage), 1.0)
        self.assertEqual(UsdGeom.GetStageUpAxis(stage), "Z")
        self.assertEqual(stage.GetDefaultPrim().GetPath(), "/Set")
        lamp = stage.GetPrimAtPath("/Set/Lights/Camera_fill")
        np.testing.assert_allclose(
            UsdGeom.Xformable(lamp).ComputeLocalToWorldTransform(0), panel.T
        )
        self.assertEqual(
            lamp.GetAttribute("inputs:intensity").Get(),
            2 * interior.PANELS["Camera fill"][2],
        )
        tex = stage.GetPrimAtPath("/Set/Looks/Woven_impact_screen/Color")
        np.testing.assert_allclose(
            tex.GetAttribute("inputs:scale").Get(), [1.2] * 3 + [1.0]
        )
        _, files, missing = UsdUtils.ComputeAllDependencies(path)
        self.assertFalse(missing)
        self.assertEqual(files, [str(fresh / "maps/screen.png")])
