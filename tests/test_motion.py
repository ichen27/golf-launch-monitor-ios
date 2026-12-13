import importlib.util
import unittest
from pathlib import Path

import numpy as np

from flight import RADIUS
from vision.impact import MASS, Delivery, collide
from vision.motion_score import score


class DeliveryTests(unittest.TestCase):
    def test_collision(self):
        n = np.array([1.0, 0.0, 0.0])
        incoming = n * 40
        v, w, after = collide(incoming, n, 0.2, 0.8, 0.1)
        np.testing.assert_allclose(w, 0.0)
        np.testing.assert_allclose(v * MASS + 0.2 * after, 0.2 * incoming)
        self.assertAlmostEqual((v - after) @ n, 32)
        with self.assertRaises(ValueError):
            collide(-incoming, n, 0.2, 0.8, 0.1)
        for f in [0.05, 0.3]:
            v, w, after = collide(np.array([40.0, 0.0, -18.0]), n, 0.2, 0.75, f)
            self.assertLessEqual(abs(v[2]), f * v[0] + 1e-8)
            self.assertLess(w[1], 0)
            self.assertAlmostEqual(w @ v, 0, places=8)

    def test_head_center_derivative_and_contact(self):
        for seed in range(10):
            s = Delivery(seed)
            b, _, p, face, _ = s.pose(0)
            np.testing.assert_allclose(p + RADIUS * face[:, 0], b, atol=1e-9)
            np.testing.assert_allclose(
                (s.center - s.head(-1e-7)[0]) / 1e-7, s.velocity, atol=0.0002
            )
            np.testing.assert_allclose(s.pose(-0.01)[0], b)
            np.testing.assert_allclose(
                s.pose(0.002)[1].T @ s.pose(0.002)[1], np.eye(3), atol=1e-8
            )

    def test_no_reads_and_late_windows(self):
        goal = dict(
            indoor=False, club=[80, 1, 2], spin=[3000, 4], impact=8.1, idle=False
        )
        key = {"000-45": goal, "001-45": goal, "002-45": dict(goal, idle=True)}
        blank = dict(club=None, spin=None)
        pred = {
            "000-45": dict(club=[81, 0, 1], spin=[3100, 7], last=7),
            "001-45": blank,
            "002-45": blank,
        }
        result = score(key, pred)["45"]
        self.assertEqual(
            (result["strikes"], result["all_passed"], result["idle"]), (2, 1, 1)
        )
        self.assertEqual(result["club"]["mae"], [1, 1, 1])
        self.assertIsNone(result["first_window"]["mae"])
        with self.assertRaises(ValueError):
            score(key, {})
        pred["000-45"]["last"] = 8
        with self.assertRaises(ValueError):
            score(key, pred)

    def test_report_consistency(self):
        import json

        folder = Path(__file__).resolve().parents[1] / "examples" / "motion"
        report = json.loads((folder / "results.json").read_text())
        for view in ["30", "45", "45-high"]:
            r = report[view]
            self.assertEqual(r["strikes"], 54)
            self.assertEqual(r["idle"], 6)
            for key in ["club", "spin", "first_window"]:
                self.assertLessEqual(r[key]["passed"], r[key]["reads"])
                self.assertLessEqual(r[key]["reads"], r["strikes"])
                self.assertEqual(
                    r[key]["passed"],
                    sum(
                        report[f"{view}/{side}"][key]["passed"]
                        for side in ("indoor", "outdoor")
                    ),
                )
                if key != "first_window":
                    self.assertLessEqual(r["all_passed"], r[key]["passed"])


@unittest.skipUnless(
    all(importlib.util.find_spec(k) for k in ("cv2", "moderngl", "torch")),
    "Optional vision stack",
)
class OpticalTests(unittest.TestCase):
    def test_veto(self):
        from vision.motion_infer import anchored, consensus

        self.assertIsNone(anchored(None, [9200, 0]))
        self.assertIsNone(anchored([4300, 0], [9200, 0]))
        self.assertEqual(anchored([4300, 0], [4400, 3]), [4400, 3])

        self.assertIsNone(consensus([]))
        votes = [[9300, 0, 0.81], [9200, 0, 0.85], [9300, -3, 0.93]]
        self.assertEqual(consensus(votes), [9300, 0])
        self.assertIsNone(consensus(votes + [[4500, 0, 0.65]]))
        self.assertIsNone(consensus([[4400, 6, 0.95]]))
        self.assertIsNone(consensus([[4400, 6, 0.95], [4400, -18, 0.93]]))

    def test_stationary_and_blank(self):
        from vision.clubnet import features
        from vision.spin import evidence

        pose = [45, 0.30, 2.5]
        self.assertIsNone(
            features(
                np.zeros((5, 2)),
                np.ones(5),
                np.arange(5) / 240,
                np.ones(2),
                np.ones(2),
                pose,
                240,
            )
        )
        self.assertIsNone(
            evidence(
                np.zeros((7, 112, 112), np.uint8),
                np.arange(7) / 240,
                np.tile([900, 600, 28, 55, 55], (7, 1)),
                [0, 15],
                pose,
                240,
                2,
            )
        )

    def test_known_rotation_from_pixels(self):
        from vision.motion_data import spin_burst
        from vision.scene import Renderer
        from vision.spin import evidence

        pose = (45, 0.30, 2.5)
        delivery = Delivery(420001)
        burst = spin_burst(
            Renderer(112, 112, True),
            delivery,
            420001,
            pose,
            240,
            True,
            0.0002,
            np.random.default_rng(420002),
            4,
            3,
        )
        frames, times, track, angles = (
            burst[k] for k in ("images", "times", "track", "angles")
        )
        peaks, _ = evidence(frames, times, track, angles, pose, 240, 4)
        self.assertTrue(np.all(abs(peaks[0] - delivery.spin) <= [300, 5]))
        self.assertIsNone(evidence(frames, times[::-1], track, angles, pose, 240, 4))
        self.assertIsNone(evidence(frames, times, track * np.nan, angles, pose, 240, 4))

    def test_texture_and_crop(self):
        from vision.motion_data import camera
        from vision.scene import Renderer

        s = Delivery(44)
        cam = camera((45, 0.3, 2.5), 1, 240)
        full = Renderer(960, 540, True)
        frame, _ = full.frame(cam, s, 0.004, True, 3, 0.0002, 5, marking=3)
        x, y = np.round(cam.project(s.pose(0.004)[0])[:2] - 56).astype(int)
        crop = Renderer(112, 112, True)
        sample, _ = crop.frame(
            cam, s, 0.004, True, 3, 0.0002, 5, crop=(x, y), marking=3
        )
        plain, _ = crop.frame(cam, s, 0.004, True, 3, 0.0002, 5, crop=(x, y), marking=1)
        self.assertLess(
            np.mean(abs(frame[y : y + 112, x : x + 112].astype(float) - sample)), 1
        )
        self.assertGreater(np.max(abs(plain.astype(float) - sample)), 50)
