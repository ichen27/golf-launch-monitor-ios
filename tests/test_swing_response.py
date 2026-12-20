"""Check the reaction at impact, propagation and render time conventions."""

import unittest

import numpy as np

from vision.omni_swing_capture import frame_name, ticks
from vision.swing_response import SEGMENTS, response, segment_energy

EVENT = dict(
    pre_club_velocity_mps=[28.0, 1.0, -1.0],
    post_club_velocity_mps=[22.0, 0.75, -3.0],
    effective_mass_kg=0.266,
    post_club_j=0.5 * 0.266 * (22**2 + 0.75**2 + 9),
)


class ResponseTests(unittest.TestCase):
    def test_body_mass_and_rigid_translation(self):
        v = {k: np.array([1.0, 2.0, -3.0]) for a, b, *_ in SEGMENTS for k in (a, b)}
        self.assertAlmostEqual(sum(segment_energy(v, 78.0).values()), 0.5 * 78 * 14)
        with self.assertRaises(ValueError):
            segment_energy(v, 0.0)

    def test_free_recoil_to_grip(self):
        t = np.array([-0.001, 0, 1e-8, 0.002, 0.006, 0.01, 0.6])
        lag, offset = response(t, EVENT, 80.0, 3.0)
        np.testing.assert_array_equal(lag[:2], 0)
        np.testing.assert_array_equal(offset[:2], 0)
        self.assertTrue((np.diff(t - lag) > 0).all())
        np.testing.assert_allclose(offset[-1], 0, atol=1e-9)
        actual = (
            np.array(EVENT["pre_club_velocity_mps"]) * (1 - lag[2] / t[2])
            + offset[2, [0, 2, 1]] / t[2]
        )
        np.testing.assert_allclose(actual, EVENT["post_club_velocity_mps"], atol=2e-5)
        no_soil, _ = response(t, EVENT, 80.0)
        np.testing.assert_array_equal(lag[:4], no_soil[:4])
        self.assertGreater(lag[-1], no_soil[-1])
        with self.assertRaises(ValueError):
            response(t, EVENT, 80.0, 100.0)

    def test_dense_clock(self):
        frames = ticks(detail=True)
        self.assertTrue(set(ticks()).issubset(frames))
        self.assertEqual(len(set(map(frame_name, frames))), len(frames))
        self.assertIn(324.125, frames)
        self.assertEqual(frame_name(4.0), "004.png")
