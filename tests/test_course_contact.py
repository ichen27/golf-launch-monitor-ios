import json
import os
import unittest
from contextlib import nullcontext
from copy import deepcopy
from unittest.mock import Mock, patch

import numpy as np

from vision import course_contact as course


def _arc():
    t = np.arange(481) / 240
    points = np.stack((51.5 * t, 3.55 * t, 4.9 * t * (2 - t)), axis=-1)
    return dict(
        fps=240,
        impact=2,
        positions_m=[[0, 0, 0]] * 2 + points.tolist(),
        model=dict(spin_decay_percent_per_s=4, radius_m=0.021335, gravity_mps2=9.8),
        ground=dict(contacts=[dict(incomingOmega=[0, -300, 0], t=2)]),
        summary=dict(hang_s=2),
    )


def _bounce(velocity, spin, surface):
    # A small first hop and then a soft landing with residual skid.
    up = -0.1 * velocity[2]
    return (
        dict(velocity=[0.9, 0, up], omega=[0, 0, 0]),
        {key: [0, 0, 1.5] for key in course.MU},
    )


class CourseTests(unittest.TestCase):
    def test_geometry(self):
        self.assertEqual(course._surface(103, 7.1), "Green")
        self.assertEqual(course._surface(39, 10.8), "Bunker")
        self.assertEqual(course._surface(0, 0), "Fairway")
        self.assertEqual(course._surface(40, 35), "Rough")
        h, frame = course._terrain(103, 7.1, 0.021335)
        np.testing.assert_allclose(frame @ frame.T, np.eye(3), atol=1e-10)
        self.assertAlmostEqual((h + 0.021335 - 2.62) * frame[2, 2], 0.021335)
        self.assertLess(frame[2, 0], 0)
        self.assertLess(frame[2, 1], 0)
        with self.assertRaises(ValueError):
            course._terrain(200, 0, 0.02)

    def test_lands_early_rebounds_in_local_frame_and_stops(self):
        arc = _arc()
        original = deepcopy(arc)
        rebound = Mock(side_effect=_bounce)
        with patch.object(course, "_arc_solver", return_value=nullcontext(rebound)):
            out = course.on_course(arc, None)
        json.dumps(out, allow_nan=False)
        self.assertEqual(arc, original)
        summary = out["summary"]
        self.assertLess(summary["hang_s"], 2)
        self.assertGreaterEqual(rebound.call_count, 2)
        self.assertGreater(summary["rest_s"], summary["hang_s"])
        self.assertEqual(len(out["positions_m"]), summary["rest_tick"] + 1)
        self.assertEqual(out["positions_m"][-1], out["ground"]["rest_position_m"])
        first = out["ground"]["contacts"][0]
        t = summary["hang_s"]
        self.assertAlmostEqual(first["position_m"][0], 51.5 * t)
        self.assertAlmostEqual(first["incomingOmega"][1], -300 * np.exp(0.04 * (2 - t)))
        self.assertGreater(np.dot(first["velocity"], first["normal"]), 0)
        self.assertLess(np.dot(first["incomingVelocity"], first["normal"]), 0)
        f, r, z = np.array(out["positions_m"]).T
        self.assertGreaterEqual(np.min(z - course._height(r, f)), -1e-7)
        self.assertAlmostEqual(z[-1], course._terrain(f[-1], r[-1], 0.021335)[0])
        self.assertGreater(summary["roll_yd"], 0)

    def test_skid_and_roll_on_a_slope(self):
        v = np.array([1.0, 0.0, 0.0])
        frame = course._terrain(103, 7.1, 0.021335)[1]
        g = frame @ np.array([0.0, 0.0, -9.81])

        def step(velocity, spin):
            return course._ground_step(
                velocity, spin, g, 0.021335, "Green", 1.22, 1 / 240
            )

        slid, spin, _ = step(v, np.zeros(3))
        self.assertLess(slid[0], 1)
        self.assertGreater(spin[1], 0)
        up = step(v, np.array([0, 1 / 0.021335, 0]))[0]
        down = step(-v, np.array([0, -1 / 0.021335, 0]))[0]
        self.assertLess(np.linalg.norm(up), np.linalg.norm(down))
        self.assertLess(up[1], 0)

    def test_rejects_incomplete_flight(self):
        arc = _arc()
        arc["positions_m"].pop()
        with self.assertRaisesRegex(ValueError, "complete"):
            course.on_course(arc, None)

    @unittest.skipUnless(
        os.environ.get("ARC_LAB_CHECKOUT"), "External Arc Lab checkout required"
    )
    def test_live_arc_rebound_dissipates_energy(self):
        with course._arc_solver(os.environ["ARC_LAB_CHECKOUT"]) as rebound:
            for surface in ("Green", "Fairway"):
                bounce, surfaces = rebound(
                    np.array([20.0, 0.0, -12.0]),
                    np.array([0.0, -270.0, 0.0]),
                    surface,
                )
                self.assertGreater(bounce["velocity"][2], 0)
                self.assertGreater(bounce["absorbedJ"], 0)
                self.assertGreater(surfaces[surface][2], 0)
                self.assertAlmostEqual(
                    bounce["beforeJ"] - bounce["afterJ"], bounce["absorbedJ"]
                )
