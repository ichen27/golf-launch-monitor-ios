"""Exercise the optional clothing geometry without rendering a frame."""

import unittest
from importlib.util import find_spec

import numpy as np

from tests.test_omni_golfer import STYLE, ExampleSwing
from vision.omni_apparel import _details, _tailor, _topology, attach_apparel
from vision.omni_golfer import _surface, attach_golfer, sample_golfer


class ApparelTests(unittest.TestCase):
    def test_motion_stable_panels_and_grip(self):
        expected = None
        for t in (-0.5, 0, 0.4):
            sample = sample_golfer(ExampleSwing(), t, STYLE)
            xyz, _ = _surface(sample, sample["ends"])
            source = np.split(xyz.reshape(-1, 20, 3), np.array(sample["ends"][:-1]) + 1)
            grid, normals, strips, scale = _tailor(xyz)
            np.testing.assert_allclose(np.linalg.norm(normals, axis=2), 1)
            for side in (11, 26):
                for part in (4, 5, 13, 14):
                    np.testing.assert_array_equal(
                        strips[side + part], source[side + part]
                    )
            delta = np.linalg.norm(grid.reshape(-1, 3) - xyz, axis=-1)
            self.assertLess(delta.max(), 0.016)
            self.assertGreater(np.max(abs(strips[2] - source[2])), 0.004)
            panels = _details(strips, scale)
            geometry = np.concatenate([p.reshape(-1, 3) for _, p in panels])
            faces, regions, uv = _topology(panels)
            self.assertEqual(len(uv), len(geometry))
            self.assertTrue(np.isfinite(geometry).all())
            a, b, c, _ = geometry[faces].transpose(1, 0, 2)
            self.assertGreater(
                np.linalg.norm(np.cross(b - a, c - a), axis=1).min(), 1e-9
            )
            if expected is not None:
                np.testing.assert_array_equal(faces, expected[0])
                np.testing.assert_array_equal(regions, expected[1])
                self.assertFalse(np.array_equal(expected[2], geometry))
            expected = faces, regions, geometry

    @unittest.skipUnless(find_spec("pxr"), "optional OpenUSD check")
    def test_animated_material_partition_and_extents(self):
        from pxr import Usd, UsdGeom, UsdShade

        stage = Usd.Stage.CreateInMemory()
        poses = [dict(golfer=sample_golfer(ExampleSwing(), t, STYLE)) for t in (0, 0.4)]
        plan = dict(scene=dict(golfer=STYLE), frames=[poses])
        with self.assertRaises(ValueError):
            attach_apparel(stage, plan)
        golfer = attach_golfer(stage, plan)
        apparel = attach_apparel(stage, plan)
        for tick, pose in enumerate(poses):
            golfer(pose, tick)
            apparel(pose, tick)
        for name in ("Golfer", "Apparel"):
            mesh = UsdGeom.Mesh.Get(stage, "/World/" + name)
            self.assertEqual(mesh.GetPointsAttr().GetTimeSamples(), [0, 1])
            for tick in range(2):
                xyz = np.asarray(mesh.GetPointsAttr().Get(tick))
                np.testing.assert_allclose(
                    mesh.GetExtentAttr().Get(tick), [xyz.min(0), xyz.max(0)]
                )
            subsets = UsdShade.MaterialBindingAPI(mesh).GetMaterialBindSubsets()
            ids = np.concatenate([s.GetIndicesAttr().Get() for s in subsets])
            np.testing.assert_array_equal(
                np.sort(ids), np.arange(len(mesh.GetFaceVertexCountsAttr().Get()))
            )
            for subset in subsets:
                self.assertTrue(
                    UsdShade.MaterialBindingAPI(subset).ComputeBoundMaterial()[0]
                )
        with self.assertRaises(ValueError):
            apparel({"golfer": {"ends": []}})
