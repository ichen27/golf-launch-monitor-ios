"""Review layers must preserve the pinned release and the archived ball flight."""

import json
import os
import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import numpy as np

from vision import omni_eval, swing_response
from vision import variant_recoil as review
from vision.video_club_assets import _face

_HAS_USD = bool(find_spec("pxr"))


class VariantRecoilTests(unittest.TestCase):
    def test_tee_origin_axis_and_camera_window(self):
        velocity = np.array([40, 3, 15])
        t = np.maximum(np.arange(500) - 324, 0) / 240
        shot = dict(
            fps=240,
            impact=324,
            model=dict(radius_m=0.021335),
            positions_m=t[:, None] * velocity,
            position_axes=["forward", "right", "up"],
        )
        origin = np.array([0.02, -0.8, 0.041335])
        points = review._ball_keys(origin, shot)
        self.assertEqual(points.shape, (349, 3))
        np.testing.assert_array_equal(points[324], origin)
        np.testing.assert_allclose(points[-1], origin + [4, -0.3, 1.5])
        for bad in [
            dict(impact=323),
            dict(fps=120),
            dict(model=dict(radius_m=0.04267)),
            dict(position_axes=["forward", "up", "right"]),
            dict(positions_m=points),
            dict(positions_m=points[:320]),
        ]:
            with self.subTest(list(bad)), self.assertRaisesRegex(ValueError, "flight"):
                review._ball_keys(origin, shot | bad)

    def test_rejected_review_leaves_no_layers_and_allows_retry(self):
        def reject(package, folder, *args):
            (folder / "bad.usdc").write_bytes(b"rejected")
            raise ValueError("verification failed")

        with TemporaryDirectory() as td:
            root = Path(td)
            out = root / "views"
            with patch.object(
                review.omni_eval, "checked_plan", return_value=({}, "p", [])
            ):
                with patch.object(review, "_write_reviews", side_effect=reject):
                    with self.assertRaisesRegex(ValueError, "verification"):
                        review.export(root / "in", out)
                self.assertEqual(list(root.iterdir()), [])
                with patch.object(review, "_write_reviews", return_value={}) as write:
                    review.export(root / "in", out)
                self.assertEqual(write.call_args.args[1].parent, out.parent.resolve())
                self.assertTrue(out.is_dir())

    def test_wrong_or_existing_package_does_not_get_output(self):
        with TemporaryDirectory() as td:
            root = Path(td)
            package = root / "inputs"
            package.mkdir()
            for dest in (package / "Variants", package, root):
                with self.assertRaisesRegex(ValueError, "fresh"):
                    review.export(package, dest)
            output = root / "sidecars"
            with self.assertRaises(FileNotFoundError):
                review.export(package, output)
            with patch.object(
                omni_eval,
                "checked_plan",
                return_value=({}, omni_eval.SWEEP_PLAN, [dict(id="s00_0")]),
            ) as check:
                with self.assertRaisesRegex(ValueError, "Motion ID"):
                    review.export(package, output, "../s00_0")
                check.assert_called_once_with(
                    package.resolve(), {omni_eval.SWEEP_PLAN, omni_eval.EXPANSION_PLAN}
                )
            self.assertFalse(output.exists())
            self.assertFalse(list(package.iterdir()))

    def test_moving_face_uses_its_own_patch_and_keeps_default_iron(self):
        class Club:
            def GetLocalTransformation(self, t):
                angle = (t - 324) * 0.1
                c, s = np.cos(angle), np.sin(angle)
                matrix = np.eye(4)
                matrix[:3, :3] = [[c, 0, s], [0, 1, 0], [-s, 0, c]]
                return matrix

        club = Club()
        ticks = 324 + np.array([-1, -1 / 128, 0, 1 / 128, 1])
        targets = np.array([[39, 2, -3], [27, 1, -5]], float)
        arc = dict(
            impact=324,
            fps=240,
            delivery=dict(toe_mm=4, high_mm=8),
            impact_result=dict(
                pre_club_velocity_mps=targets[0], post_club_velocity_mps=targets[1]
            ),
        )
        for name in ["7i", "Driver", "PW"]:
            c, (_, heel, up) = _face(name, False)
            point = c + (0.008 * up - 0.004 * heel)
            flex = np.zeros((len(ticks), 3))
            params = () if name == "7i" else (name,)
            swing_response._contact_tangents(club, ticks, ticks, flex, arc, *params)
            np.testing.assert_array_equal(flex[[0, 2, 4]], 0)
            points = (
                np.asarray(
                    [point @ club.GetLocalTransformation(t)[:3, :3] for t in ticks]
                )
                + flex
            )
            v = np.diff(points[1:4], axis=0) * 128 * 240
            np.testing.assert_allclose(v[:, [0, 2, 1]], targets, atol=1e-9, rtol=0)


@unittest.skipUnless(
    _HAS_USD and os.getenv("COUPLED_VARIANTS"),
    "Requires private checked variants and USD",
)
class PrivateVariantTests(unittest.TestCase):
    def test_original_iron_matches_the_released_swing(self):
        from pxr import Usd

        source = Path(os.environ["COUPLED_VARIANTS"]).resolve() / "Release"
        omni_eval.preflight(source)
        arc = json.loads((source / "level.json").read_text())
        with TemporaryDirectory() as td:
            root = Path(td)
            (root / "Rig").symlink_to(source / "Rig", target_is_directory=True)
            (root / "Range").mkdir()
            path = root / "Range/Swing.usdc"
            stats = swing_response.write_swing(
                source / "Rig/animated/Iron.usdc", path, arc
            )
            self.assertEqual(stats["coupling_ms"], 4)
            reference = Usd.Stage.Open(str(source / "Range/Swing.usdc"))
            result = Usd.Stage.Open(str(path))
            self.assertFalse(result.GetCompositionErrors())
            self.assertEqual(
                result.GetRootLayer().subLayerPaths,
                reference.GetRootLayer().subLayerPaths,
            )
            for name in (
                "/Golfer/ClubAnimation.translations",
                "/Equipment.xformOp:translate",
                "/Equipment/Head/Blade.points",
                "/Equipment/Shaft/Tube.points",
            ):
                actual = result.GetAttributeAtPath(name)
                expected = reference.GetAttributeAtPath(name)
                self.assertEqual(actual.GetTimeSamples(), expected.GetTimeSamples())
                for t in (323, 324 - 1 / 128, 324, 324 + 1 / 128, 325, 348):
                    np.testing.assert_allclose(
                        actual.Get(t), expected.Get(t), atol=1e-6, rtol=0
                    )

    def test_sidecar_reopens_without_mutating_the_plan(self):
        from pxr import Gf, Usd

        package = Path(os.environ["COUPLED_VARIANTS"]).resolve()
        expected = omni_eval.checked_plan(package, review._PLANS)
        row = expected[2][0]
        ident = row["id"]
        with TemporaryDirectory() as td:
            output = Path(td) / "review"
            report = review.export(package, output, ident)
            self.assertTrue(report["review_only"])
            self.assertEqual(len(report["results"]), 1)
            delta = report["results"][0]
            self.assertGreater(delta["before"]["post_tangent_error_mps"], 1)
            self.assertLess(delta["after"]["post_tangent_error_mps"], 0.005)
            self.assertLess(delta["after"]["max_wrist_gap_mm"], 1)
            self.assertGreaterEqual(delta["after"]["min_sole_clearance_mm"], 0)
            self.assertEqual(delta["response"]["coupling_ms"], 1)
            self.assertEqual(expected, omni_eval.checked_plan(package, review._PLANS))
            path = output / (ident + ".usdc")
            stage = Usd.Stage.Open(str(path))
            self.assertFalse(stage.GetPrimAtPath("/World/Actor").IsActive())
            if row["club"] == "Driver":
                self.assertFalse(
                    stage.GetPrimAtPath("/World/Variant/Equipment/Head/Blade")
                )
            attr = stage.GetPrimAtPath("/World/ShotBall").GetAttribute(
                "xformOp:translate"
            )
            points = np.array([attr.Get(t) for t in range(349)])
            shot = json.loads(
                (package / ("Variants/" + ident + "-flight.json")).read_text()
            )
            attr.Set(Gf.Vec3d(1, 0, 0), 325)
            stage.GetRootLayer().Save()
            with self.assertRaisesRegex(ValueError, "ball path"):
                review._verify(path, row, shot, points, expected[1])
