import unittest
from unittest.mock import patch

import numpy as np

from vision.joint_strikes import CLUBS, START, report, rows, summarize
from vision.paired_contact import impact
from vision.shot_matrix import FACE_SLOTS, STRIKE_PROFILES, MatrixSwing, sample


class JointStrikesTests(unittest.TestCase):
    def test_frozen_control_and_strict_boundaries(self):
        legacy = sample("7i", "heel", START + 9)
        self.assertNotIn("strike_profile", legacy)
        np.testing.assert_allclose(
            legacy["shot"],
            [
                92.32062965597,
                22.05647888118,
                -2.19857027173,
                2783.70043645,
                0.84608138362,
            ],
        )
        events = [
            dict(club="7i", side=s, height=h)
            for s, h in [(-6, 4), (6, -4), (6.1, -4.1)]
        ]
        counts = summarize(events)
        self.assertEqual(counts["grid"], [[0, 0, 1], [0, 2, 0], [0, 0, 0]])
        self.assertEqual(counts["both"], 1)

    def test_coverage_and_reproducible_prefixes(self):
        results = report(900)
        self.assertEqual(results["original"]["both"], 0)
        self.assertGreater(results["challenge"]["both"], results["centered"]["both"])
        for p in STRIKE_PROFILES:
            test = results[p]
            self.assertTrue(all(v["both"] > 0 for v in test["by_club"].values()))
            self.assertTrue(np.all(np.array(test["grid"]) > 0))
            self.assertEqual(sum(map(sum, test["grid"])), 900)
            self.assertGreater(sum(test["rejected_proposals"].values()), 0)
            self.assertEqual(list(rows(9, START, p)), list(rows(27, START, p))[:9])

    def test_original_delivery_and_contact_solver_survive(self):
        with patch("vision.shot_matrix.impact", wraps=impact) as solve:
            for i, kind in enumerate(FACE_SLOTS):
                seed = START + i
                legacy = sample("Driver", kind, seed)
                control = solve.call_args.args
                for profile in STRIKE_PROFILES:
                    s = sample("Driver", kind, seed, strike_profile=profile)
                    self.assertEqual(s["source_kind"], kind)
                    self.assertEqual(s["kind"], "full")
                    for key in (
                        "seed",
                        "path",
                        "face",
                        "speed",
                        "attack",
                        "loft",
                        "length",
                    ):
                        self.assertEqual(s[key], legacy[key])
                    # Only the off-center effective head mass changes at impact.
                    candidate = solve.call_args.args
                    for j, original in enumerate(control):
                        if j != 2:
                            np.testing.assert_array_equal(candidate[j], original)
                    self.assertNotEqual(candidate[2].item(), control[2].item())
                    self.assertNotEqual(s["shot"], legacy["shot"])
                    foam = sample("Driver", kind, seed, True, strike_profile=profile)
                    for key in ("side", "height", "tee"):
                        self.assertEqual(s[key], foam[key])
                    self.assertNotEqual(s["shot"], foam["shot"])

    def test_face_ground_and_hosel_in_renderer_frame(self):
        for i, s in enumerate(rows(3 * len(CLUBS), START, "challenge")):
            if i % 2:
                s = sample(
                    s["club"],
                    s["source_kind"],
                    s["seed"],
                    True,
                    strike_profile="challenge",
                )
            swing = MatrixSwing(s)
            ball, _, point, basis, shaft = swing.pose(0)
            radius, x, h = (ball - point) @ basis * 1000
            np.testing.assert_allclose(
                [radius, x, h], [swing.radius * 1000, s["side"], s["height"]]
            )
            # Check support points on the actual proxy in world space.
            if swing.club == 0:
                self.assertLess((41 / 64) ** 2 + (x / 62) ** 2 + (h / 30) ** 2, 1)
                a = np.linspace(0, 2 * np.pi, 256)
                support = np.array(
                    [64 * np.cos(a) - 41, np.zeros_like(a), 30 * np.sin(a)]
                )
            else:
                self.assertLess(abs(x), 42.6 - 4 * (x / 45) ** 2)
                self.assertGreater(h, -6.6)
                self.assertLess(h, (34.6 if swing.club == 1 else 44.6) + x / 5)
                support = np.array([[-20], [0], [-10]])
            self.assertGreater((point[2] * 1000 + basis[2] @ support).min(), 0)
            base = (
                point
                - basis[:, 1] * (0.046 if swing.club == 0 else 0.041)
                - basis[:, 0] * 0.011
            )
            closest = base + shaft * np.clip((ball - base) @ shaft, 0, 0.066)
            self.assertGreater(np.linalg.norm(ball - closest), swing.radius + 0.0074)

    def test_invalid_requests_leave_specialties_separate(self):
        for kind in ("shank", "thin", "whiff", "top"):
            with self.assertRaises(ValueError):
                sample("7i", kind, START, strike_profile="challenge")
        for count, seed, profile in (
            (0, 1, None),
            (2, 7999999, "centered"),
            (1, 10000100, "challenge"),
            (1, 2, "unknown"),
        ):
            with self.assertRaises(ValueError):
                list(rows(count, seed, profile))
