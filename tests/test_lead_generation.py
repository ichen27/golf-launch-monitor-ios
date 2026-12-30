"""Tests for the path from raw attempts to split-safe sensor review."""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from tests.test_hybrid_experiment import example
from vision.hybrid import data
from vision.lead_physics import camera, features, fit, generate, local, scene, score


class Generation(unittest.TestCase):
    def test_no_future_fit_and_no_fabricated_spin(self):
        with tempfile.TemporaryDirectory() as tmp:
            paths = []
            for i in range(1, 11):
                p = Path(tmp) / f"{i}.json"
                sample = example(i)
                stroke = sample["strokes"][0]
                if i % 2:
                    stroke["club"] = "Driver"
                if i == 7:
                    stroke["measurement"]["reducedAccuracy"] = ["SpinRate"]
                p.write_text(json.dumps(sample))
                paths.append(p)
            rows, _ = data.load(paths)
        with patch.object(fit.trajectory, "fit", return_value={}) as flight:
            bundle = fit.fit(rows, "2025-11-08", dict.fromkeys(scene.HEADS, "combined"))
        self.assertEqual(len(flight.call_args.args[0]), 8)
        self.assertEqual(bundle["coverage"]["attempts"], 8)
        self.assertEqual(bundle["control"]["rows"], 7)
        self.assertEqual(bundle["partial"]["rows"], 8)
        for key in scene.HEADS:
            for mode in ("response", "speed", "control"):
                y = fit.launch(bundle, key, rows[0]["delivery"], mode=mode)
                self.assertTrue(np.isfinite(y).all())
        with self.assertRaisesRegex(ValueError, "new dates"):
            score.score(bundle, rows)
        with patch.object(score, "_joint", return_value=[]):
            replay = score.score(bundle, rows[-2:])
        self.assertEqual(
            replay["heads"]["tsi3"]["impact"]["response"]["overall"]["n"], 1
        )
        self.assertEqual(replay["coverage"]["attempts"], 2)
        with self.assertRaises(ValueError):
            fit.fit(rows, "2025-11-16", dict.fromkeys(scene.HEADS, "combined"))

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

    def test_proposals_ignore_unobservable_targets(self):
        rows = [[] for _ in camera.TICKS]
        rows[10] = [[10, 30, 50, 10] + [0] * 103]
        rows[16] = [[16, 65, 90, 8] + [0] * 103] * 2
        ball = np.tile([65, 90, 8], (37, 1))
        club = np.tile([30, 50], (37, 1))
        i = np.arange(37)
        result = features.coverage(rows, (ball, club, i == 16, i == 10))
        self.assertEqual((result["ball_matches"], result["club_matches"]), (1, 1))
        rows[16][0][3] = 0
        with self.assertRaises(ValueError):
            features.coverage(rows, (ball, club, i == 16, i == 10))

    def test_hash_guard(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "fit.json").write_text("{}")
            (root / "receipt.json").write_text(
                json.dumps(dict(schema=fit.SCHEMA, fit_sha256="changed"))
            )
            with self.assertRaises(ValueError):
                fit.restore(root)
