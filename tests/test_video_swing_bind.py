"""Numerical binding and skinning checks using only generated USD fixtures."""

import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np
from scipy.spatial.transform import Rotation

from vision.video_swing_bind import bind_clip
from vision.video_swing_rig import _NAMES, _OFFSET, _PARENT, _positions, _usd


def _motion(path):
    root = np.array([[0.1, 0.9, 0.2], [0.2, 1, 0.1]])
    local = np.tile(_OFFSET, (2, 1, 1))
    local[:, 0] = root
    turns = Rotation.from_euler("z", [0, 90], degrees=True)
    world = np.repeat(turns.as_matrix()[:, None], len(_NAMES), axis=1)
    quats = np.zeros((2, len(_NAMES), 4))
    quats[:, :, 3] = 1
    quats[:, 0] = turns.as_quat()
    _usd(path, 29.97, local, quats, _positions(root, world), world)
    return root


def _character(path, source, size=1, arm=1, bad=None):
    from pxr import Gf, Usd, UsdGeom, UsdSkel, Vt

    stage = Usd.Stage.CreateInMemory()
    UsdGeom.SetStageUpAxis(stage, "Y")
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    root = UsdSkel.Root.Define(stage, "/Actor")
    stage.SetDefaultPrim(root.GetPrim())
    skel = UsdSkel.Skeleton.Define(stage, "/Actor/Body")
    clip = Usd.Stage.Open(str(source))
    joints = UsdSkel.Skeleton.Get(clip, "/Swing/Skeleton").GetJointsAttr().Get()
    if bad == "order":
        joints[2], joints[3] = joints[3], joints[2]
    skel.CreateJointsAttr(joints)
    rest = np.tile(np.eye(4), (len(joints), 1, 1))
    rest[:, 3, :3] = _OFFSET * size
    rest[0, 3, 1] = 0.91 * size
    rest[_NAMES.index("LeftHand"), 3, 0] *= arm
    if bad == "axes":
        rest[2, :3, :3] = Rotation.from_euler("x", 0.5).as_matrix()
    if bad == "direction":
        rest[1, 3, 1] *= -1
    bind = rest.copy()
    for i, p in enumerate(_PARENT[1:], 1):
        bind[i] = rest[i] @ bind[p]
    if bad == "bind":
        bind[-1, 3, 1] += 0.05
    skel.CreateRestTransformsAttr(Vt.Matrix4dArray.FromNumpy(rest))
    skel.CreateBindTransformsAttr(Vt.Matrix4dArray.FromNumpy(bind))

    # A point weighted entirely to the hand tests actual deformation.
    hand = _NAMES.index("LeftHand")
    mesh = UsdGeom.Points.Define(stage, "/Actor/Marker")
    mesh.CreatePointsAttr(
        Vt.Vec3fArray.FromNumpy(bind[hand : hand + 1, 3, :3].astype("f"))
    )
    skin = UsdSkel.BindingAPI.Apply(mesh.GetPrim())
    skin.CreateSkeletonRel().SetTargets([skel.GetPath()])
    skin.CreateGeomBindTransformAttr(Gf.Matrix4d(1))
    skin.CreateJointIndicesPrimvar(False, 1).Set([hand])
    skin.CreateJointWeightsPrimvar(False, 1).Set([1.0])
    stage.GetRootLayer().Export(str(path))
    return bind[:, 3, :3] - bind[0, 3, :3]


@unittest.skipUnless(find_spec("pxr"), "requires OpenUSD")
class BindTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)
        self.motion = self.folder / "motion.usdc"
        self.root = _motion(self.motion)

    def test_distinct_proportions_preserve_skin_offsets_and_absolute_hips(self):
        from pxr import Usd, UsdGeom, UsdSkel

        for scale, arm in [(1, 1), (1.18, 0.75)]:
            with self.subTest(scale=scale):
                directory = self.folder / str(scale)
                directory.mkdir()
                model = self.folder / f"model-{scale}.usdc"
                offsets = _character(model, self.motion, scale, arm)
                before = model.read_bytes()
                output = directory / "animated.usdc"
                report = bind_clip(model, self.motion, output)
                self.assertEqual(before, model.read_bytes())
                self.assertAlmostEqual(report["root_scale"], scale)
                stage = Usd.Stage.Open(str(output))
                self.assertEqual(stage.GetDefaultPrim().GetName(), "Actor")
                self.assertEqual(
                    stage.GetRootLayer().subLayerPaths, [f"../{model.name}"]
                )
                self.assertFalse(stage.GetPrimAtPath("/Swing"))
                self.assertAlmostEqual(stage.GetTimeCodesPerSecond(), 29.97)
                self.assertEqual(stage.GetEndTimeCode(), 1)
                cache = UsdSkel.Cache()
                cache.Populate(
                    UsdSkel.Root.Get(stage, "/Actor"), Usd.PrimDefaultPredicate
                )
                q = cache.GetSkelQuery(UsdSkel.Skeleton.Get(stage, "/Actor/Body"))
                marker = UsdGeom.Points.Get(stage, "/Actor/Marker")
                skin = cache.GetSkinningQuery(marker.GetPrim())
                for t in (0, 0.5, 1):
                    rot = Rotation.from_euler("z", 90 * t, degrees=True).as_matrix()
                    hips = scale * ((1 - t) * self.root[0] + t * self.root[1])
                    expected = hips + offsets @ rot.T
                    sample = np.asarray(q.ComputeJointSkelTransforms(t))
                    np.testing.assert_allclose(sample[:, 3, :3], expected, atol=1e-6)
                    points = marker.GetPointsAttr().Get()
                    self.assertTrue(
                        skin.ComputeSkinnedPoints(
                            q.ComputeSkinningTransforms(t), points, t
                        )
                    )
                    np.testing.assert_allclose(
                        points[0], expected[_NAMES.index("LeftHand")], atol=1e-6
                    )

    def test_reject_incompatible_rigs_without_output(self):
        output = self.folder / "animated.usdc"
        for bad in ("order", "axes", "direction", "bind"):
            model = self.folder / (bad + ".usdc")
            _character(model, self.motion, bad=bad)
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                bind_clip(model, self.motion, output)
            self.assertFalse(output.exists())

    def test_never_overwrite_inputs_or_existing_output(self):
        model = self.folder / "actor.usdc"
        _character(model, self.motion)
        for path in (model, self.motion):
            before = path.read_bytes()
            with self.assertRaises(FileExistsError):
                bind_clip(model, self.motion, path)
            self.assertEqual(path.read_bytes(), before)
