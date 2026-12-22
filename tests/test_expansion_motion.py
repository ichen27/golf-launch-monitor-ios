"""The synthetic motion set must vary delivery while keeping one registration."""

import json
import os
import shutil
import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from vision import expansion_motion as motion
from vision.video_club_assets import _face


class MotionTests(unittest.TestCase):
    def test_invalid_sole_target_is_rejected_before_sampling(self):
        for height in (-0.001, float("nan"), 0.03):
            with self.assertRaisesRegex(ValueError, "sole height"):
                motion._pose(None, "Driver", 1, 0, None, None, sole_at_impact_m=height)

    def test_monotone_clocks_preserve_contact_and_endpoints(self):
        for key, _, rate, _ in motion.VARIANTS:
            with self.subTest(variant=key):
                ticks = motion._clock(rate)
                np.testing.assert_array_equal(ticks[[0, 324, 592]], [0, 324, 592])
                self.assertGreater(np.diff(ticks).min(), 0)
                self.assertAlmostEqual((ticks[325] - ticks[323]) / 2, rate, places=4)
        with self.assertRaisesRegex(ValueError, "retiming"):
            motion._clock(-0.5)

    def test_both_heads_use_their_own_contact_frame(self):
        for club, mass in (("7i", 0.266), ("PW", 0.291)):
            with self.subTest(club=club):
                center, basis = _face(club, False)
                ring = (
                    center
                    + np.array([[-4, -1], [4, -1], [4, 3], [-4, 3]]) @ basis[1:] / 100
                )
                frames = np.tile(np.eye(4), (3, 1, 1))
                frames[:, 3, :3] = np.outer([-1, 0, 1], [30, -2, 3]) / 240
                point = center + np.array([0, -0.005, 0.002]) @ basis
                ball = point + 0.021335 * basis[0]
                result = motion._delivery(club, ring, frames, ball)
                self.assertAlmostEqual(result["toe_mm"], 5)
                self.assertAlmostEqual(result["high_mm"], 2)
                self.assertAlmostEqual(result["effective_mass_kg"], mass)
                np.testing.assert_allclose(
                    result["club_velocity_world_mps"], [30, -3, -2]
                )
                np.testing.assert_allclose(
                    result["face_normal_world"], basis[0] @ motion._WORLD
                )
                np.testing.assert_allclose(
                    result["contact_world_m"], point @ motion._WORLD
                )
                with self.assertRaisesRegex(ValueError, "tangent"):
                    motion._delivery(club, ring, frames, ball + basis[0] * 0.001)


@unittest.skipUnless(
    find_spec("pxr") and os.getenv("COUPLED_SCENES"),
    "requires OpenUSD and the private coupled release",
)
class MotionReleaseTests(unittest.TestCase):
    def test_driver_hits_both_tee_heights_with_planted_feet(self):
        from pxr import Usd

        from vision import omni_eval, sweep_plan, video_club_export

        root = Path(os.environ["COUPLED_SCENES"])
        omni_eval.preflight(root)
        rig = root / "Rig"
        source = Usd.Stage.Open(str(rig / "animated/Iron.usdc"))
        rest = np.array(json.loads((rig / "shot.json").read_text())["ball_m"])
        with TemporaryDirectory() as tmp:
            tool = Path(tmp) / "Driver_R.usdc"
            motion._wedge(rig / "assets/7i_R.usdc", tool, "Driver")
            vertices = video_club_export.head_vertices(tool)
            for k in (0, 1):
                gap, sole = sweep_plan.strike_heights(
                    "Driver", k, lead_driver_tees=True
                )
                ball = rest + [0, gap, 0]
                rate = sweep_plan.RATES[k]
                pose = motion._pose(
                    source,
                    "Driver",
                    rate,
                    sweep_plan.AIMS[k],
                    ball,
                    vertices,
                    sole_at_impact_m=sole,
                )
                body, _, grip, axes = pose
                joints, _ = motion._sample(source, motion._clock(rate))
                np.testing.assert_allclose(
                    body[:, [15, 19], 1], joints[:, [15, 19], 3, 1], atol=1e-5, rtol=0
                )
                self.assertAlmostEqual(
                    grip[324, 1] + (vertices @ axes[324, 1]).min(), sole, places=6
                )
                path = Path(tmp) / f"driver{k}.usdc"
                video_club_export.write(
                    path, rig / "assets/blue_R.usdc", tool, 240, *pose
                )
                row = motion._check(path, "Driver", ball, vertices)
                self.assertGreater(row["min_sole_mm"], 0)
                self.assertLess(row["max_wrist_gap_mm"], 0.4)
                self.assertLess(abs(row["delivery"]["contact_residual_mm"]), 0.001)

    def test_portable_skinned_renders_and_club_alignment(self):
        from pxr import Usd, UsdGeom

        from vision import omni_eval, video_club_render

        with TemporaryDirectory() as tmp:
            bundle = Path(tmp).resolve() / "source"
            root = bundle / "Release"
            shutil.copytree(os.environ["COUPLED_SCENES"], root)
            out = bundle / "Motions"
            rows = motion.build(root, out)
            self.assertEqual(len(rows), 4)
            self.assertEqual({r["club"] for r in rows}, {"7i", "PW"})
            with self.assertRaises(FileExistsError):
                motion.build(root, out)
            moved = bundle.rename(bundle.parent / "relocated")
            root = moved / "Release"
            omni_eval.preflight(root)
            rig = root / "Rig"
            original = Usd.Stage.Open(str(rig / "assets/7i_R.usdc"))
            ball = np.array(json.loads((rig / "shot.json").read_text())["ball_m"])
            speeds, paths = set(), set()
            for row in rows:
                path = moved / "Motions" / (row["id"] + ".usdc")
                source = Usd.Stage.Open(str(path))
                self.assertFalse(source.GetCompositionErrors())
                self.assertEqual(source.GetTimeCodesPerSecond(), 240)
                self.assertEqual(UsdGeom.GetStageUpAxis(source), "Y")
                for name in ("Hands/Lead", "Hands/Trail", "Shaft/Grip"):
                    attr = "/Equipment/" + name + ".points"
                    self.assertEqual(
                        original.GetAttributeAtPath(attr).Get(),
                        source.GetAttributeAtPath(attr).Get(),
                    )
                entry = row["delivery"]
                self.assertLess(row["max_wrist_gap_mm"], 0.4)
                self.assertGreater(row["min_sole_mm"], 0)
                self.assertLess(abs(entry["contact_residual_mm"]), 0.001)
                speeds.add(round(entry["club_speed_mps"], 1))
                paths.add(round(entry["path_deg"], 1))
                normal = np.array(entry["face_normal_world"])
                np.testing.assert_allclose(
                    entry["contact_world_m"] + 0.021335 * normal,
                    ball @ motion._WORLD,
                    atol=1e-6,
                )
                renderer = Usd.Stage.CreateInMemory()
                _, update, count = video_club_render.prepare(
                    renderer, rig, "Iron", override=path
                )
                self.assertEqual(count, 593)
                self.assertGreater(update(324), 0)
                # Check the actual transformed normal after evaluating the render
                # stage rather than just the intermediate Y-up source.
                blade = UsdGeom.Mesh.Get(
                    renderer, "/World/PlayerIron/Club/Equipment/Head/Blade"
                )
                frame = np.array(blade.ComputeLocalToWorldTransform(324))
                axis = _face(row["club"], False)[1][0] @ frame[:3, :3]
                np.testing.assert_allclose(axis, normal, atol=1e-6)
            self.assertEqual(len(speeds), len(rows))
            self.assertEqual(len(paths), len(rows))
