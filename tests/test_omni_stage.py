"""Check the Dimple/Omniverse coordinate boundary independently of RTX."""

import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from flight import RADIUS
from vision.engine_video import EngineSwing, Sensor, read_events, synthetic_profile
from vision.omni_stage import build_stage, camera_transform, pose_transforms

FIXTURE = Path(__file__).resolve().parents[1] / "examples/engine-video/event.jsonl"


class OmniStageTests(unittest.TestCase):
    def setUp(self):
        cal = synthetic_profile().calibration
        cal.update(up=[0.02, 0.93, -0.367], tee=0.035)
        self.sensor = Sensor(cal)
        self.camera = dict(
            eye=self.sensor.eye.tolist(),
            matrix=self.sensor.matrix.tolist(),
            width=self.sensor.width,
            height=self.sensor.height,
            focal=self.sensor.focal,
        )
        self.swing = EngineSwing(read_events(FIXTURE)[0], 41, cal["tee"])

    def sample(self, t):
        names = ("ball", "spin", "head", "face", "shaft")
        return dict(zip(names, self.swing.pose(t), strict=True))

    def test_no_image_flip_with_nonzero_roll(self):
        camera = camera_transform(self.camera)
        self.assertAlmostEqual(np.linalg.det(camera), 1)
        for t in [-0.004, 0.008]:
            pose = self.sample(t)
            ball, head, shaft = pose_transforms(pose, True)
            for obj in (ball, head, shaft):
                self.assertAlmostEqual(np.linalg.det(obj), 1)
            for obj, label in ((ball, "ball"), (head, "head")):
                x, y, z, _ = obj[3] @ np.linalg.inv(camera)
                projected = np.array([x, -y]) * self.sensor.focal / (-z) + [
                    self.sensor.width / 2 - 0.5,
                    self.sensor.height / 2 - 0.5,
                ]
                np.testing.assert_allclose(
                    projected, self.sensor.project(pose[label])[:2]
                )

    def test_shaft_attaches_at_heel_and_spin_preserves_marking(self):
        pose = self.sample(0.003)
        for wood, offset in ((True, 0.046), (False, 0.041)):
            ball, head, shaft = pose_transforms(pose, wood)
            np.testing.assert_allclose(shaft[3], [-0.011, offset, 0, 1] @ head)
            np.testing.assert_allclose(shaft[2, :3], pose["shaft"] * [1, -1, 1])
            np.testing.assert_allclose(ball[2, :3], pose["spin"][:, 2] * [1, -1, 1])

    def test_invalid_shaft_direction_rejected(self):
        pose = self.sample(0.001)
        pose["shaft"] = pose["face"][:, 0]
        with self.assertRaisesRegex(ValueError, "shaft direction"):
            pose_transforms(pose, True)

    @unittest.skipUnless(find_spec("pxr"), "optional OpenUSD animation check")
    def test_subframe_motion_survives_stage_export(self):
        from pxr import Sdf, Usd, UsdGeom

        stage = Usd.Stage.CreateInMemory()
        stage.SetTimeCodesPerSecond(240)
        update = build_stage(
            stage,
            dict(
                camera=self.camera, club="Driver", length=1.135, tee=0.035, light="day"
            ),
        )
        for frame in (0.0, 0.5, 1.0):
            update(self.sample(frame / 240), time=frame)
        layer = Sdf.Layer.CreateAnonymous()
        layer.ImportFromString(stage.GetRootLayer().ExportToString())
        exported = Usd.Stage.Open(layer)
        self.assertEqual(exported.GetTimeCodesPerSecond(), 240)
        for i, name in enumerate(("Ball", "Head", "Shaft")):
            obj = UsdGeom.Xform.Get(exported, "/World/" + name)
            self.assertEqual(obj.GetTimeSamples(), [0.0, 0.5, 1.0])
            for frame in obj.GetTimeSamples():
                expected = pose_transforms(self.sample(frame / 240), True)[i]
                np.testing.assert_allclose(
                    np.asarray(obj.GetLocalTransformation(frame)), expected, atol=1e-10
                )

    @unittest.skipUnless(find_spec("pxr"), "optional OpenUSD geometry check")
    def test_usd_projection_and_scale_across_updates(self):
        from pxr import Gf, Usd, UsdGeom

        for club in ("Driver", "7i"):
            stage = Usd.Stage.CreateInMemory()
            update = build_stage(
                stage,
                dict(
                    camera=self.camera, club=club, length=1.135, tee=0.035, light="warm"
                ),
            )
            self.assertEqual(UsdGeom.GetStageMetersPerUnit(stage), 1)
            self.assertEqual(UsdGeom.GetStageUpAxis(stage), UsdGeom.Tokens.z)
            cover = UsdGeom.Sphere.Get(stage, "/World/Ball/Cover")
            self.assertEqual(cover.GetRadiusAttr().Get(), RADIUS)
            if club == "Driver":
                crown = UsdGeom.Mesh.Get(stage, "/World/Head/Crown")
                vertices = np.asarray(crown.GetPointsAttr().Get())
                triangles = np.asarray(crown.GetFaceVertexIndicesAttr().Get())[
                    :-40
                ].reshape(-1, 4)
                a, b, c = vertices[triangles[:, :3]].transpose(1, 0, 2)
                normals = np.cross(b - a, c - a)
                self.assertTrue(
                    np.all(np.sum(normals * (a + [0.041, 0, 0]), axis=1) > 0)
                )
            frustum = UsdGeom.Camera.Get(stage, "/World/Camera").GetCamera().frustum
            vp = frustum.ComputeViewMatrix() * frustum.ComputeProjectionMatrix()
            for t in [-0.003, 0.005]:
                sample = self.sample(t)
                update(sample)
                model = cover.ComputeLocalToWorldTransform(Usd.TimeCode.Default())
                ndc = (model * vp).Transform(Gf.Vec3d(0))
                uv = [
                    (ndc[0] + 1) * self.sensor.width / 2 - 0.5,
                    (1 - ndc[1]) * self.sensor.height / 2 - 0.5,
                ]
                np.testing.assert_allclose(
                    uv, self.sensor.project(sample["ball"])[:2], rtol=0, atol=0.001
                )
