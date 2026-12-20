"""Check shoe grounding and arm, hand and clothing attachments in motion."""

import unittest
from importlib.util import find_spec

import numpy as np

from tests.test_omni_golfer import STYLE, ExampleSwing
from vision.omni_apparel import _tailor, attach_apparel
from vision.omni_golfer import _surface, attach_golfer, sample_golfer
from vision.omni_tailor import _reshape, attach_tailor


def _parts(xyz, ends):
    return np.split(xyz.reshape(-1, 20, 3), np.array(ends[:-1]) + 1)


class TailorTests(unittest.TestCase):
    def test_ankle_joins_heel_lift_ground_and_wrist_centers(self):
        for t in (-0.17, 0, 0.22, 0.46):
            sample = sample_golfer(ExampleSwing(), t, STYLE)
            ends = sample["ends"]
            base, _ = _surface(sample, ends)
            before = _parts(base, ends)
            result = _reshape(base, ends)
            grid, normals, parts, _ = _tailor(result)
            self.assertEqual(grid.size, base.size)
            np.testing.assert_allclose(np.linalg.norm(normals, axis=2), 1)
            self.assertGreaterEqual(grid[..., 2].min(), -1e-7)
            for side in (11, 26):
                sole, upper, heel = parts[side + 4 : side + 7]
                self.assertAlmostEqual(sole[..., 2].min(), 0, places=6)
                self.assertGreater(upper[..., 2].min(), 0)
                self.assertGreater(heel[..., 2].min(), 0)
                np.testing.assert_allclose(
                    parts[side + 3][-1].mean(0), heel[6].mean(0), atol=1e-6
                )
                np.testing.assert_allclose(
                    parts[side + 13].mean((0, 1)),
                    before[side + 13].mean((0, 1)),
                    atol=1e-6,
                )
                if t == 0:
                    # A planted outsole has a broad contact patch.
                    self.assertGreater(np.sum(sole[..., 2] < 0.0015), 30)
                if side == 26 and t > 0.4:
                    # The heel rises during the pivot while the toe stays down.
                    self.assertGreater(sole[5, 15, 2] - sole[5, 5, 2], 0.155)

    def test_keeps_input_immutable_and_rejects_incompatible_shapes(self):
        sample = sample_golfer(ExampleSwing(), 0, STYLE)
        ends = sample["ends"]
        xyz, _ = _surface(sample, ends)
        old = xyz.copy()
        _reshape(xyz, ends)
        np.testing.assert_array_equal(xyz, old)
        with self.assertRaises(ValueError):
            _reshape(xyz, ends[:-1])
        with self.assertRaises(ValueError):
            _reshape(np.zeros_like(xyz), ends)

    @unittest.skipUnless(find_spec("pxr"), "optional OpenUSD check")
    def test_keyframes_keep_materials_and_topology(self):
        from pxr import Usd, UsdGeom

        stage = Usd.Stage.CreateInMemory()
        poses = [
            dict(golfer=sample_golfer(ExampleSwing(), t, STYLE)) for t in (0, 0.43)
        ]
        plan = dict(scene=dict(golfer=STYLE), frames=[poses])
        with self.assertRaises(ValueError):
            attach_tailor(stage, plan)
        golfer = attach_golfer(stage, plan)
        tailor = attach_tailor(stage, plan)
        apparel = attach_apparel(stage, plan)
        mesh = UsdGeom.Mesh.Get(stage, "/World/Golfer")
        topology = mesh.GetFaceVertexIndicesAttr().Get()
        for tick, pose in enumerate(poses):
            golfer(pose, tick)
            tailor(pose, tick)
            apparel(pose, tick)
            xyz = np.asarray(mesh.GetPointsAttr().Get(tick))
            self.assertEqual(topology, mesh.GetFaceVertexIndicesAttr().Get())
            np.testing.assert_allclose(
                mesh.GetExtentAttr().Get(tick), [xyz.min(0), xyz.max(0)]
            )
            np.testing.assert_allclose(
                np.linalg.norm(np.asarray(mesh.GetNormalsAttr().Get(tick)), axis=1),
                1,
                atol=1e-5,
            )
        self.assertEqual(mesh.GetPointsAttr().GetTimeSamples(), [0, 1])
        with self.assertRaises(ValueError):
            tailor({"golfer": {"ends": []}})
