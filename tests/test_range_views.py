"""Cross-check the three nominal stations against the authored USD cameras."""

import json
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision.range_views import ball_label, cameras, export
from vision.swing_stage import BALL_RADIUS, TO_STAGE, ball_position

SHOT = {
    "fps": 240,
    "impact": 324,
    "ball_m": [0.029, BALL_RADIUS, 0.83],
    "velocity_mps": [37.5, 12.5, 1.5],
}


class RangeViewTests(unittest.TestCase):
    def test_fixed_poses_cover_the_ball_from_three_distinct_stations(self):
        views = cameras()
        self.assertEqual(set(views), {"trail", "lead", "behind"})
        self.assertGreater(views["lead"]["eye"][0], 0)
        self.assertLess(views["behind"]["eye"][1], 0)
        self.assertGreater(views["trail"]["eye"][1], 0)
        self.assertAlmostEqual(views["lead"]["matrix"][2][2], -np.sin(np.deg2rad(58)))
        for name, camera in views.items():
            with self.subTest(name=name):
                self.assertEqual(camera["width"] < camera["height"], name == "behind")
                address = ball_label(camera, SHOT, 4)
                self.assertEqual(address, ball_label(camera, SHOT, 324))
                self.assertTrue(address["in_frame"])
                self.assertGreater(address["diameter_px"], 10)
                self.assertLess(address["diameter_px"], 20)
                self.assertNotEqual(address, ball_label(camera, SHOT, 325))
                self.assertEqual(
                    ball_label(camera, SHOT, 484)["in_frame"], name == "behind"
                )

    @unittest.skipUnless(find_spec("pxr"), "Requires OpenUSD")
    def test_portable_layer_matches_both_clocks_and_pixel_convention(self):
        from pxr import Gf, Usd, UsdGeom

        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            scene = root / "Scene"
            (scene / "venue").mkdir(parents=True)
            (scene / "venue/SOURCES.md").write_text("Fixture")
            (root / "shot.json").write_text(json.dumps(SHOT))
            stage = Usd.Stage.CreateNew(str(scene / "daylight.usdc"))
            stage.SetTimeCodesPerSecond(240)
            UsdGeom.Xform.Define(stage, "/World")
            ball = UsdGeom.Sphere.Define(stage, "/World/ShotBall")
            ball.CreateRadiusAttr(BALL_RADIUS)
            transform = ball.AddTranslateOp()
            for key in range(SHOT["impact"], 593):
                xyz = ball_position(SHOT, key, flight_seconds=None) @ TO_STAGE
                transform.Set(Gf.Vec3d(*xyz.tolist()), key)
            stage.GetRootLayer().Save()
            export(root, root / "study")
            new = root / "relocated"
            (root / "study").rename(new)
            stage = Usd.Stage.Open(str(new / "Scene/Views.usda"))
            self.assertFalse(stage.GetCompositionErrors())
            self.assertEqual(stage.GetTimeCodesPerSecond(), 240)
            ball = UsdGeom.Xformable(stage.GetPrimAtPath("/World/ShotBall"))
            labels = json.loads((new / "labels.json").read_text())
            for name, camera in cameras().items():
                obj = UsdGeom.Camera.Get(stage, "/World/" + name.title())
                frustum = obj.GetCamera().frustum
                matrix = frustum.ComputeViewMatrix() * frustum.ComputeProjectionMatrix()
                self.assertEqual(len(labels[name]), 86)
                self.assertEqual(labels[name][40]["key"], SHOT["impact"])
                self.assertEqual(labels[name][61 + 12]["key"], SHOT["impact"])
                for row in labels[name]:
                    if not row["in_frame"]:
                        continue
                    world = ball.ComputeLocalToWorldTransform(row["key"])
                    x, y, _ = matrix.Transform(world.ExtractTranslation())
                    uv = np.array([1 + x, 1 - y]) * [camera["width"], camera["height"]]
                    np.testing.assert_allclose(
                        (uv - 1) / 2, row["center_px"], rtol=0, atol=1e-4
                    )
