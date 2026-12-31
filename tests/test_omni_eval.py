"""Protect the coupled seven-iron path from mixed or stale reference scenes."""

import copy
import hashlib
import json
import os
import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
from unittest.mock import patch

import numpy as np

from tests.test_continuous_camera import fixture
from vision import (
    app_rtx,
    expansion_rtx,
    omni_eval,
    omni_swing_capture,
    physics_review,
    sweep_rtx,
)
from vision.camera_movie import profile_note
from vision.continuous_camera import profile
from vision.venue_contact import distance, indoor_contact


class ContactTests(unittest.TestCase):
    def test_surface_edge_corner_and_outdoor(self):
        mesh = np.array([[[0, 0, 0], [1, 0, 0], [0, 1, 0]]], dtype=float)
        for center, wanted in [
            ([0.1, 0.2, 0.03], 0.03),
            ([-0.05, 0.1, 0], 0.05),
            ([-0.03, -0.04, 0], 0.05),
        ]:
            self.assertAlmostEqual(distance(np.asarray(center), mesh), wanted)
        self.assertIsNone(indoor_contact(None, "Range"))


class SceneGuardTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.info = dict(rig_id=omni_eval.RIG_ID, venues=list(omni_eval.VENUES))
        (self.root / "venues.json").write_text(json.dumps(self.info))
        for name in ("physics.json", "level.json", "Motion.usda"):
            (self.root / name).write_bytes(b"original")
        for venue in omni_eval.VENUES:
            folder = self.root / venue
            folder.mkdir()
            for file in ("Views.usda", "Swing.usdc", "Set.usdc", "turf.jpg"):
                (folder / file).write_text(venue + file)
        self.enterContext(
            patch.object(omni_eval, "verify", return_value=dict(id=self.info["rig_id"]))
        )
        self.enterContext(
            patch.object(omni_eval, "PINNED", omni_eval.components(self.root))
        )

    def test_each_layer_must_match_even_if_rig_and_manifest_match(self):
        result = omni_eval.preflight(self.root)
        omni_eval.require_receipt(result)
        for file in (
            "Home/Views.usda",
            "Fairway/Swing.usdc",
            "Range/Set.usdc",
            "Bay/turf.jpg",
            "physics.json",
            "level.json",
            "Motion.usda",
        ):
            with self.subTest(file=file):
                p = self.root / file
                saved = p.read_bytes()
                p.write_bytes(b"older")
                with self.assertRaisesRegex(ValueError, "Expected"):
                    omni_eval.preflight(self.root)
                p.write_bytes(saved)
        with self.assertRaises(ValueError):
            omni_eval.require_receipt(dict(result, components={}))
        with self.assertRaises(ValueError):
            omni_eval.require_receipt(None)

    def test_no_fallback_when_motion_is_missing_before_isaac_startup(self):
        path = self.root / "Bay/Swing.usdc"
        path.rename(self.root / "old.usdc")
        out = self.root / "output"
        with patch(
            "sys.argv",
            ["app_rtx", str(self.root), "profiles.json", str(out), "--views", "behind"],
        ):
            with self.assertRaisesRegex(ValueError, "Missing coupled"):
                app_rtx.main()
        self.assertFalse(out.exists())

    def test_deprecated_scene_fails_before_any_output_or_gpu(self):
        (self.root / "physics.json").unlink()
        out = self.root / "capture"
        with patch("sys.argv", ["omni_swing_capture", str(self.root), str(out)]):
            with self.assertRaisesRegex(ValueError, "physics.json"):
                omni_swing_capture.main()
        self.assertFalse(out.exists())
        with self.assertRaisesRegex(ValueError, "physics.json"):
            omni_swing_capture.load_scene(None, self.root, "Bay")
        with self.assertRaisesRegex(ValueError, "physics.json"):
            expansion_rtx.setup(None, self.root, "Bay", {})

    def test_rewritten_plan_cannot_approve_an_older_launch(self):
        base = self.root / "package"
        variants = base / "Variants"
        variants.mkdir(parents=True)
        file = variants / "iron_a-flight.json"
        file.write_bytes(b"coupled flight")
        plan = variants / "plan.json"
        scene = omni_eval.preflight(self.root)

        def write_plan():
            plan.write_text(
                json.dumps(
                    dict(
                        scene=scene,
                        shots=[dict(id="iron_a")],
                        files=omni_eval.fingerprint(variants, [file]),
                    )
                )
            )
            return hashlib.sha256(plan.read_bytes()).hexdigest()

        pin = write_plan()
        with patch.object(omni_eval, "preflight", return_value=scene):
            self.assertEqual(omni_eval.checked_plan(base, {pin})[:2], (scene, pin))
            file.write_bytes(b"gravity only")
            with self.assertRaisesRegex(ValueError, "Mixed"):
                omni_eval.checked_plan(base, {pin})
            self.assertNotEqual(pin, write_plan())
            with self.assertRaisesRegex(ValueError, "Unapproved"):
                omni_eval.checked_plan(base, {pin})
            # Neither renderer can bless a newly generated plan on its own.
            with self.assertRaisesRegex(ValueError, "Unapproved"):
                expansion_rtx.inputs(base)
            with self.assertRaisesRegex(ValueError, "Unapproved"):
                sweep_rtx.checked(base)
            with self.assertRaisesRegex(ValueError, "Unapproved"):
                sweep_rtx.checked(base, lead=True)

    def test_supplemental_tees_are_lead_only(self):
        with patch.object(
            omni_eval, "checked_plan", return_value=({}, "", [])
        ) as verify:
            for lead in (False, True):
                with self.assertRaises(ValueError):
                    sweep_rtx.checked(self.root, lead=lead)
                self.assertEqual(
                    set(verify.call_args.args[1]),
                    set(omni_eval.BAG_OFFSETS) if lead else {omni_eval.SWEEP_PLAN},
                )

    def test_reject_borrowed_clocks_and_wrong_views(self):
        src = self.root / "input.json"
        args = SimpleNamespace(
            root=self.root,
            profiles=src,
            views=["lead"],
            before=128,
            after=48,
            probe=False,
            samples_scale=1,
        )
        p, _ = profile(*fixture("lead"))
        for wrong in (
            dict(p, observed=False),
            dict(p, source_view="trail"),
            dict(p, clock_source="proxy"),
        ):
            src.write_text(json.dumps(dict(lead=wrong)))
            with self.assertRaisesRegex(ValueError, "lead recording"):
                app_rtx.check_inputs(args)
        src.write_text(json.dumps(dict(lead=p)))
        self.assertEqual(len(app_rtx.check_inputs(args)[2]), 176)
        self.assertIn("unverified", profile_note("lead", p))

    def test_mismatched_launch_and_early_termination(self):
        arc = dict(
            fps=240,
            impact=324,
            summary=dict(rest_tick=699, hang_s=1, rest_s=375 / 240),
            ground=dict(contacts=[dict(t=1)]),
            positions_m=[[0, 0, 0]] * 700,
        )
        level = copy.deepcopy(arc)
        physics_review.verify_flight(arc, level)
        level["positions_m"][525] = [0, 1, 2]
        with self.assertRaises(ValueError):
            physics_review.verify_flight(arc, level)
        arc["positions_m"].pop()
        with self.assertRaises(ValueError):
            physics_review.verify_flight(arc, arc)


@unittest.skipUnless(
    os.environ.get("COUPLED_SCENES") and find_spec("pxr"),
    "Private reference and OpenUSD",
)
class ReferenceTests(unittest.TestCase):
    def test_camera_contact_and_continuation(self):
        from pxr import Usd

        root = Path(os.environ["COUPLED_SCENES"]).resolve()
        omni_eval.preflight(root)
        arc, level = [
            json.loads((root / f).read_text()) for f in ("physics.json", "level.json")
        ]
        physics_review.verify_flight(arc, level)
        self.assertEqual(len(physics_review.flight_keys(arc)), 214)
        for name in omni_eval.VENUES:
            live = Usd.Stage.CreateInMemory()
            args = SimpleNamespace(root=root, venue=name, views=[])
            model, pose, pos, vis, _, hit = app_rtx.configure_stage(live, args, {})
            self.assertTrue(model)
            pose(337)
            self.assertEqual(vis.Get(), "inherited")
            if name in ("Bay", "Home"):
                obj, tick = {
                    "Home": ("Padded_practice_wall", 336.9112),
                    "Bay": ("Projected_fairway", 345.558548),
                }[name]
                self.assertAlmostEqual(hit["tick"], tick, places=3)
                self.assertEqual(hit["object"], obj)
                self.assertTrue(live.GetPrimAtPath("/World/Venue/Set/Objects/" + obj))
                pose(hit["tick"])
                np.testing.assert_allclose(pos.Get(), hit["position_m"])
                pose(tick + 5)
                self.assertEqual(vis.Get(), "inherited")
                self.assertLess(pos.Get()[0], hit["position_m"][0])
            else:
                pose(372)
                self.assertEqual(vis.Get(), "inherited")
