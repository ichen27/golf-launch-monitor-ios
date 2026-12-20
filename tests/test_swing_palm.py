"""Checks for the graphite seven-iron study's hand placement."""

import unittest

import numpy as np

from vision.swing_audit import palm_geometry, wrist_bend
from vision.swing_fingers import frame


class PalmChecks(unittest.TestCase):
    def test_both_wrists_are_behind_the_knuckles(self):
        hands = frame()
        roots, rays = palm_geometry(hands)
        np.testing.assert_allclose(np.linalg.norm(rays, axis=1), 1)
        for i, side in enumerate(("Left", "Right")):
            for digit in ("Index", "Middle", "Ring", "Little"):
                finger = side + digit
                base, knuckle = [
                    hands["xyz_m"][hands["names"].index(finger + label)]
                    for label in ("Base", "MCP")
                ]
                self.assertLess(roots[i, 1], base[1])
                self.assertLess(base[1], knuckle[1])
            self.assertGreater(rays[i, 1], 0)
            self.assertLess(rays[i, 2], 0)

    def test_bend_uses_elbow_to_wrist_and_excludes_thumb(self):
        hands = frame()
        ref, rays = palm_geometry(hands)
        hands["xyz_m"][hands["names"].index("RightThumbMCP")] = [3, 9, 8]
        sockets, directions = palm_geometry(hands)
        np.testing.assert_allclose(ref, sockets)
        np.testing.assert_allclose(rays, directions)
        forward = np.tile(directions[0], (3, 1))
        measured = wrist_bend(
            forward * np.array([[0.27], [-0.28], [0.30]]), forward, 1, 240
        )
        self.assertEqual(measured["over_90_keys"], 1)
        self.assertEqual(measured["max"]["key"], 1)
        self.assertAlmostEqual(measured["max"]["ms"], 0.0)
        self.assertAlmostEqual(measured["impact_deg"], 180.0, places=4)
        self.assertAlmostEqual(measured["finish_deg"], 0.0, places=4)

    def test_collapsed_palm_rejected(self):
        hands = frame()
        for digit in ("Index", "Middle", "Ring", "Little"):
            hands["xyz_m"][hands["names"].index("Left" + digit + "MCP")] = hands[
                "xyz_m"
            ][0]
        with self.assertRaisesRegex(ValueError, "Collapsed palm axis"):
            palm_geometry(hands)
