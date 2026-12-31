"""Tests for the path from raw attempts to split-safe sensor review."""

import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision.lead_physics import camera, fit, generate, local, scene


class Generation(unittest.TestCase):
    def test_plan_keeps_family_and_practice_together(self):
        rows = [
            dict(
                id=f"s{j:02d}_{i}",
                club=c,
                tee_m=0.02 if j == 0 else 0.0,
                venues=["Range", "Fairway", "Home", "Bay"],
            )
            for j, c in ((0, "Driver"), (6, "7i"))
            for i in range(4)
        ]
        cases = list(generate.cases(rows, 2, 2930, True))
        self.assertEqual(len(cases), 32)
        self.assertEqual(len({c["clip_id"] for c in cases}), 32)
        self.assertEqual(sum(c["hit"] for c in cases), 24)
        self.assertEqual(len({c["venue"] for c in cases}), 4)
        self.assertEqual(len({(c["motion_id"], c["split"]) for c in cases}), 8)
        for c in cases:
            self.assertEqual(c["diagnostic"], c["venue"] == "Home")
            self.assertEqual(c["camera"]["view"], "lead")
        with self.assertRaises(ValueError):
            list(scene.plan(rows[:-1]))

    def test_pose_and_sensor_projection(self):
        rng = np.random.default_rng(215)
        origin = np.array([0.025, -0.79, 0])
        for close in (False, True):
            cam = camera.camera(rng, 0.01, close=close)
            lens = local.lens(cam, origin)
            for p in ([0, 0, 0.031335], [0.1, 0.06, 0.08], [0.01, -0.09, 0.14]):
                x, y, z, w = lens @ np.r_[origin + scene.SIGN * p, 1]
                self.assertTrue(-w < z < w)
                np.testing.assert_allclose(
                    [(1 + x / w) * 480 - 0.5, (1 - y / w) * 270 - 0.5],
                    camera.project(cam, p)[:2],
                )

    def test_subframe_bounce_and_clock_guard(self):
        path = dict(
            times_s=[0, 1 / 240],
            positions_m=[[0, 0, 0.03], [0, 0, 0.026]],
            events=[dict(time_s=0.002, position_m=[0, 0, 0.021335])],
        )
        times, points = scene._motion_keyframes(path)
        self.assertEqual(times[1], 0.002)
        self.assertEqual(points[1, 2], 0.021335)
        with self.assertRaises(ValueError):
            scene.delivery(dict(delivery=dict(fps=30)))

    def test_hash_guard(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "fit.json").write_text("{}")
            (root / "receipt.json").write_text(
                json.dumps(dict(schema=fit.SCHEMA, fit_sha256="changed"))
            )
            with self.assertRaises(ValueError):
                fit.restore(root)
