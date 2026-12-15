import unittest

import numpy as np

from vision.rotation_limit import VIEW, angle_row, benchmark
from vision.scene import rotation, unit


class RotationLimitTests(unittest.TestCase):
    def test_projected_rate_matches_rotated_edge(self):
        edge = unit(np.array([-0.1, 1.0, 0.2]))
        omega = np.array([1.0, 2.0, -3.0])
        x = unit(np.cross(VIEW, edge))
        y = np.cross(VIEW, x)

        def angle(t):
            moved = rotation(unit(omega), t * np.linalg.norm(omega)) @ edge
            return np.arctan2(y @ moved, x @ moved)

        measured = (angle(1e-6) - angle(-1e-6)) / 2e-6
        self.assertAlmostEqual(angle_row(edge, VIEW) @ omega, measured)
        with self.assertRaises(ValueError):
            angle_row(VIEW, VIEW)

    def test_inverse_and_missing_component(self):
        report = benchmark(80)
        results = report["by_frame_angle_sd_deg"]
        for name in ("full_3d", "face_width_and_height_edges"):
            self.assertEqual(results[name]["0"]["mae_mm"], [0, 0])
            self.assertLess(results[name]["2"]["within_5mm_both"], 80)
        self.assertLess(results["face_width_edge"]["0"]["within_5mm_both"], 80)
