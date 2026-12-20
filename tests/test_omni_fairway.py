"""Coverage for the terrain at the strike and in a relocated OpenUSD stage."""

import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision import omni_fairway as course
from vision import omni_venue, range_views
from vision.swing_stage import BALL_RADIUS


class FairwayTests(unittest.TestCase):
    def test_level_lie_and_nearby_natural_grass(self):
        x, y = np.meshgrid(np.linspace(-1.5, 1.5, 61), np.linspace(-1.0, 1.0, 41))
        np.testing.assert_allclose(course._height(x, y), 0.0)
        self.assertTrue((course._sand(x, y) > 0).all())
        blades = course._blades()
        setback = np.linalg.norm(blades[:, :, :2], axis=2)
        self.assertGreater(setback.min(), BALL_RADIUS)
        self.assertLess(setback.min(), BALL_RADIUS + 0.01)
        heights = blades[:, 2, 2] - blades[:, 0, 2]
        self.assertTrue(((heights > 0) & (heights < 0.012)).all())

    def test_flag_above_terrain_from_behind(self):
        y, x, z = range_views.cameras()["behind"]["eye"]
        target = (*course.PIN, course._height(*course.PIN))
        path = np.linspace([x, y, z], target, 501, endpoint=False)
        self.assertTrue((path[:, 2] > course._height(*path[:, :2].T)).all())
        for x, y, _, _ in course.BUNKERS:
            self.assertLess(course._sand(x, y), 0)
        self.assertGreater(course._sand(*course.PIN), 0)

    @unittest.skipUnless(find_spec("pxr"), "Requires OpenUSD")
    def test_venue_can_move_and_compose_without_golfer_or_cameras(self):
        from pxr import Usd, UsdGeom, UsdShade, UsdUtils

        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "fairway").mkdir()
            for file in (
                root / "park.hdr",
                root / "fairway" / omni_venue.GRASS,
                root / "fairway" / omni_venue.NORMAL,
            ):
                file.write_bytes(b"USD path fixture")
            scene = course.export(root, root / "First")
            moved = scene.parent.rename(root / "Second") / scene.name
            _, assets, missing = UsdUtils.ComputeAllDependencies(str(moved))
            self.assertEqual(len(assets), 5)
            self.assertFalse(missing)
            self.assertTrue(
                all(
                    Path(f).resolve().is_relative_to(moved.parent.resolve())
                    for f in assets
                )
            )
            stage = Usd.Stage.CreateInMemory()
            venue = stage.DefinePrim("/World/Environment", "Xform")
            venue.GetReferences().AddReference(str(moved))
            self.assertFalse(stage.GetCompositionErrors())
            self.assertTrue(stage.GetPrimAtPath("/World/Environment/Terrain/Bunkers"))
            pole = UsdGeom.Cylinder.Get(stage, "/World/Environment/Flagstick")
            self.assertAlmostEqual(pole.GetHeightAttr().Get(), 2.286)
            self.assertAlmostEqual(pole.GetRadiusAttr().Get() * 2, 0.0127)
            for prim in stage.Traverse():
                self.assertFalse(prim.IsA(UsdGeom.Camera))
                self.assertNotIn(
                    prim.GetName(), ("Golfer", "Ball", "Tee", "Equipment", "Mat")
                )
                if prim.IsA(UsdGeom.Mesh):
                    self.assertTrue(
                        UsdShade.MaterialBindingAPI(prim).ComputeBoundMaterial()[0]
                    )
