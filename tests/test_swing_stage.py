"""Projection, timing and scene checks without the Isaac Sim runtime."""

import json
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch

import numpy as np

from vision.swing_stage import (
    BALL_RADIUS,
    TO_STAGE,
    _pixels,
    ball_position,
    lens,
    project,
    render,
    selection,
    studio,
)

FRONT = {"eye": [0, 1, 6], "aim": [0, 1, 0], "span": 4}
LINE = {"eye": [-6, 1, 0], "aim": [0, 1, 0], "span": 4}
OBLIQUE = {"eye": [-5, 3.4, 7], "aim": [0.04, 1.3, 0.28], "span": 4.1}
CAPTURE = {"keys": [0, 8, 14, 79, 108], "views": {"front": FRONT, "line": LINE}}
SHOT = {
    "ball_m": [0.1, BALL_RADIUS, 0.82],
    "velocity_mps": [48.0, 14.0, -0.6],
    "top": 62,
    "impact": 79,
    "fps": 240,
}


class StudioTests(unittest.TestCase):
    def test_y_up_views_use_matching_screen_scale_and_positive_right(self):
        for view, axis in ((FRONT, [1, 0, 0]), (LINE, [0, 0, 1])):
            aim = np.array(view["aim"])
            np.testing.assert_allclose(project(aim, view, 800), [400, 400])
            points = np.array([aim + np.array(axis) * 2, aim + [0, 2, 0]])
            np.testing.assert_allclose(
                project(points, view, 800), [[800, 400], [400, 0]]
            )
            # Halving the eye distance doubles the image displacement.
            closer = (np.array(view["eye"]) + aim) / 2 + axis
            np.testing.assert_allclose(project(closer, view, 800), [800, 400])

    def test_oblique_camera_no_roll_and_finite_axes(self):
        matrix, focal = lens(OBLIQUE)
        axes = matrix[:3, :3]
        self.assertAlmostEqual(axes[0, 2], 0.0)
        self.assertAlmostEqual(np.linalg.det(axes), 1.0)
        np.testing.assert_allclose(axes @ axes.T, np.eye(3), atol=1e-12)
        self.assertGreater(focal, 0)
        points = np.broadcast_to(OBLIQUE["aim"], (3, 4, 3))
        np.testing.assert_allclose(
            project(points, OBLIQUE, 600), np.full((3, 4, 2), 300)
        )

    def test_invalid_projections(self):
        for bad in (
            dict(span=0),
            dict(eye=FRONT["aim"]),
            dict(eye=[0, 6, 0]),
            dict(aim=[1, 2]),
            dict(span=np.nan),
        ):
            with self.assertRaises(ValueError):
                lens(FRONT | bad)
        for point in (FRONT["eye"], [0, 0, 7], [np.nan, 0, 0]):
            with self.assertRaises(ValueError):
                project(point, FRONT, 800)
        with self.assertRaises(ValueError):
            project([0, 2, 0], FRONT, 0)

    def test_selection_preserves_authored_keys_and_named_view_order(self):
        keys, views = selection(CAPTURE, SHOT, 111, ["line", "front"])
        self.assertEqual(keys, CAPTURE["keys"])
        self.assertEqual(list(views), ["line", "front"])
        sample, subset = selection(CAPTURE, SHOT, 111, ["front"], True)
        self.assertEqual(sample, [0, 62, 79, 110])
        self.assertEqual(list(subset), ["front"])
        for bad in ([], [0, 0], [10, 7], [1.0, 3], [-1], [111]):
            with self.assertRaises(ValueError):
                selection(CAPTURE | {"keys": bad}, SHOT, 111)
        for bad in ([], ["front", "front"], ["unknown"]):
            with self.assertRaises(ValueError):
                selection(CAPTURE, SHOT, 111, bad)
        with self.assertRaises(ValueError):
            selection(CAPTURE | {"views": {"../foo": FRONT}}, SHOT, 111)
        with self.assertRaises(ValueError):
            selection(CAPTURE, SHOT | {"top": 79}, 111)

    def test_ball_lie_and_short_flight(self):
        self.assertAlmostEqual(BALL_RADIUS * 2000, 42.67)
        for k in (0, 78, 79):
            np.testing.assert_allclose(ball_position(SHOT, k), SHOT["ball_m"])
        np.testing.assert_allclose(
            ball_position(SHOT, 103), [4.9, BALL_RADIUS + 1.4 - 0.04905, 0.76]
        )
        self.assertIsNone(ball_position(SHOT, 109))
        with self.assertRaises(ValueError):
            ball_position(SHOT | {"fps": 0}, 79)
        with self.assertRaises(ValueError):
            ball_position(SHOT | {"velocity_mps": [1, np.inf, 3]}, 79)

    def test_hidden_warmup_precedes_visible_probe_and_does_not_consume_keys(self):
        # The GPU returned only zero RGBA buffers when the skinned meshes were
        # visible during initial renderer setup. Preserve the working ordering.
        omni, carb, app, model = Mock(), Mock(), Mock(), Mock()
        rep = omni.replicator.core
        plugins = {
            "carb": carb,
            "carb.settings": carb.settings,
            "omni": omni,
            "omni.usd": omni.usd,
            "omni.replicator": omni.replicator,
            "omni.replicator.core": rep,
        }
        rgb = rep.AnnotatorRegistry.get_annotator.return_value
        pixels = np.arange(64, dtype=np.uint8).reshape(4, 4, 4)
        order = []
        model.MakeInvisible.side_effect = lambda: order.append("hide")
        app.update.side_effect = lambda: order.append("update")
        model.MakeVisible.side_effect = lambda: order.append("show")

        def read():
            order.append("capture")
            return pixels

        rgb.get_data.side_effect = read
        with (
            tempfile.TemporaryDirectory() as tmp,
            patch.dict("sys.modules", plugins),
            patch(
                "vision.video_club_render.prepare", return_value=(model, Mock(), 111)
            ),
            patch("vision.swing_stage.studio", return_value=(Mock(), Mock())),
            patch("builtins.print"),
        ):
            root = Path(tmp)
            (root / "capture.json").write_text(json.dumps(CAPTURE))
            (root / "shot.json").write_text(json.dumps(SHOT))
            params = SimpleNamespace(
                folder=root,
                out=root / "proof",
                views=["front"],
                spp=8,
                size=4,
                probe=True,
            )
            report = render(params, app)
            self.assertEqual([r["key"] for r in report["captures"]], [0, 62, 79, 110])
            self.assertTrue((params.out / "front/0079.png").exists())
        self.assertGreaterEqual(app.update.call_count, 165)
        self.assertEqual(
            order,
            ["hide"] + ["update"] * app.update.call_count + ["show"] + ["capture"] * 4,
        )
        rgb.detach.assert_called_once()
        rep.create.render_product.return_value.destroy.assert_called_once()

    def test_cold_start_retries_do_not_advance_time(self):
        rep = Mock()
        blank = np.zeros((4, 4, 4), np.uint8)
        valid = np.arange(64, dtype=np.uint8).reshape(4, 4, 4)
        rgb = Mock()
        rgb.get_data.side_effect = [blank, valid, blank]
        img = _pixels(rep, rgb, 4, True)
        self.assertEqual(rep.orchestrator.step.call_count, 2)
        self.assertTrue(
            all(
                call.kwargs["delta_time"] == 0.0
                for call in rep.orchestrator.step.call_args_list
            )
        )
        self.assertTrue(img.flags.c_contiguous)
        np.testing.assert_array_equal(img, valid[:, :, :3])
        with self.assertRaises(ValueError):
            _pixels(rep, rgb, 4, False)


@unittest.skipUnless(find_spec("pxr"), "OpenUSD optional")
class SceneTests(unittest.TestCase):
    def test_exact_projection_against_authored_usd_camera(self):
        from pxr import Gf, Usd, UsdGeom

        stage = Usd.Stage.CreateInMemory()
        frame, _ = studio(stage)
        pts = np.array(
            [[0, 0, 0], [0.1, 1.5, -0.2], [0.6, 0.5, 1.05], [-1.26, 1.69, 0.24]]
        )
        for view in [FRONT, LINE, OBLIQUE]:
            frame(view)
            camera = UsdGeom.Camera.Get(stage, "/World/Camera").GetCamera(0)
            frustum = camera.frustum
            xf = frustum.ComputeViewMatrix() * frustum.ComputeProjectionMatrix()
            # Convert each point explicitly, independent of the host helper.
            clip = np.array([xf.Transform(Gf.Vec3d(x, -z, y)) for x, y, z in pts])
            expected = clip[:, :2] * [400, -400] + 400
            np.testing.assert_allclose(
                project(pts, view, 800), expected, rtol=0, atol=2e-5
            )

    def test_sweep_is_level_and_ball_resets_between_cameras(self):
        from pxr import Usd, UsdGeom

        stage = Usd.Stage.CreateInMemory()
        frame, move = studio(stage)
        self.assertEqual(UsdGeom.GetStageUpAxis(stage), "Z")
        self.assertEqual(UsdGeom.GetStageMetersPerUnit(stage), 1.0)
        ball = UsdGeom.Sphere.Get(stage, "/World/Ball")
        self.assertAlmostEqual(ball.GetRadiusAttr().Get(), BALL_RADIUS)
        sweep = UsdGeom.Mesh.Get(stage, "/World/Sweep")
        for view in (OBLIQUE, LINE, FRONT):
            frame(view)
            ground = np.array(sweep.GetPointsAttr().Get())[:4]
            transform = np.array(sweep.GetLocalTransformation())
            np.testing.assert_allclose((ground @ transform[:3, :3])[:, 2], 0.0)
            move(SHOT, 79)
            self.assertEqual(ball.ComputeVisibility(), "inherited")
            xyz = np.asarray(ball.GetLocalTransformation())[3, :3]
            np.testing.assert_allclose(xyz, np.asarray(SHOT["ball_m"]) @ TO_STAGE)
            move(SHOT, 110)
            self.assertEqual(ball.ComputeVisibility(), "invisible")
