"""OpenUSD scene checks run without an NVIDIA device or an Isaac installation."""

import unittest
from importlib.util import find_spec

import numpy as np

from flight import RADIUS
from vision.omni_stage import build_stage


@unittest.skipUnless(find_spec("pxr"), "requires the optional OpenUSD wheel")
class EnvironmentTests(unittest.TestCase):
    @staticmethod
    def scene(environment, ground="mat", club="7i", **options):
        from pxr import Usd

        scene = dict(
            environment=environment,
            ground=ground,
            disturbance="none",
            seed=3097,
            lighting="sun",
            ball="white",
            finish="satin",
        )
        scene.update(options)
        stage = Usd.Stage.CreateInMemory()
        camera = dict(
            width=960,
            height=540,
            eye=[-4, 0, 1],
            matrix=[[0, 1, 0], [0, 0, 1], [1, 0, 0]],
            focal=680,
        )
        update = build_stage(
            stage, dict(camera=camera, club=club, length=0.917, tee=0, scene=scene)
        )
        return stage, update

    def test_range_distractors_are_separate_from_the_moving_ball(self):
        from pxr import UsdGeom

        stage, _ = self.scene(
            "range", lighting="overcast", ball="yellow", finish="black"
        )
        for name in ("Tray", "Divider0", "NetPost0_2", "Target0_1", "Mat"):
            self.assertTrue(stage.GetPrimAtPath("/World/" + name))
        self.assertFalse(stage.GetPrimAtPath("/World/ImpactScreen"))
        for name in ("Spare0_0", "Ball/Cover"):
            self.assertEqual(
                UsdGeom.Sphere.Get(stage, "/World/" + name).GetRadiusAttr().Get(),
                RADIUS,
            )
        color = stage.GetAttributeAtPath(
            "/World/Looks/Cover/Surface.inputs:diffuseColor"
        )
        self.assertLess(color.Get()[2], 0.1)
        blade = stage.GetPrimAtPath("/World/Head/Blade")
        self.assertEqual(
            str(blade.GetRelationship("material:binding").GetTargets()[0]),
            "/World/Looks/Graphite",
        )

    def test_course_scale_and_seeded_variation(self):
        from pxr import UsdGeom

        stage, _ = self.scene("course", "tee-grass")
        pin = UsdGeom.Cylinder.Get(stage, "/World/Flagstick")
        self.assertAlmostEqual(pin.GetHeightAttr().Get(), 2.286)
        self.assertAlmostEqual(pin.GetRadiusAttr().Get() * 2, 0.0127)
        points = np.asarray(
            UsdGeom.Mesh.Get(stage, "/World/Flag").GetPointsAttr().Get()
        )
        np.testing.assert_allclose(np.ptp(points[:, 1]), 0.508, atol=1e-6)
        self.assertAlmostEqual(
            float(points[0, 2] - points[len(points) // 2, 2]), 0.3556, places=5
        )
        self.assertFalse(stage.GetPrimAtPath("/World/Tray"))

        def canopy(stage):
            return np.asarray(stage.GetAttributeAtPath("/World/Canopy0.points").Get())

        repeat, _ = self.scene("course", "tee-grass")
        different, _ = self.scene("course", "tee-grass", seed=625)
        np.testing.assert_array_equal(canopy(stage), canopy(repeat))
        self.assertFalse(np.array_equal(canopy(stage), canopy(different)))

    def test_club_profiles_preserve_the_striking_plane(self):
        from pxr import UsdGeom

        dimensions = []
        for club in ("Driver", "3W", "4i", "9i", "SW"):
            stage, _ = self.scene("simulator", club=club, lighting="cool-led")
            metalwood = club in ("Driver", "3W")
            shape = "Crown" if metalwood else "Blade"
            head = UsdGeom.Mesh.Get(stage, "/World/Head/" + shape)
            points = np.asarray(head.GetPointsAttr().Get())
            self.assertAlmostEqual(points[:, 0].max(), 0, places=7)
            self.assertEqual(
                bool(stage.GetPrimAtPath("/World/Head/Inset")), club.endswith("i")
            )
            self.assertTrue(stage.GetPrimAtPath("/World/Shaft/Trim"))
            dimensions.append(np.ptp(points, axis=0))
        self.assertGreater(dimensions[0][0], dimensions[1][0])
        self.assertGreater(dimensions[2][1], dimensions[3][1])
        self.assertGreater(dimensions[4][2], dimensions[3][2])

    def test_led_and_projection_only_in_simulator(self):
        stage, _ = self.scene("simulator", lighting="warm-led")
        color = stage.GetAttributeAtPath("/World/Panel0.inputs:color").Get()
        self.assertGreater(color[0], color[2])
        self.assertTrue(stage.GetPrimAtPath("/World/ProjectionLane"))
        self.assertFalse(stage.GetPrimAtPath("/World/Sun"))
        self.assertFalse(stage.GetPrimAtPath("/World/Spray"))

    def test_debris_is_time_driven_not_accumulated(self):
        from pxr import UsdGeom

        pose = dict(
            ball=[0, 0, RADIUS],
            head=[-0.021335, 0, 0.02],
            face=np.eye(3),
            spin=np.eye(3),
            shaft=[0, 0, 1],
        )
        for ground, kind in (("sand", "sand-splash"), ("rough", "divot")):
            stage, update = self.scene(
                "course", ground, disturbance=kind, lighting="low-sun"
            )
            spray = UsdGeom.Mesh.Get(stage, "/World/Spray")
            scar = UsdGeom.Mesh.Get(stage, "/World/StrikeMark")
            for tick, t in enumerate([0, 0.021, 0.005, 0.021, 1]):
                update(dict(pose, seconds=t), time=tick)
            self.assertEqual(spray.GetVisibilityAttr().Get(0), "invisible")
            self.assertEqual(spray.GetVisibilityAttr().Get(2), "inherited")
            self.assertEqual(spray.GetVisibilityAttr().Get(4), "invisible")
            self.assertEqual(scar.GetVisibilityAttr().Get(0), "invisible")
            self.assertEqual(scar.GetVisibilityAttr().Get(4), "inherited")
            points = spray.GetPointsAttr()
            np.testing.assert_array_equal(points.Get(1), points.Get(3))
            self.assertGreater(
                np.asarray(points.Get(1))[:, 2].mean(),
                np.asarray(points.Get(2))[:, 2].mean(),
            )
