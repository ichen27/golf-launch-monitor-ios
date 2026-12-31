"""Check the static normalized range independently of the shot solver."""

import os
import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from vision.trackman_range import build_range


@unittest.skipUnless(find_spec("pxr"), "Requires USD")
class TrackManRangeTests(unittest.TestCase):
    def test_never_edits_source_or_existing_outputs(self):
        with TemporaryDirectory() as tmp:
            scenes = Path(tmp) / "release"
            scenes.mkdir()
            for output in [scenes, scenes / "nested", Path(tmp)]:
                with self.assertRaisesRegex(ValueError, "empty output folder"):
                    build_range(scenes, output)
            self.assertEqual(list(scenes.iterdir()), [])

    @unittest.skipUnless(os.environ.get("COUPLED_SCENES"), "Requires coupled release")
    def test_portable_level_venue_matches_launch_origin(self):
        from pxr import Usd, UsdGeom, UsdShade, UsdUtils

        source = Path(os.environ["COUPLED_SCENES"])
        with TemporaryDirectory() as tmp:
            folder = Path(tmp).resolve()
            origin = build_range(source, folder)
            view = Usd.Stage.Open(str(source / "Range/Views.usda"))
            ball = view.GetPrimAtPath("/World/ShotBall")
            np.testing.assert_allclose(
                origin,
                ball.GetAttribute("xformOp:translate").Get(324),
                rtol=0,
                atol=1e-12,
            )
            stage_path = str(folder / "Venue.usdc")
            layers, maps, missing = UsdUtils.ComputeAllDependencies(stage_path)
            self.assertEqual((len(layers), len(maps), missing), (1, 5, []))
            for asset in maps:
                self.assertTrue(Path(asset).is_relative_to(folder / "venue"))
            self.assertTrue((folder / "venue/SOURCES.md").is_file())
            stage = Usd.Stage.Open(stage_path)
            self.assertEqual(UsdGeom.GetStageMetersPerUnit(stage), 1)
            self.assertEqual(UsdGeom.GetStageUpAxis(stage), UsdGeom.Tokens.z)
            self.assertFalse(stage.GetPrimAtPath("/World/ShotBall"))
            self.assertFalse(any(p.IsA(UsdGeom.Camera) for p in stage.Traverse()))
            base = "/World/Venue/Set"
            for item in (
                "Canopy",
                "Field/Turf0",
                "Field/Turf1",
                "Field/Fringe",
                "Field/Practice",
            ):
                self.assertFalse(stage.GetPrimAtPath(f"{base}/{item}"))
            apron = UsdGeom.Mesh.Get(stage, f"{base}/Field/Apron")
            rear = np.asarray(apron.GetPointsAttr().Get())
            self.assertLess(rear[:, 0].min(), -200)
            self.assertTrue((rear[rear[:, 0] < 0, 2] < 0).all())
            for index in range(2):
                turf = UsdGeom.Mesh.Get(stage, f"{base}/Field/Level{index}")
                mat, _ = UsdShade.MaterialBindingAPI(
                    turf.GetPrim()
                ).ComputeBoundMaterial()
                self.assertEqual(str(mat.GetPath()), f"{base}/Field/Cut{index}")
                points = np.asarray(turf.GetPointsAttr().Get())
                self.assertTrue((points[:, 2] == 0).all())
                self.assertGreater(points[:, 0].max(), 400)
