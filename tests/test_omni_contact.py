"""Soil timing is driven by the swept geometry and independent of strike labels."""

import json
import unittest
from importlib.util import find_spec

import numpy as np

from vision.omni_contact import _response, make_interaction


class Pass:
    """An upright 7 iron on a known arc. Its leading edge is 10 mm below the face origin."""

    def __init__(self, low, delay=0.0, lateral=0.0, speed=20.0):
        self.low, self.delay, self.lateral, self.speed = low, delay, lateral, speed

    def pose(self, t):
        head = [
            self.speed * t,
            self.lateral,
            0.010 + self.low + 120 * (t - self.delay) ** 2,
        ]
        return (
            np.array([0, 0, 0.021335]),
            np.eye(3),
            np.array(head),
            np.eye(3),
            [0, 0, 1],
        )


def contact(arc, ground="fairway", miss=False):
    row = {"club": "7i", "control": miss, "scene": dict(ground=ground, seed=313)}
    event = make_interaction(arc, row)
    return json.loads(json.dumps(event, allow_nan=False))


class ContactTests(unittest.TestCase):
    def test_clean_thin_brush_and_heavy(self):
        self.assertEqual(contact(Pass(0.013))["kind"], "none")
        brush = contact(Pass(0.003))
        self.assertEqual(brush["kind"], "brush")
        self.assertIsNone(_response(brush)[2])
        late = contact(Pass(-0.002, delay=0.006))
        self.assertGreater(late["onset"], 0.0)
        heavy = contact(Pass(-0.012, delay=-0.002))
        self.assertEqual(heavy["kind"], "divot")
        self.assertAlmostEqual(heavy["onset"], -0.012, delta=0.00002)
        self.assertAlmostEqual(heavy["depth"], 0.012)
        self.assertGreater(
            len(_response(heavy)[2](0.04)), len(_response(late)[2](0.04))
        )

    def test_same_swing_on_a_mat_and_in_sand(self):
        arc = Pass(-0.014)
        before = arc.pose(0)[2].copy()
        mat, sand = contact(arc, "mat"), contact(arc, "sand")
        self.assertEqual(mat["kind"], "brush")
        self.assertAlmostEqual(mat["overlap"], 0.014)
        self.assertIsNone(_response(mat)[2])
        self.assertEqual(sand["kind"], "sand-splash")
        np.testing.assert_array_equal(before, arc.pose(0)[2])

    def test_whiff_scrapes_along_the_shifted_club_path(self):
        direct = contact(Pass(-0.005))
        missed = contact(Pass(-0.005, lateral=-0.16), miss=True)
        self.assertEqual(missed["kind"], direct["kind"])
        times, strip, grains = _response(missed)
        self.assertLess(times[0], 0)
        np.testing.assert_allclose(strip[:, :, 1] - _response(direct)[1][:, :, 1], 0.16)
        self.assertTrue((grains(times[0] - 0.001)[:, :, 2] < 0).all())
        self.assertGreater(grains(0.036)[:, :, 2].mean(), grains(0.013)[:, :, 2].mean())
        np.testing.assert_array_equal(grains(0.036), _response(missed)[2](0.036))
        self.assertEqual(contact(Pass(0.016), miss=True)["kind"], "none")

    def test_overlap_gates_are_not_a_pose_correction(self):
        for surface, depth, reason in (
            ("mat", 0.003, "mat_overlap"),
            ("fairway", 0.026, "soil_overlap"),
            ("sand", 0.041, "sand_overlap"),
        ):
            case = contact(Pass(-depth), surface)
            self.assertFalse(case["training_ok"])
            self.assertEqual(case["exclusions"], [reason])
            self.assertAlmostEqual(case["overlap"], depth)
        clear = contact(Pass(0.042))
        self.assertTrue(clear["training_ok"])
        self.assertEqual(clear["exclusions"], [])
        clipped = contact(Pass(-0.014, delay=0.079), "mat")
        self.assertEqual(
            clipped["exclusions"], ["mat_overlap", "contact_window_clipped"]
        )

    def test_equipped_driver_uses_the_scaled_crown(self):
        from vision.omni_contact import _sole
        from vision.omni_equipment import club_spec

        row = {"club": "Driver", "scene": dict(ground="mat", seed=331)}
        swing = Pass(0.009)
        base = make_interaction(swing, row)
        swing.specification = club_spec("Driver")
        actual = make_interaction(swing, row)
        self.assertNotEqual(base["overlap"], actual["overlap"])
        self.assertAlmostEqual(
            actual["overlap"], -0.019 - _sole("Driver", 460)[:, 2].min()
        )

    def test_late_exit_in_sand_does_not_hit_the_old_25_ms_boundary(self):
        case = contact(Pass(-0.018, delay=0.018), "sand")
        self.assertGreater(case["path"][-1][0], 0.025)
        self.assertFalse(case["clipped"])
        self.assertTrue(case["training_ok"])

    def test_time_boundary_and_nonfinite(self):
        self.assertTrue(contact(Pass(-0.002, delay=0.079))["clipped"])
        with self.assertRaisesRegex(ValueError, "Nonfinite"):
            contact(Pass(np.nan))

    @unittest.skipUnless(find_spec("pxr"), "requires OpenUSD")
    def test_time_samples_replace_cosmetic_effect(self):
        from pxr import Usd

        from vision.omni_stage import build_stage

        arc = Pass(-0.012, delay=-0.002)
        camera = dict(
            width=960,
            height=540,
            eye=[-4, 0, 1],
            matrix=[[0, 1, 0], [0, 0, 1], [1, 0, 0]],
            focal=680,
        )
        plan = dict(
            camera=camera,
            club="7i",
            length=0.917,
            tee=0,
            light="day",
            interaction=contact(arc),
        )
        stage = Usd.Stage.CreateInMemory()
        update = build_stage(stage, plan)
        for i, t in enumerate((-0.018, -0.001, 0.025, 1.5)):
            pose = dict(
                zip(("ball", "spin", "head", "face", "shaft"), arc.pose(t), strict=True)
            )
            update(dict(pose, seconds=t), time=i)
        vis = stage.GetAttributeAtPath("/World/Spray.visibility")
        self.assertEqual(
            [vis.Get(t) for t in range(4)],
            ["invisible", "inherited", "inherited", "invisible"],
        )
        mark = stage.GetAttributeAtPath("/World/StrikeMark.points")
        self.assertLess(
            np.max(np.asarray(mark.Get(1))[:, 0]), np.max(np.asarray(mark.Get(2))[:, 0])
        )
