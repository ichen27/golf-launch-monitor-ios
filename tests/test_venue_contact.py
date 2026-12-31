"""Event timing and geometry checks for indoor ball return."""

import os
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision.venue_contact import (
    _MATERIALS,
    FPS,
    GRAVITY,
    IMPACT,
    _return_path,
    indoor_contact,
    rebound,
)


class IndoorTests(unittest.TestCase):
    def test_subframe_bounce_and_roll(self):
        for venue in ("Home", "Bay"):
            with self.subTest(venue=venue):
                start = 336.3
                surface = _MATERIALS[venue]
                samples, hits, rest = _return_path(
                    start,
                    np.array([2.0, -0.8, 1.02]),
                    np.array([36.0, 0.0, 12.0]),
                    np.array([-1.0, 0.0, 0.0]),
                    surface,
                    0.02,
                )
                v = 12 * surface["tangent_retained"]
                fall = (v + np.sqrt(v**2 + 2 * GRAVITY)) / GRAVITY
                self.assertAlmostEqual(hits[1]["tick"], start + fall * FPS)
                self.assertLess(hits[-1]["tick"], rest)
                self.assertEqual(len(samples), int(np.ceil(rest)) - 337 + 2)
                self.assertEqual(samples[-1], samples[-2])
                self.assertAlmostEqual(samples[-1][2], 0.02)
                self.assertTrue(np.all(np.diff(np.array(samples)[:, 0]) <= 0))
                for hit in hits:
                    self.assertLess(
                        np.linalg.norm(hit["after_mps"]),
                        np.linalg.norm(hit["before_mps"]),
                    )

    def test_outdoor_has_no_indoor_rebound(self):
        with self.assertRaises(ValueError):
            rebound(None, "Fairway")

    @unittest.skipUnless(
        os.environ.get("COUPLED_SCENES") and find_spec("pxr"),
        "Needs the private coupled release and USD",
    )
    def test_both_recorded_rooms(self):
        root = Path(os.environ["COUPLED_SCENES"])
        for venue in ("Bay", "Home"):
            with self.subTest(venue=venue):
                original = indoor_contact(root, venue)
                result = rebound(root, venue)
                points = np.asarray(result["positions_m"])
                self.assertTrue(np.allclose(points[: IMPACT + 1], points[0]))
                hit = result["contacts"][0]
                self.assertLess(hit["after_mps"][0], 0)
                self.assertGreater(hit["after_mps"][0], -2)
                self.assertAlmostEqual(points[-1, 2], result["floor_z_m"] + 0.021335)
                self.assertGreaterEqual(points[:, 2].min(), points[-1, 2] - 1e-8)
                self.assertTrue(np.array_equal(points[-1], points[-2]))
                if venue == "Home":
                    self.assertEqual(original["object"], "Side_rail")
                    self.assertLess(hit["tick"], original["tick"])
                    pad = result["changed_objects"][0]
                    self.assertEqual(hit["object"], pad["object"])
                    front = pad["center_m"][0] - pad["size_m"][0] / 2
                    self.assertAlmostEqual(hit["position_m"][0] + 0.021335, front)
                    self.assertLessEqual(points[:, 0].max() + 0.021335, front)
                else:
                    self.assertFalse(result["changed_objects"])
                    self.assertEqual(hit["object"], "Projected_fairway")
                    self.assertAlmostEqual(hit["tick"], original["tick"])
                    self.assertAlmostEqual(
                        (hit["tick"] - IMPACT) / FPS, 0.090, places=3
                    )
