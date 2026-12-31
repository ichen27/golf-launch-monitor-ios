"""Synchronized venue layers without access to the private rig."""

import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision import omni_swing_capture as capture
from vision import omni_venues as venues
from vision.swing_stage import BALL_RADIUS, TO_STAGE

SHOT = dict(
    fps=240, impact=324, ball_m=[0.02, BALL_RADIUS, 0.79], velocity_mps=[36, 12, 2]
)


class VenueTests(unittest.TestCase):
    def test_clock(self):
        keys = capture.ticks()
        self.assertEqual(len(keys), 74)
        self.assertEqual(keys[40], 324)
        self.assertEqual(keys[-1], 588)
        self.assertEqual(set(capture.VENUES), set(venues.PAINTS))
        self.assertTrue(set(capture.ticks(probe=True)).issubset(keys))

    def test_venue_to_range(self):
        axes = venues.placement(SHOT)
        np.testing.assert_allclose(axes[:3, :3] @ axes[:3, :3].T, np.eye(3))
        self.assertAlmostEqual(np.linalg.det(axes), 1.0)
        np.testing.assert_allclose(
            (np.array([0, 0, BALL_RADIUS, 1]) @ axes)[:3], SHOT["ball_m"] @ TO_STAGE
        )
        np.testing.assert_allclose(np.array([0, 1, 0, 0]) @ axes, [1, 0, 0, 0])

    @unittest.skipUnless(find_spec("pxr"), "Requires OpenUSD")
    def test_read_back_in_live_stage(self):
        from pxr import Usd, UsdGeom, UsdShade

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            (root / "Rig").mkdir()
            rig = Usd.Stage.CreateNew(str(root / "Rig/Actor.usda"))
            rig.SetDefaultPrim(UsdGeom.Xform.Define(rig, "/PlayerIron").GetPrim())
            rig.GetRootLayer().Save()
            venues._motion(root, SHOT)
            for name in capture.VENUES:
                with self.subTest(name=name):
                    (root / name).mkdir()
                    fixture = venues._world(root / name / "Set.usdc")
                    fixture.GetRootLayer().Save()
                    files = venues._compose(root, name, SHOT)
                    self.assertIn("Rig/Actor.usda", files)
                    self.assertIn("Motion.usda", files)
                    s = Usd.Stage.CreateInMemory()
                    calls = []
                    # Exercise stage composition with a tiny fixture. Live paths
                    # require the reviewed release and a venue-specific swing.
                    override = root / name / "Swing.usdc"
                    override.touch()
                    with (
                        patch.object(capture, "preflight"),
                        patch.object(
                            capture, "prepare", return_value=(None, calls.append, 593)
                        ) as prepare,
                    ):
                        _, pose = capture.load_scene(s, root, name)
                        self.assertEqual(prepare.call_args.kwargs["override"], override)
                    self.assertFalse(s.GetPrimAtPath("/World/Actor").IsActive())
                    for view in capture.VIEWS:
                        cam = UsdGeom.Camera.Get(s, "/World/" + view)
                        self.assertTrue(cam)
                        self.assertAlmostEqual(
                            cam.GetHorizontalApertureAttr().Get(), 36
                        )
                    paint = UsdShade.Shader.Get(s, "/World/BallPaint/Surface")
                    np.testing.assert_allclose(
                        paint.GetInput("diffuseColor").Get(), venues.PAINTS[name]
                    )
                    ball = UsdGeom.Sphere.Get(s, "/World/ShotBall")
                    self.assertEqual(ball.GetRadiusAttr().Get(), BALL_RADIUS)
                    for t in [4, 324, 332, 340]:
                        pose(t)
                        self.assertEqual(calls[-1], t)
                        point = ball.ComputeLocalToWorldTransform(
                            0
                        ).ExtractTranslation()
                        np.testing.assert_allclose(
                            point,
                            venues.ball_position(SHOT, t, flight_seconds=None)
                            @ TO_STAGE,
                        )
                        self.assertEqual(
                            ball.ComputeVisibility(0) == "invisible",
                            name in venues.INDOOR and t > 336,
                        )


class MovieTests(unittest.TestCase):
    def test_exclude_wrong_or_partial_capture(self):
        from copy import deepcopy

        from vision.omni_swing_movies import check

        record = dict(
            renderer="PathTracing",
            fps=30,
            rig_id="fixture",
            probe=False,
            scenes=[
                dict(venue=name, ticks=capture.ticks(), views=list(capture.VIEWS))
                for name in capture.VENUES
            ],
        )
        check(record, "fixture")
        short = deepcopy(record)
        short["scenes"][0]["ticks"].pop()
        wrong = deepcopy(record)
        wrong["scenes"][1]["views"][-1] = "Behind"
        for changed in [
            short,
            wrong,
            {**record, "rig_id": "other"},
            {**record, "renderer": "Cycles"},
            {**record, "probe": True},
            {**record, "scenes": record["scenes"][:-1]},
        ]:
            with self.assertRaises(ValueError):
                check(changed, "fixture")

    def test_archive_links_and_sibling_assets(self):
        import json
        import zipfile

        from vision.omni_swing_movies import package

        report = dict(
            rig_id="fixture",
            fps=30,
            probe=False,
            renderer="PathTracing",
            scenes=[
                dict(venue=name, ticks=capture.ticks(), views=list(capture.VIEWS))
                for name in capture.VENUES
            ],
        )
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            stages = folder / "scenes"
            for name in (
                "Rig/Actor.usda",
                "Rig/shot.json",
                "Rig/manifest.json",
                "Range/venue/SOURCES.md",
                "Fairway/SOURCES.md",
                "Home/Views.usda",
            ):
                file = stages / name
                file.parent.mkdir(exist_ok=True, parents=True)
                file.write_text(name)
            (folder / "complete.json").write_text(json.dumps(report))
            (stages / "venues.json").write_text(
                json.dumps(
                    dict(
                        rig_id="fixture",
                        assets={"Home": ["Rig/Actor.usda", "Home/Views.usda"]},
                    )
                )
            )
            for site in (*capture.VENUES, "All"):
                for angle in capture.VIEWS:
                    for ext in ("jpg", "mp4"):
                        (folder / f"{site}-{angle}.{ext}").touch()
            package(folder, stages, folder)
            with zipfile.ZipFile(folder / "Scenes.zip") as z:
                self.assertIn("Rig/Actor.usda", z.namelist())
                self.assertIn("Home/Views.usda", z.namelist())
            with zipfile.ZipFile(folder / "All-videos.zip") as z:
                self.assertNotIn("Scenes.zip", z.read("index.html").decode())
                self.assertEqual(sum(x.endswith(".mp4") for x in z.namelist()), 15)
            self.assertIn("Scenes.zip", (folder / "index.html").read_text())
