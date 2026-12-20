"""Integration checks for the USD strike clocks and the private rig when available."""

import json
import os
import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
from unittest.mock import patch

import numpy as np

from vision import divot_stage
from vision.omni_swing_capture import load_scene


@unittest.skipUnless(find_spec("pxr"), "Requires OpenUSD")
class ClockTests(unittest.TestCase):
    def test_mass_reaches_mat_and_fairway_and_soil_cannot_overlap_compression(self):
        from pxr import Usd, UsdGeom

        from vision import shot_physics

        with TemporaryDirectory() as directory:
            src = Path(directory) / "Fairway"
            src.mkdir()
            stage = Usd.Stage.CreateNew(str(src / "Views.usda"))
            for name in ("Golfer", "Equipment"):
                stage.DefinePrim("/World/Actor/PlayerIron/" + name)
            ball = UsdGeom.Sphere.Define(stage, "/World/ShotBall")
            ball.AddTranslateOp().Set((1, 2, 0.021335), 0)
            stage.GetRootLayer().Save()
            arc = dict(
                position_axes=["forward", "right", "up"],
                impact=324,
                positions_m=[[0, 0, 0]] * 325 + [[4, 1, 2]] * 300,
                impact_result=dict(diagnostics=dict(contact_ms=0.50)),
            )

            def write(_original, path, _arc, *, kg, **_options):
                swing = Usd.Stage.CreateNew(str(path))
                for name in ("Golfer", "Equipment"):
                    swing.DefinePrim("/" + name)
                swing.GetRootLayer().Save()
                return dict(body_mass_kg=kg)

            with (
                patch.object(
                    divot_stage.swing_response, "write_swing", side_effect=write
                ) as writer,
                patch.object(divot_stage.turf_cut, "sample_sole"),
                patch.object(
                    divot_stage.turf_cut,
                    "cut",
                    side_effect=[
                        SimpleNamespace(soil_entry=None),
                        SimpleNamespace(soil_entry=0.00035),
                    ],
                ),
            ):
                model = shot_physics._mat(
                    src.parent, src.parent / "out", src.name, arc, body_kg=64
                )
                self.assertEqual(model["body_mass_kg"], 64)
                with self.assertRaisesRegex(ValueError, "Overlapping turf"):
                    divot_stage._reaction(src, {}, arc, 0.01, body_kg=64)
                self.assertEqual(writer.call_count, 2)
                self.assertEqual(writer.call_args.kwargs["kg"], 64)

    def test_launch_basis_and_no_prelaunch_drift(self):
        from pxr import Usd, UsdGeom

        s = Usd.Stage.CreateInMemory()
        pos = UsdGeom.Sphere.Define(s, "/World/ShotBall").AddTranslateOp()
        pos.Set((1, 2, 0.021335), 0)
        arc = dict(
            position_axes=["forward", "right", "up"],
            impact=324,
            positions_m=[[0, 0, 0]] * 325 + [[4, 1, 2]] * 300,
        )
        origin = divot_stage.trajectory(s, arc)
        np.testing.assert_allclose(pos.Get(323.5), origin)
        np.testing.assert_allclose(pos.Get(325), origin + [4, -1, 2])
        self.assertEqual(s.GetEndTimeCode(), 624)
        arc["positions_m"][120] = [1, 0, 0]
        with self.assertRaises(ValueError):
            divot_stage.trajectory(s, arc)

    @unittest.skipUnless(
        os.environ.get("SHOT_BUNDLE"), "Requires a baked private bundle"
    )
    def test_composed_meshes_match_capture(self):
        from pxr import Usd, UsdGeom

        root = Path(os.environ["SHOT_BUNDLE"]).resolve()
        report = json.loads((root / "physics.json").read_text())
        live = Usd.Stage.CreateInMemory()
        saved = Usd.Stage.Open(str(root / "Fairway/Views.usda"))
        self.assertFalse(saved.GetCompositionErrors())
        _, pose = load_scene(live, root, "Fairway")

        def vertices(stage, path, t):
            m = UsdGeom.Mesh.Get(stage, path)
            points = np.asarray(m.GetPointsAttr().Get(t))
            mat = np.asarray(m.ComputeLocalToWorldTransform(t))
            return points @ mat[:3, :3] + mat[3, :3]

        for tick in (
            4,
            323,
            324,
            324.25,
            325.125,
            327,
            344,
            588,
            1180,
            len(report["positions_m"]) - 1,
        ):
            pose(tick)
            for part in ("Head/Blade", "Hands/Lead", "Shaft/Tube"):
                np.testing.assert_allclose(
                    vertices(saved, "/World/Actor/PlayerIron/Equipment/" + part, tick),
                    vertices(live, "/World/PlayerIron/Club/Equipment/" + part, 0),
                    atol=1e-6,
                )
            for mesh in saved.GetPrimAtPath("/World/Venue/Set/Response").GetChildren():
                if mesh.IsA(UsdGeom.Mesh):
                    np.testing.assert_allclose(
                        vertices(saved, mesh.GetPath(), tick),
                        vertices(live, mesh.GetPath(), 0),
                        atol=1e-6,
                    )
            for n in ("ShotBall", "Follow"):
                np.testing.assert_allclose(
                    *[
                        np.asarray(
                            UsdGeom.Xformable(
                                stage.GetPrimAtPath("/World/" + n)
                            ).ComputeLocalToWorldTransform(key)
                        )
                        for stage, key in [(saved, tick), (live, 0)]
                    ],
                    atol=1e-8,
                )

    @unittest.skipUnless(
        os.environ.get("SHOT_BUNDLE"), "Requires a baked private bundle"
    )
    def test_one_sided_delivery_at_contact(self):
        from pxr import Usd, UsdGeom

        from vision.video_club_assets import _face

        root = Path(os.environ["SHOT_BUNDLE"])
        x = json.loads((root / "physics.json").read_text())
        for site in json.loads((root / "venues.json").read_text())["venues"]:
            s = Usd.Stage.Open(str(root / site / "Views.usda"))
            self.assertFalse(s.GetCompositionErrors())
            m = UsdGeom.Mesh.Get(s, "/World/Actor/PlayerIron/Equipment/Head/Blade")
            c, (_, heel, up) = _face("7i", False)
            d = x["delivery"]
            local = c + (up * d["high_mm"] - heel * d["toe_mm"]) / 1000

            def contact(t):
                a = np.asarray(m.ComputeLocalToWorldTransform(t))
                p = (
                    local
                    + np.asarray(m.GetPointsAttr().Get(t)[0])
                    - np.asarray(m.GetPointsAttr().Get()[0])
                )
                return (p @ a[:3, :3] + a[3, :3]) * [1, -1, 1]

            for sign, key in [(-1, "pre"), (1, "post")]:
                dt = sign / 128
                v = (contact(324 + dt) - contact(324)) * 240 / dt
                np.testing.assert_allclose(
                    v, x["impact_result"][key + "_club_velocity_mps"], atol=0.001
                )
