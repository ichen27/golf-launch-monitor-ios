"""Regression and limiting cases for the prescribed-grip shaft experiment."""

import unittest
from dataclasses import replace

import numpy as np
from scipy.spatial.transform import Rotation

from grip_study import EXAMPLES, compare, replay, synthetic


class GripTests(unittest.TestCase):
    def setUp(self):
        self.club = EXAMPLES["Driver"]
        self.samples = synthetic("Driver")

    def test_vertical_shaft_with_uniform_grip_velocity(self):
        t = self.samples[:15, 0]
        motion = np.tile([1, -2, 0.4], (len(t), 1))
        q = np.tile([0, 0, 0, 1], (len(t), 1))
        trace = replay(np.column_stack((t, t[:, None] * motion, q)), self.club)
        for model in ("rigid", "flexible"):
            expected = t[:, None] * motion - [0, 0, self.club.length_m]
            np.testing.assert_allclose(trace[model]["position_m"], expected, atol=1e-10)
            np.testing.assert_allclose(trace[model]["velocity_m_s"], motion, atol=1e-10)
        np.testing.assert_allclose(trace["strain_j"], 0, atol=1e-9)

    def test_3d_frame_and_rotational_velocity(self):
        t = self.samples[:20, 0]
        r = Rotation.from_euler("z", 0.74) * Rotation.from_euler("y", -10 * t)
        motion = np.column_stack((t, np.zeros((len(t), 3)), r.as_quat()))
        out = replay(motion, self.club)
        expected = r.apply([10 * self.club.length_m, 0, 0])
        np.testing.assert_allclose(out["rigid"]["velocity_m_s"], expected, atol=1e-8)
        for model in ("rigid", "flexible"):
            head = out[model]
            axis = Rotation.from_quat(head["orientation_xyzw"]).apply(
                [0, 0, -self.club.length_m]
            )
            np.testing.assert_allclose(head["position_m"], axis, atol=1e-7)
            # A constant length makes the velocity perpendicular to the shaft.
            np.testing.assert_allclose(
                np.sum(head["velocity_m_s"] * axis, axis=1), 0, atol=1e-6
            )

    def test_stationary_grip_work_balance(self):
        # Fixed horizontal grip starts unloaded. Gravity excites the bending mode.
        motion = self.samples.copy()
        motion[:, 1:4] = 0
        motion[:, 4:] = Rotation.from_euler("y", 90, degrees=True).as_quat()
        for damping in (0, 0.12):
            out = replay(motion, replace(self.club, damping_ratio=damping))
            head = out["flexible"]
            energy = out["strain_j"] + self.club.head_kg * (
                np.sum(head["velocity_m_s"] ** 2, axis=1) / 2
                + 9.80665 * head["position_m"][:, 2]
            )
            if damping:
                self.assertLess(energy[-1], energy[0])
                self.assertLessEqual(np.max(np.diff(energy)), 1e-8)
            else:
                np.testing.assert_allclose(energy, energy[0], atol=1e-8)

    def test_same_path_stiff_limit(self):
        # Start vertically so gravity does not inject an initial transient.
        motion = self.samples[:30].copy()
        motion[:, 1:4] = 0
        motion[:, 1] = 25 * motion[:, 0] ** 2
        motion[:, 4:] = [0, 0, 0, 1]
        normal = replay(motion, self.club)
        stiff = replay(motion, replace(self.club, frequency_hz=90))
        for key in ("position_m", "velocity_m_s"):
            np.testing.assert_array_equal(normal["rigid"][key], stiff["rigid"][key])
            rigid = stiff["rigid"][key]
            self.assertLess(
                np.linalg.norm(stiff["flexible"][key] - rigid),
                0.1 * np.linalg.norm(normal["flexible"][key] - rigid),
            )

    def test_time_step_convergence(self):
        a = replay(self.samples, self.club)
        b = replay(self.samples, self.club, max_step=0.001)
        np.testing.assert_allclose(
            a["flexible"]["position_m"], b["flexible"]["position_m"], atol=1e-6
        )
        np.testing.assert_allclose(
            a["flexible"]["velocity_m_s"], b["flexible"]["velocity_m_s"], atol=1e-4
        )

    def test_iron_signs_and_separation(self):
        pair = compare(synthetic("7 Iron"), EXAMPLES["7 Iron"])
        self.assertAlmostEqual(pair["rigid"]["dynamic_loft_deg"], 21)
        self.assertLess(pair["rigid"]["attack_deg"], 0)
        self.assertGreater(pair["peak_strain_j"], 0)
        self.assertGreater(pair["final_offset_mm"], 1)

    def test_invalid_motion_or_club(self):
        for idx, value in [((1, 0), 0), ((1, 1), np.nan), ((0, 5), 42)]:
            bad = self.samples.copy()
            bad[idx] = value
            with self.assertRaises(ValueError):
                replay(bad, self.club)
        with self.assertRaises(ValueError):
            replay(self.samples[:3], self.club)
        with self.assertRaises(ValueError):
            replace(self.club, frequency_hz=-1)
