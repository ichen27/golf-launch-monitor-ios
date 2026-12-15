import unittest

import numpy as np

from vision.strike_location import ambiguity, compare


class StrikeLocationTests(unittest.TestCase):
    def test_identical_launch_can_hide_opposing_strikes(self):
        a, b = ambiguity()["examples"]
        np.testing.assert_allclose(
            a["ball_velocity_mps"], b["ball_velocity_mps"], atol=1e-6
        )
        np.testing.assert_allclose(
            np.subtract(b["offset_mm"], a["offset_mm"]), [30, 14]
        )
        self.assertGreater(abs(a["rpm"] - b["rpm"]), 1000)

    def test_later_date_and_coverage(self):
        random = np.random.default_rng(57)
        x = random.normal(size=(36, 6)) * [5, 2, 1, 4, 2, 2] + [112, 18, 0, 84, -3, 0]
        y = random.normal(size=(36, 2)) * [10, 6]
        days = np.repeat(["2024-01-10", "2024-02-12"], 18)
        test = x[:4].copy()
        test[1, 3:] = np.nan
        test[2, :] = np.nan
        labels = np.array([[0.0, 0.0], [12.0, -4.0], [1.0, 2.0], [np.nan, np.nan]])
        with self.assertRaises(ValueError):
            compare(x, y, days, test, labels, "2024-02-12")
        report = compare(x, y, days, test, labels, "2024-03-05")
        self.assertEqual(report["references"], 3)
        self.assertEqual(report["launch_reads"], 3)
        self.assertEqual(report["motion_reads"], 2)
        self.assertEqual(report["results"]["selected"]["motion"]["n"], 1)
        self.assertEqual(report["results"]["selected"]["fallback"]["n"], 2)
        self.assertEqual(report["results"]["center"]["fallback"]["mae_mm"], [6, 2])
        self.assertEqual(report["results"]["center"]["fallback"]["within_5mm_both"], 1)
