"""Outdoor camera set in world metres, independent of any capture or GPU."""

import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision.range_venue import BALL_RADIUS, _grid, _height, install, prepare


class Outfield(unittest.TestCase):
    def test_rolling_grade_and_consistent_face_winding(self):
        p, faces = _grid(np.linspace(1, 100, 160), np.linspace(-20, 20, 50), _height)
        a, b, _, d = p[faces].transpose(1, 0, 2)
        self.assertTrue((np.cross(b - a, d - a)[:, 2] > 0).all())
        self.assertEqual(_height(1.14, 0), -0.17)
        self.assertLess(_height(140, 0), -12)


@unittest.skipUnless(
    find_spec("pxr") and find_spec("cv2"), "requires OpenUSD and OpenCV"
)
class RangeSet(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        from pxr import Usd

        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        cls.folder = Path(tmp.name).resolve()
        cls.home = np.array([0.032, BALL_RADIUS, 0.78])
        cls.eye = np.array([-1.84, 0.9, 0.95])
        prepare(cls.folder)
        cls.stage = Usd.Stage.CreateInMemory()
        cls.light = staticmethod(install(cls.stage, cls.folder, cls.home, cls.eye))

    def test_grounded_insert_and_practice_ball_scale(self):
        from pxr import UsdGeom

        self.assertEqual(UsdGeom.GetStageUpAxis(self.stage), UsdGeom.Tokens.z)
        self.assertEqual(UsdGeom.GetStageMetersPerUnit(self.stage), 1.0)
        pad = UsdGeom.Mesh.Get(self.stage, "/World/Range/Bay/Station2Cover1")
        coords = np.asarray(pad.GetPointsAttr().Get())
        np.testing.assert_allclose(
            coords.mean(0), [self.home[0], -self.home[2], 0], atol=1e-6
        )
        self.assertTrue((coords[:, 2] == 0).all())
        pile = UsdGeom.Mesh.Get(self.stage, "/World/Range/Bay/Pile")
        strands = np.asarray(pile.GetPointsAttr().Get())
        self.assertGreater(np.min(np.abs(strands[:, 1] + self.home[2])), 0.03)
        balls = [
            UsdGeom.Sphere(p) for p in self.stage.Traverse() if p.IsA(UsdGeom.Sphere)
        ]
        self.assertGreater(len(balls), 10)
        for ball in balls:
            self.assertAlmostEqual(ball.GetRadiusAttr().Get() * 2, 0.04267)
            xyz = ball.GetLocalTransformation().ExtractTranslation()
            self.assertGreater(abs(xyz[1] + self.home[2]), 0.45)

    def test_daylight_orientation_and_static_sky(self):
        from pxr import UsdLux

        sun = UsdLux.DistantLight.Get(self.stage, "/World/Range/Sun")
        sky = UsdLux.DomeLight.Get(self.stage, "/World/Range/Sky")
        fixed = sky.GetLocalTransformation()
        for az, alt, power, ambient, kelvin in [
            (0, 30, 650, 530, 4000),
            (270, 60, 1200, 650, 6150),
        ]:
            self.light(az, alt, power, ambient, kelvin)
            direction = np.asarray(sun.GetLocalTransformation())[2, :3]
            a, b = np.radians([az, alt])
            np.testing.assert_allclose(
                direction,
                [np.cos(a) * np.cos(b), np.sin(a) * np.cos(b), np.sin(b)],
                atol=2e-6,
            )
            self.assertEqual(sun.GetIntensityAttr().Get(), power)
            self.assertEqual(sun.GetColorTemperatureAttr().Get(), kelvin)
            self.assertEqual(sky.GetIntensityAttr().Get(), ambient)
            self.assertEqual(sky.GetLocalTransformation(), fixed)
        self.light(40, 60, 0, 1150, 7000)
        self.assertEqual(sun.GetIntensityAttr().Get(), 0)
        with self.assertRaises(ValueError):
            self.light(0, -5, 500, 500, 4500)

    def test_assets_and_single_install(self):
        import cv2
        from pxr import Usd, UsdUtils

        path = self.folder / "camera.usdc"
        self.stage.Export(str(path))
        _, files, missing = UsdUtils.ComputeAllDependencies(str(path))
        self.assertFalse(missing)
        self.assertEqual(len(files), 5)
        self.assertTrue(all(Path(f).is_relative_to(self.folder) for f in files))
        env = cv2.imread(str(self.folder / "venue/range.hdr"), cv2.IMREAD_UNCHANGED)
        self.assertLessEqual(env.max(), 4.01)
        with self.assertRaises(ValueError):
            install(self.stage, self.folder, self.home, self.eye)
        with self.assertRaises(ValueError):
            install(Usd.Stage.CreateInMemory(), self.folder, [0, 0, 0.79], self.eye)
