"""A changed support height is a separate scene. Delivery stays fixed."""

import json
import os
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision.omni_contact import _sole
from vision.omni_lie import fit_lie


class Arc:
    """Put the leading edge of the revised proxy at a known low point."""

    def __init__(self, club, overlap, lateral=0):
        self.z = -_sole(club, None, True)[:, 2].min() - overlap
        self.lateral = lateral

    def pose(self, t):
        return (
            np.array([0, 0, 0.021335]),
            np.eye(3),
            np.array([22 * t, self.lateral, self.z + 200 * t**2]),
            np.eye(3),
            np.array([0.0, 0.0, 1.0]),
        )


def run_arc(depth, club="7i", ground="mat", lateral=0):
    return fit_lie(
        Arc(club, depth, lateral), dict(club=club, scene=dict(ground=ground, seed=361))
    )


class LieTests(unittest.TestCase):
    def test_minimum_setting_and_unmodified_delivery(self):
        arc = Arc("7i", 0.006)
        times = (-0.006, 0, 0.006)
        original = [arc.pose(t) for t in times]
        row = dict(club="7i", scene=dict(ground="mat", seed=361))
        swing, lie, event = fit_lie(arc, row)
        self.assertEqual(lie["variant"], "recessed-tee")
        self.assertEqual(lie["profile_exclusions"], ["mat_overlap"])
        self.assertEqual(lie["recess_m"], 0.005)
        self.assertAlmostEqual(event["overlap"], 0.001)
        self.assertTrue(event["training_ok"])
        for t, pose in zip(times, original, strict=True):
            for a, b in zip(pose, swing.pose(t), strict=True):
                np.testing.assert_array_equal(a, b)
        self.assertEqual(fit_lie(swing, row)[1], lie)
        self.assertEqual(run_arc(0.004, club="Driver")[1]["support_m"], 0.040)

    def test_no_substitution_outside_the_insert(self):
        for case in (
            run_arc(0.009, lateral=0.34),
            run_arc(0.017),
            run_arc(0.012, club="SW"),
            run_arc(0.027, club="3W"),
            run_arc(0.027, ground="fairway"),
        ):
            self.assertEqual(case[1]["variant"], "original")
            self.assertFalse(case[2]["training_ok"])
        self.assertEqual(run_arc(0.001)[1]["recess_m"], 0)

    def test_level_wood_at_address_preserves_the_face_and_width(self):
        from vision.omni_equipment import club_spec, fairway_shell

        for club in ("3W", "5W"):
            base = _sole(club).reshape(16, 21, 3)
            shell = fairway_shell(base, club)
            np.testing.assert_allclose(shell[0], base[0], atol=1e-12)
            np.testing.assert_array_equal(shell[:, :, 1], base[:, :, 1])
            np.testing.assert_array_equal(shell.reshape(-1, 3), _sole(club, None, True))
            self.assertTrue((np.diff(shell[:, 0, 0]) < 0).all())
            self.assertTrue((np.ptp(shell[:, :, 2], axis=1) > 0).all())
            loft = np.deg2rad(club_spec(club)["loft_deg"])
            z = shell[:, :, 0] * np.sin(loft) + shell[:, :, 2] * np.cos(loft)
            np.testing.assert_allclose(z[:, 0], 0, atol=1e-12)
            self.assertGreater(z[-1, 10], z[6, 10])
        np.testing.assert_array_equal(_sole("Driver", 460), _sole("Driver", 460, True))

    def _mat_stage(self, club):
        from pxr import Usd

        from vision.omni_equipment import club_spec
        from vision.omni_render import build_scene

        _, lie, event = run_arc(0.006, club)
        camera = dict(
            eye=[-4, 0, 1],
            matrix=[[0, 1, 0], [0, 0, 1], [1, 0, 0]],
            width=960,
            height=540,
            focal=680,
        )
        scene = dict(
            ground="mat",
            environment="range",
            seed=361,
            ball="white",
            finish="satin",
            lighting="sun",
            disturbance="brush",
        )
        plan = dict(
            scene=scene,
            venue="photographic-v1",
            club=club,
            equipment=club_spec(club),
            camera=camera,
            tee=0.0,
            length=0.91,
            lie=lie,
            interaction=event,
            light="day",
        )
        stage = Usd.Stage.CreateInMemory()
        build_scene(stage, plan)
        return stage

    @unittest.skipUnless(find_spec("pxr"), "requires OpenUSD")
    def test_weights_seat_on_revised_hull(self):
        for club in ("3W", "5W"):
            stage = self._mat_stage(club)
            shell = np.asarray(
                stage.GetAttributeAtPath("/World/Head/Crown.points").Get()
            ).reshape(16, 40, 3)
            np.testing.assert_allclose(
                shell[:, [*range(20, 40), 0]] * [1, -1, 1],
                _sole(club, None, True).reshape(16, 21, 3),
                atol=1e-8,
            )
            for part in ("Weight", "Port"):
                path = f"/World/Head/{part}."
                center = np.asarray(
                    stage.GetAttributeAtPath(path + "xformOp:translate").Get()
                )
                height = stage.GetAttributeAtPath(path + "height").Get()
                self.assertLess(np.linalg.norm(center - shell[10, 30]), height / 2)

    @unittest.skipUnless(find_spec("pxr"), "requires OpenUSD")
    def test_mat_tee_and_brush_share_the_same_support_plane(self):
        stage = self._mat_stage("7i")

        def attr(path):
            return stage.GetAttributeAtPath("/World/" + path).Get()

        top = np.asarray(attr("Mat.points"))[:, 2]
        np.testing.assert_allclose(top, np.repeat([0, -0.005, 0], 4))
        self.assertEqual(len(attr("Mat.primvars:st")), 12)
        tee = attr("Tee.xformOp:translate")[2]
        self.assertAlmostEqual(tee + attr("Tee.height") / 2, 0)
        self.assertAlmostEqual(tee - attr("Tee.height") / 2, -0.005)
        self.assertAlmostEqual(attr("StrikeMark.xformOp:translate")[2], -0.005)
        self.assertFalse(stage.GetPrimAtPath("/World/RubberUnderlay"))
        self.assertLess(
            attr("Backing.xformOp:translate")[2]
            + 0.5 * attr("Backing.xformOp:scale")[2],
            -0.005,
        )

    @unittest.skipUnless(
        os.getenv("DIMPLE_OMNI_EVENTS") and os.getenv("ARC_LAB_ROOT"),
        "requires the synthetic event roster and Arc Lab",
    )
    def test_review_examples_and_pair_on_a_new_insert(self):
        from vision.engine_video import read_events
        from vision.omni_equipment import equip
        from vision.omni_motion import wrap_swing
        from vision.omni_scenes import assignments, setup

        events = read_events(Path(os.environ["DIMPLE_OMNI_EVENTS"]))
        lookup = {e["id"]: e for e in events}
        roster = assignments(events)
        for i, kind, depth, insert in (
            (71, "brush", 0, 0),
            (72, "brush", 0, 0),
            (25, "sand-splash", 6.352, 0),
            (0, "brush", 1.375, 0),
            (89, "divot", 8.913, 0),
            (80, "none", 0, 0),
            (7, "brush", 0, 10),
            (8, "brush", 0, 10),
        ):
            with self.subTest(row=i):
                row = roster[i]
                swing, _ = setup(
                    lookup[row["event"]], row, Path(os.environ["ARC_LAB_ROOT"])
                )
                equip(swing, row["club"])
                if row["club"] == "7i":
                    swing = wrap_swing(swing, "measured")
                original = swing.pose(0)
                revised, lie, event = fit_lie(swing, row)
                json.dumps([lie, event], allow_nan=False)
                for a, b in zip(original, revised.pose(0), strict=True):
                    np.testing.assert_array_equal(a, b)
                self.assertTrue(event["training_ok"])
                self.assertEqual(event["kind"], kind)
                self.assertAlmostEqual(1000 * event["overlap"], depth, delta=0.002)
                self.assertEqual(1000 * lie["recess_m"], insert)
