"""Known-wrench and sensor checks for the private motion audit."""

import os
import unittest
from pathlib import Path

import numpy as np

from vision.joint_dynamics import (
    G,
    _support,
    alignment,
    describe,
    insole_comparison,
    recording,
    rig_motion,
    solve,
)


def stance():
    t = np.arange(-100, 51) * 0.01
    pose = {"Hips": (0, 0, 1), "Neck": (0, 0, 1.55), "Head": (0, 0, 1.68)}
    for sign, side in ((1, "Left"), (-1, "Right")):
        for joint, (x, y, z) in {
            "UpLeg": (0.1, 0, 1),
            "Leg": (0.2, 0, 0.48),
            "Foot": (0.2, 0, 0.07),
            "ToeBase": (0.2, -0.15, 0),
            "Arm": (0.2, 0, 1.4),
            "ForeArm": (0.22, 0, 1.1),
            "Hand": (0.12, 0, 0.86),
        }.items():
            pose[side + joint] = (sign * x, y, z)
    return t, {k: np.tile(v, (len(t), 1)).astype(float) for k, v in pose.items()}


class JointTests(unittest.TestCase):
    def test_standing(self):
        t, q = stance()
        out = solve(t, q, 80)
        self.assertEqual(describe(out, 80)["closed_fraction"], 1)
        np.testing.assert_allclose(out["LeftGRF_N"][:, 2], 40 * G)
        np.testing.assert_allclose(out["LeftArm_N"][:, 2], 0.05 * 80 * G)
        np.testing.assert_allclose(out["LeftHand_N"][:, 2], 0.006 * 80 * G)

    def test_translating(self):
        t, q = stance()
        for v in q.values():
            v[:, 2] += 1.5 * t * t
        out = solve(t, q, 80)
        np.testing.assert_allclose(out["required_N"][20:-20, 2], 80 * (G + 3))
        np.testing.assert_allclose(out["work_residual_W"][20:-20], 0, atol=1e-8)

    def test_airborne_no_foot_wrench(self):
        t, q = stance()
        for v in q.values():
            v[:, 2] += 0.2
        out = solve(t, q, 80)
        np.testing.assert_allclose(out["LeftGRF_N"], 0)
        np.testing.assert_allclose(out["residual_N"][:, 2], 80 * G)
        self.assertFalse(describe(out, 80)["closed_at_impact"])

    def test_friction_and_yaw(self):
        feet = [np.tile([x, 0.0, 0.0], (2, 1)) for x in (0.2, -0.2)]
        force = np.array([[0.0, 0, 100], [100, 0, 100]])
        moment = np.array([[0.0, 0, 5], [0, 0, 200]])
        active = np.ones((2, 2), bool)
        left, right = _support(force, moment, feet, active, 0.7)
        np.testing.assert_allclose(
            left[0] + right[0], [[0, 0, 100], [70, 0, 100]], atol=1e-7
        )
        self.assertAlmostEqual(left[0][0, 1], 12.5)
        self.assertLess((left[1] + right[1])[1, 2], 1)
        np.testing.assert_allclose((left[1] + right[1])[0], moment[0])

    def test_external_head_impulse(self):
        t, q = stance()
        head = np.tile([0.0, 0, 0.02], (len(t), 1))
        out = solve(t, q, 80, club=(0.266, head, [(0, [0, 0, -1])]))
        self.assertAlmostEqual(np.trapezoid(out["required_N"][:, 2] - 80.266 * G, t), 1)
        self.assertAlmostEqual(
            np.trapezoid(out["LeftHand_N"][:, 2] - (80 * 0.006 + 0.133) * G, t), 0.5
        )

    def test_observed_plates_override(self):
        t, q = stance()
        plate = [np.zeros((len(t), 3)) for _ in range(3)]
        plate[0][:, 2] = 100
        out = solve(t, q, 80, plates=[plate, plate])
        np.testing.assert_allclose(out["residual_N"][:, 2], 80 * G - 200)
        np.testing.assert_allclose(out["RightGRF_N"][:, 2], 100)

    def test_bad_samples(self):
        t, q = stance()
        with self.assertRaises(ValueError):
            solve(t, q, -5)
        with self.assertRaises(ValueError):
            solve(t[::-1], q, 80)
        with self.assertRaisesRegex(ValueError, "clock_gap"):
            recording(
                dict(
                    time_s=np.delete(t, range(60, 70)), data=np.zeros((len(t) - 10, 63))
                ),
                0,
            )
        self.assertEqual(insole_comparison({}, 0, {})["status"], "missing_insole")

    def test_phase_diagnostic(self):
        t, _ = stance()

        def track(offset):
            return dict(time_s=t, hands_m=np.stack((t - offset, t * 0, t * 0), axis=1))

        timing = alignment(track(0.05), track(0))
        self.assertAlmostEqual(timing["crossing_lag_ms"], 50)
        self.assertAlmostEqual(timing["hands_error_cm"], 5)
        self.assertAlmostEqual(timing["shifted_hands_error_cm"], 0)

    @unittest.skipUnless(os.getenv("SHOT_BUNDLE"), "Supply exported scene root")
    def test_scene(self):
        t, q, kg, club = rig_motion(
            Path(os.environ["SHOT_BUNDLE"]) / "Fairway/Swing.usdc"
        )
        out = solve(t, q, kg, club=club)
        self.assertEqual(len(describe(out, kg)["impact_moments_Nm"]), 14)
        self.assertTrue(np.isfinite(out["required_N"]).all())
