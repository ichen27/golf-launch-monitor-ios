"""Grip registration, radial clearance and replacement mesh checks, CPU only."""

import unittest
from importlib.util import find_spec

import numpy as np

from tests.test_omni_golfer import STYLE, ExampleSwing
from vision.omni_apparel import attach_apparel
from vision.omni_golfer import attach_golfer, sample_golfer
from vision.omni_hands import _frame, _hold, attach_hands, wrist_targets
from vision.omni_tailor import attach_tailor


def pose_at(t):
    rig = ExampleSwing()
    shaft = rig.motion(t)[9:12]
    socket = rig.motion(t)[:3] - 0.9 * shaft
    return dict(
        face=np.eye(3).tolist(),
        shaft=shaft.tolist(),
        socket=socket.tolist(),
        golfer=sample_golfer(rig, t, STYLE),
    )


class HandsTests(unittest.TestCase):
    def test_fingers_encircle_grip_with_thin_clearance(self):
        hold = _hold()
        for side, material, sign in (("Lead", "Glove", 1), ("Trail", "Skin", -1)):
            for digit in ("Little", "Ring", "Middle", "Index", "Thumb"):
                name = side + digit
                mat, xyz = hold[name]
                self.assertEqual(mat, material)
                if name != "TrailLittle":
                    self.assertGreater(sign * xyz[:, :, 2].mean(), 0)
                # Probe both diagonal directions as well as vertices of the quads.
                for shift in (-1, 0, 1):
                    other = np.roll(xyz[1:], shift, axis=1)
                    samples = np.stack(
                        [(1 - u) * xyz[:-1] + u * other for u in np.linspace(0, 1, 5)]
                    )
                    r = np.linalg.norm(samples[..., :2], axis=-1).min()
                    self.assertGreater(r, 14.29, name)
                    if digit != "Thumb" and name != "TrailLittle":
                        self.assertLess(r, 14.70, name)
                        self.assertLess(xyz[:, :, 0].min(), -12)
                        self.assertGreater(xyz[:, :, 0].max(), 12)
        # Lower pinky wraps above the gloved index on the outside.
        tip = hold["TrailLittle"][1][-1].mean(0)
        self.assertGreater(tip[2], 0)
        self.assertGreater(np.linalg.norm(tip[:2]), 36)
        self.assertLess(hold["LeadThumb"][1][:, :, 2].min(), -20)

    def test_frame_and_scan_wrist_targets(self):
        pose = pose_at(0)
        center, axes = _frame(pose, 1.0)
        np.testing.assert_allclose(axes @ axes.T, np.eye(3), atol=1e-8)
        self.assertAlmostEqual(np.linalg.det(axes), 1)
        wrists = wrist_targets(pose, 1)
        local = (wrists * [1, -1, 1] - center) @ axes.T
        self.assertGreater(local[0, 0], 0)
        self.assertLess(local[1, 0], 0)
        np.testing.assert_allclose(local[:, 2], [0.064, -0.019])
        with self.assertRaises(ValueError):
            wrist_targets(dict(pose, shaft=[1, 0, 0]), 1)

    @unittest.skipUnless(find_spec("pxr"), "optional OpenUSD check")
    def test_standalone_and_replaced_procedural_hands(self):
        from pxr import Usd, UsdGeom, UsdShade

        for procedural in (False, True):
            stage = Usd.Stage.CreateInMemory()
            plan = dict(length=1.0, scene=dict(golfer=STYLE), frames=[[pose_at(0)]])
            steps = []
            if procedural:
                steps = [
                    attach_golfer(stage, plan),
                    attach_tailor(stage, plan),
                    attach_apparel(stage, plan),
                ]
            steps.append(attach_hands(stage, plan))
            for i, t in enumerate((0, 0.1)):
                pose = pose_at(t)
                if not procedural:
                    del pose["golfer"]
                for fn in steps:
                    fn(pose, i)
                matrix = np.asarray(
                    UsdGeom.Xform.Get(stage, "/World/Hands").GetLocalTransformation(i)
                )
                center, axes = _frame(pose, 1.0)
                np.testing.assert_allclose(matrix[3, :3], center)
                np.testing.assert_allclose(matrix[:3, :3], axes)
            names = ["Hands/Hold", "Hands/Cuffs"]
            if procedural:
                names.extend(["Golfer", "Apparel"])
                body = UsdGeom.Mesh.Get(stage, "/World/Golfer")
                ends = pose["golfer"]["ends"]
                strips = np.searchsorted(
                    ends, np.asarray(body.GetFaceVertexIndicesAttr().Get()) // 20
                )
                self.assertFalse(np.isin(strips, [24, 25, 39, 40]).any())
            for name in names:
                mesh = UsdGeom.Mesh.Get(stage, "/World/" + name)
                self.assertTrue(
                    np.isfinite(np.asarray(mesh.GetPointsAttr().Get(1))).all()
                )
                subsets = UsdShade.MaterialBindingAPI(mesh).GetMaterialBindSubsets()
                indices = np.concatenate(
                    [sub.GetIndicesAttr().Get() for sub in subsets]
                )
                np.testing.assert_array_equal(
                    np.sort(indices),
                    np.arange(len(mesh.GetFaceVertexCountsAttr().Get())),
                )
