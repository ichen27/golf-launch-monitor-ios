"""Verify that overview guides leave the source physics and clocks intact."""

import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from vision.trackman_compare import build_comparison


@unittest.skipUnless(find_spec("pxr"), "Requires USD")
class TrackManComparisonTests(unittest.TestCase):
    def test_references_clocks_guides_and_framing(self):
        from pxr import Usd, UsdGeom, UsdShade, UsdUtils

        from vision.trackman_stage import write_stage

        origin = np.array([0.25, -1, 0.021335])
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            venue = Usd.Stage.CreateNew(str(root / "Venue.usdc"))
            venue.GetRootLayer().Save()
            path = root / "Compare/0001.usdc"
            path.parent.mkdir()
            modes = ["Matched", "Launch", "Club"]
            tracks = {}
            for i, name in enumerate(modes):
                source = root / name / path.name
                source.parent.mkdir()
                ticks = np.array([0, 240, 500.5 + i * 100])
                points = origin + [[0, 0, 0], [60, 12 * i, 25], [102 + i, 5 * i, 0]]
                write_stage(source, name, ticks, points)
                tracks[name] = (ticks, points, source.read_bytes())
            build_comparison(path, modes, origin, {"forward": 120, "right": 6})
            self.assertFalse(UsdUtils.ComputeAllDependencies(str(path))[-1])
            stage = Usd.Stage.Open(str(path))
            self.assertEqual(stage.GetTimeCodesPerSecond(), 240)
            self.assertEqual(stage.GetEndTimeCode(), 700.5)
            self.assertEqual(UsdGeom.GetStageMetersPerUnit(stage), 1)
            self.assertEqual(UsdGeom.GetStageUpAxis(stage), UsdGeom.Tokens.z)
            visible = []
            for name, (ticks, points, data) in tracks.items():
                self.assertEqual(data, (root / name / path.name).read_bytes())
                prim = stage.GetPrimAtPath("/World/" + name)
                attr = prim.GetAttribute("xformOp:translate")
                self.assertFalse(
                    stage.GetRootLayer().ListTimeSamplesForPath(attr.GetPath())
                )
                np.testing.assert_array_equal(attr.GetTimeSamples(), ticks)
                np.testing.assert_array_equal([attr.Get(t) for t in ticks], points)
                np.testing.assert_array_equal(attr.Get(700.5), points[-1])
                self.assertGreater(prim.GetAttribute("radius").Get(), 0.021335)
                visible.extend(points)
            for name, location in {
                "Landing": [102, 0, 0],
                "Total": [120, -6, 0],
            }.items():
                ring = UsdGeom.BasisCurves.Get(stage, "/World/" + name)
                points = np.array(ring.GetPointsAttr().Get(), dtype=float)
                np.testing.assert_allclose(
                    points[:-1].mean(axis=0), origin + location, atol=1e-6
                )
                visible.extend(points)
            for prim in stage.Traverse():
                if prim.IsA(UsdGeom.Gprim):
                    mat, _ = UsdShade.MaterialBindingAPI(prim).ComputeBoundMaterial()
                    self.assertTrue(mat.ComputeSurfaceSource()[0])
            camera = UsdGeom.Camera.Get(stage, "/World/Overview").GetCamera(0)
            frustum = camera.frustum
            vp = frustum.ComputeViewMatrix() * frustum.ComputeProjectionMatrix()
            clip = np.column_stack([visible, np.ones(len(visible))]) @ np.asarray(vp)
            self.assertTrue(np.all(np.abs(clip[:, :3]) < clip[:, 3:]))
            alternative = root / "Two/0001.usdc"
            alternative.parent.mkdir()
            build_comparison(alternative, modes[:2], origin, None)
            two = Usd.Stage.Open(str(alternative))
            self.assertFalse(two.GetPrimAtPath("/World/Total"))
            self.assertFalse(two.GetPrimAtPath("/World/Club"))
            self.assertEqual(two.GetEndTimeCode(), 600.5)
