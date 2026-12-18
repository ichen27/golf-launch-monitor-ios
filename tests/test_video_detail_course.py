"""Tests with anonymous geometry. No recorded motion or external textures needed."""

import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision.video_club_render import samples
from vision.video_detail_course import (
    BALL_RADIUS,
    TO_STAGE,
    contours,
    course_view,
    flight,
    frame_grip,
    install_course,
    lens,
)


def view():
    return dict(
        right=[1.0, 0.0, 0.0],
        up=[0.0, 1.0, 0.0],
        toward=[0.0, 0.0, 1.0],
        center=[332.0, 496.0],
        crop_center=[320, 320],
        scale=200,
        side_px=640,
        distance_m=10,
        top=14,
        impact=20,
    )


class Composition(unittest.TestCase):
    def test_reprojects_fitted_plane_and_perspective(self):
        v = view()
        transform, focal = lens(v)
        self.assertAlmostEqual(focal, 112.5)

        def raster(xyz):
            loc = (np.array(xyz) @ TO_STAGE - transform[3, :3]) @ transform[:3, :3].T
            return v["crop_center"] + np.array([1, -1]) * loc[:2] * (
                640 / 36
            ) * focal / (-loc[2])

        np.testing.assert_allclose(raster([0.4, 0.5, 0]), [412, 396])
        np.testing.assert_allclose(raster([0.4, 0.5, 2]), [435, 415])
        for bad in (
            dict(distance_m=-1),
            dict(scale=0),
            dict(toward=[0, 0, -1]),
            dict(up=[1, 1, 0]),
        ):
            with self.assertRaises(ValueError):
                lens(v | bad)

    def test_level_lie_and_synthetic_launch(self):
        self.assertEqual(2 * BALL_RADIUS, 0.04267)
        x = np.linspace(-2, 2, 9)
        np.testing.assert_array_equal(contours(x, x), np.zeros_like(x))
        self.assertGreater(np.ptp(contours(x, 12 - x)), 0.01)
        home = [0, 0, BALL_RADIUS]
        np.testing.assert_array_equal(flight(home, -1, [30, 1, 12]), home)
        np.testing.assert_allclose(
            flight(home, 0.1, [30, 1, 12]), [3, 0.1, 1.2 + BALL_RADIUS - 0.04905]
        )

    def test_probe_preserves_event_order_and_numbering(self):
        self.assertEqual(
            list(samples(view(), 25, "course", True)),
            [(i, "", i) for i in [0, 14, 20, 24]],
        )
        self.assertEqual(len(list(samples(view(), 25, "course", False))), 25)
        with self.assertRaises(ValueError):
            list(samples(view(), 20, "course", True))


@unittest.skipUnless(find_spec("pxr"), "OpenUSD optional")
class Staging(unittest.TestCase):
    def test_hand_color_matches_map_and_preserves_shared_layer(self):
        from pxr import Gf, Sdf, Usd, UsdShade

        from vision.video_club_export import match_trail_hand

        stage = Usd.Stage.CreateInMemory()
        mat = UsdShade.Shader.Define(stage, "/Equipment/Looks/Skin/Surface")
        trail = mat.CreateInput("diffuseColor", Sdf.ValueTypeNames.Color3f)
        original = Gf.Vec3f(0.52, 0.275, 0.145)
        trail.Set(original)
        match_trail_hand(stage)
        self.assertEqual(trail.Get(), original)
        body = UsdShade.Shader.Define(stage, "/Golfer/Looks/Skin/Map")
        asset = body.CreateInput("file", Sdf.ValueTypeNames.Asset)
        asset.Set(Sdf.AssetPath("./blue.png"))
        match_trail_hand(stage)
        self.assertEqual(trail.Get(), original)
        asset.Set(Sdf.AssetPath("./coral.png"))
        stage.SetEditTarget(stage.GetSessionLayer())
        match_trail_hand(stage)
        np.testing.assert_allclose(trail.Get(), [0.16137, 0.05684, 0.02547], atol=1e-5)
        stage.GetSessionLayer().Clear()
        self.assertEqual(trail.Get(), original)

    def test_tangent_and_changing_venues(self):
        from pxr import Usd, UsdGeom

        clip = Usd.Stage.CreateInMemory()
        clip.SetEndTimeCode(24)
        clip.SetTimeCodesPerSecond(30)
        xf = UsdGeom.Xform.Define(clip, "/Equipment")
        xf.AddTranslateOp().Set((0.1, BALL_RADIUS, -0.5))
        face = UsdGeom.Mesh.Define(clip, "/Equipment/Head/Grooves")
        face.CreatePointsAttr(
            [(0, a, b) for a in (-0.01, 0.01) for b in (-0.035, 0.035)]
        )
        v = course_view(
            clip,
            view(),
            setting="green",
            seed=3,
            distance=8,
            azimuth=31,
            light=1,
            tint=[1, 1, 1],
            speed=40,
            launch=15,
        )
        np.testing.assert_allclose(v["ball_m"], [0.1 + BALL_RADIUS, 0.5, BALL_RADIUS])
        stage = Usd.Stage.CreateInMemory()
        with tempfile.TemporaryDirectory() as d:
            setup = install_course(stage, d)
            move = setup(v)
            base = "/World/Lie0"
            ball = UsdGeom.Sphere.Get(stage, base + "/Ball")
            self.assertAlmostEqual(ball.GetRadiusAttr().Get(), BALL_RADIUS)
            move(20)
            actor = UsdGeom.Xform.Define(stage, "/World/Actor")
            actor.AddRotateXOp().Set(90.0)
            grip = UsdGeom.Xform.Define(stage, "/World/Actor/Club")
            grip.AddTranslateOp().Set((0.5, 1, 0.25))
            frame_grip(stage, v, actor)
            lens_camera = UsdGeom.Camera.Get(stage, "/World/Camera")
            self.assertAlmostEqual(lens_camera.GetFocalLengthAttr().Get(), 600.0)
            pos = np.asarray(lens_camera.GetLocalTransformation())
            np.testing.assert_allclose(
                pos[3, :3] - 8 * pos[2, :3], [0.5, -0.25, 1], atol=1e-6
            )
            self.assertEqual(ball.ComputeVisibility(), "inherited")
            move(27)
            self.assertEqual(ball.ComputeVisibility(), "invisible")
            turf = UsdGeom.Mesh.Get(stage, base + "/Turf0")
            self.assertEqual(
                len(UsdGeom.PrimvarsAPI(turf).GetPrimvar("st").Get()),
                len(turf.GetPointsAttr().Get()),
            )
            setup(v | dict(setting="tee", ball_m=[0, 0, 0.048]))
            self.assertTrue(stage.GetPrimAtPath("/World/Lie1/Tee"))
            self.assertEqual(turf.ComputeVisibility(), "invisible")

    def test_pose_predicate_uses_translated_mesh(self):
        from pxr import Usd, UsdSkel

        from vision.video_club_assets import make_character
        from vision.video_detail_fit import accepts

        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "body.usdc"
            make_character(path, "pine", False)
            stage = Usd.Stage.Open(str(path))
            bind = np.asarray(
                UsdSkel.Skeleton.Get(stage, "/Golfer/Skeleton")
                .GetBindTransformsAttr()
                .Get()
            )
            rotations = bind[:, :3, :3]
            clear = accepts(path)
            probe = bind[2, 3, :3] + [0.012, 0.02, 0.34]
            self.assertFalse(clear(bind[0, 3, :3], rotations, probe, np.eye(3), 0.92))
            self.assertTrue(
                clear(bind[0, 3, :3] + [1, 0, 0], rotations, probe, np.eye(3), 0.92)
            )
