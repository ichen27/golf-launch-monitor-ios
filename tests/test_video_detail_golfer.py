"""Rig, wardrobe, source integrity and sample pose checks without downloads."""

import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision.video_club_assets import _stage, wrist_offsets
from vision.video_detail_golfer import (
    LOOKS,
    address,
    check_sources,
    clothes,
    obj,
    rest,
    straighten,
)
from vision.video_swing_bind import _joints


class FitTests(unittest.TestCase):
    def test_bone_length_independent_of_girth(self):
        a = np.array([0.0, 0.2, 0.0])
        b = a + [1, 0, 0]
        ref = np.array([1.0, 0.0, 2.0])
        for direction in ([2, 0, 0], [-2, 0, 0], [0, 0, 2]):
            end = ref + direction
            points = np.array([a, b, a + [0.5, 0.0, 1.0]])
            mapped = straighten(points, a, b, ref, end, 0.1)
            np.testing.assert_allclose(mapped[:2], [ref, end], atol=1e-9)
            radial = mapped[2] - 0.5 * (ref + end)
            self.assertAlmostEqual(np.linalg.norm(radial), 0.1)
            self.assertAlmostEqual(radial @ direction, 0)
        with self.assertRaisesRegex(ValueError, "distinct"):
            straighten(points, a, a, ref, end, 0.1)

    def test_model_helpers_do_not_leak_into_faces(self):
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "base.obj"
            src.write_text(
                "v 0 0 0\nv 0 1 0\nv 1 0 0\nvt .2 .1\nvt .8 .5\n"
                "g body\nf 1/2 2/1 3/1\ng joint-elbow\nf 1/1 3/1 2/1\n"
            )
            _, faces, uv, guides = obj(src)
        np.testing.assert_array_equal(faces, [[0, 1, 2]])
        np.testing.assert_allclose(uv[0], [[0.8, 0.5], [0.2, 0.1], [0.2, 0.1]])
        self.assertEqual(guides["elbow"], [0, 2, 1])

    def test_invalid_sources_rejected_before_loading_models(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            pack = root / "pack.zip"
            pack.write_bytes(b"unreviewed")
            with self.assertRaisesRegex(ValueError, "asset pack"):
                check_sources(root, pack)
            for key in LOOKS:
                (root / f"{key}.png").write_bytes(b"altered")
            with self.assertRaisesRegex(ValueError, "skin texture"):
                check_sources(root, root)

    def test_ready_pose_reaches_grip_with_both_feet_planted(self):
        for lefty in (True, False):
            body, world, center, axes = address(np.array([[0, 0, -0.835]]), lefty)
            np.testing.assert_allclose(np.linalg.det(world), 1.0, atol=1e-7)
            np.testing.assert_allclose(body[0, [15, 19], 1], 0.07, atol=1e-7)
            np.testing.assert_allclose(
                body[0, [8, 12]], center + wrist_offsets(lefty) @ axes[0].T, atol=1e-7
            )


@unittest.skipUnless(find_spec("pxr"), "requires OpenUSD")
class WardrobeTests(unittest.TestCase):
    def test_all_cuffs_and_garments_bind_to_the_motion_rig(self):
        from pxr import UsdGeom, UsdSkel

        for variant in LOOKS:
            for lefty in (True, False):
                with self.subTest(variant=variant, lefty=lefty):
                    stage = _stage(lambda s: UsdSkel.Root.Define(s, "/Golfer"))
                    skeleton = rest(stage)
                    self.assertEqual(list(skeleton.GetJointsAttr().Get()), _joints())
                    clothes(stage, variant, lefty)
                    for prim in stage.Traverse():
                        if not prim.IsA(UsdGeom.Mesh):
                            continue
                        mesh = UsdGeom.Mesh(prim)
                        bind = UsdSkel.BindingAPI(prim)
                        idx = np.array(bind.GetJointIndicesPrimvar().Get()).reshape(
                            -1, 2
                        )
                        weights = np.array(bind.GetJointWeightsPrimvar().Get()).reshape(
                            -1, 2
                        )
                        self.assertEqual(len(idx), len(mesh.GetPointsAttr().Get()))
                        self.assertEqual(idx.shape, weights.shape)
                        self.assertTrue(((idx >= 0) & (idx < len(_joints()))).all())
                        self.assertTrue((weights[:, 0] >= weights[:, 1]).all())
                        np.testing.assert_allclose(weights.sum(1), 1)
                        normals = np.asarray(mesh.GetNormalsAttr().Get())
                        np.testing.assert_allclose(
                            np.linalg.norm(normals, axis=1), 1, atol=1e-6
                        )
                    cuff = stage.GetPrimAtPath("/Golfer/White")
                    indices = UsdSkel.BindingAPI(cuff).GetJointIndicesPrimvar().Get()
                    self.assertEqual(set(indices), {11 if lefty else 7})
