"""Geometry invariants for the four synthetic outdoor stations."""

import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision import matched_venue as scene


class StationTests(unittest.TestCase):
    def test_each_lane_contains_a_ball_clear_of_edges_seams_and_tee(self):
        self.assertEqual(set(scene.PADS), set(scene.LIGHTS))
        self.assertEqual(set(scene.TEES), set(scene.LIGHTS))
        self.assertEqual(set(scene.BALL_COLORS), set(scene.LIGHTS))
        self.assertEqual(len(set(scene.BALL_COLORS.values())), 2)
        for name, (x0, x1, y0, y1, seams) in scene.PADS.items():
            tx, ty, height = scene.TEES[name]
            with self.subTest(name=name):
                self.assertLess(min(x1, y1), 2)
                self.assertGreater(min(-x0, x1, -y0, y1), 0.2)
                self.assertTrue(x0 < tx < x1 and y0 < ty < y1)
                self.assertGreater(height, 0.025)
                self.assertGreater(np.hypot(tx, ty), 0.12)
                self.assertTrue(all(abs(y) > 0.035 for y in seams))
                self.assertTrue(np.all(np.diff([y0, *seams, y1]) > 0.05))


@unittest.skipUnless(find_spec("pxr"), "requires OpenUSD")
class SceneTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)
        maps = self.folder / "venue"
        # Path resolution and USD authoring only. These are not rendered textures.
        for d in ("fairway", "carpet"):
            (maps / d).mkdir(parents=True)
            for name in (scene.venue._COLOR, scene.venue._NORMAL):
                (maps / d / name).touch()
        for hdr in (
            scene.venue._DOME,
            "sunset_fairway_2k.hdr",
            "lythwood_field_2k.hdr",
            "park.hdr",
        ):
            (maps / hdr).touch()
        self.ball = [0.032, scene.venue.BALL_RADIUS, 0.77]
        self.eye = [-2.34, 0.93, 1.32]

    def test_matching_equipment_ground_and_daylight(self):
        from pxr import Usd, UsdGeom, UsdLux

        for style, params in scene.LIGHTS.items():
            with self.subTest(style=style):
                stage = Usd.Stage.CreateInMemory()
                change = scene.install(stage, self.folder, self.ball, self.eye, style)
                self.assertEqual(UsdGeom.GetStageUpAxis(stage), UsdGeom.Tokens.z)
                self.assertEqual(UsdGeom.GetStageMetersPerUnit(stage), 1)

                def exists(path):
                    return bool(stage.GetPrimAtPath("/World/Range/" + path))

                self.assertEqual(
                    exists("Divider/Screen"), style in ("daylight", "dusk")
                )
                self.assertEqual(
                    exists("Structure/Tray"), style in ("overcast", "dusk")
                )
                self.assertEqual(exists("Basket/Ball0"), style in ("olive", "dusk"))
                self.assertEqual(exists("Apron/DampPatch"), style == "overcast")
                self.assertEqual(exists("Canopy"), style == "daylight")
                tee = UsdGeom.Cylinder.Get(stage, "/World/Range/Structure/Tee")
                matrix = tee.ComputeLocalToWorldTransform(0)
                tx, ty, h = scene.TEES[style]
                np.testing.assert_allclose(
                    matrix.ExtractTranslation(),
                    [self.ball[0] + tx, -self.ball[2] + ty, h / 2],
                )
                path = "/World/Range/Station/Panel"
                panels = [
                    p for p in stage.Traverse() if str(p.GetPath()).startswith(path)
                ]
                self.assertEqual(len(panels), len(scene.PADS[style][-1]) + 1)
                for prim in panels:
                    self.assertTrue(
                        (
                            np.asarray(UsdGeom.Mesh(prim).GetPointsAttr().Get())[:, 2]
                            == 0
                        ).all()
                    )
                sunlight = UsdLux.DistantLight.Get(stage, "/World/Range/Sun")
                dome = UsdLux.DomeLight.Get(stage, "/World/Range/Sky")
                self.assertEqual(sunlight.GetIntensityAttr().Get(), params[2])
                self.assertEqual(dome.GetIntensityAttr().Get(), params[3])
                self.assertEqual(
                    "sunset" in dome.GetTextureFileAttr().Get().path, style == "dusk"
                )
                change(270, 40, 48, 910, 6100)
                self.assertEqual(dome.GetIntensityAttr().Get(), 910)
                with self.assertRaises(ValueError):
                    scene.install(stage, self.folder, self.ball, self.eye, style)

    def test_missing_assets_and_malformed_input(self):
        from pxr import Usd

        s = Usd.Stage.CreateInMemory()
        with self.assertRaises(ValueError):
            scene.install(s, self.folder, self.ball, self.eye, "unknown")
        with self.assertRaises(ValueError):
            scene.install(s, self.folder, self.ball, [0, 0, 1.3], "olive")
        (self.folder / "venue" / "sunset_fairway_2k.hdr").unlink()
        with self.assertRaises(FileNotFoundError):
            scene.install(s, self.folder, self.ball, self.eye, "dusk")
        self.assertFalse(s.GetPrimAtPath("/World/Range"))
