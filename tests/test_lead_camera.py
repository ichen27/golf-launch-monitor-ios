"""Synthetic geometry, temporal supervision and access boundaries for Lead review."""

import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

from flight import RADIUS
from vision.lead_physics import camera, dataset
from vision.omni_stage import camera_transform

TIMES = (np.array(camera.TICKS) - 0.25) / 240
VISIBLE = np.ones((37, 2), bool)


def ball(t):
    return np.array([0.0, 0.0, RADIUS]) + max(0, t) * np.array([35, 0, 6])


def face(t):
    return np.array([25 * t - RADIUS, 0, RADIUS])


class LeadCamera(unittest.TestCase):
    def setUp(self):
        self.cam = camera.camera(np.random.default_rng(5), 0.0)

    def test_mount_guide_and_usd_projection(self):
        for close in (False, True):
            for seed in range(8):
                cam = camera.camera(np.random.default_rng(seed), 0.02, close=close)
                xyz = [0, 0, RADIUS + 0.02]
                x, y, d = camera.project(cam, xyz)
                if close:
                    self.assertTrue(
                        215 <= x <= 405 and 320 <= y <= 380 and 14 <= d <= 17.5
                    )
                else:
                    self.assertTrue(
                        240 <= x <= 420 and 200 <= y <= 365 and 7 <= d <= 16
                    )
                local = np.array([*xyz, 1]) @ np.linalg.inv(camera_transform(cam))
                np.testing.assert_allclose(
                    [x, y, d],
                    [479.5, 269.5, 0]
                    + np.array([local[0], -local[1], 2 * RADIUS])
                    * 360.38961669234845
                    / -local[2],
                )
                self.assertGreater(camera.project(cam, [0.1, 0, xyz[2]])[0], x)

    def test_row_times_and_subframe_contact(self):
        a = camera.labels(
            self.cam,
            TIMES,
            ball,
            face,
            readout_s=0.003,
            exposure_s=0.001,
            visible=VISIBLE,
        )
        b = camera.labels(
            self.cam,
            TIMES,
            [ball(t) for t in TIMES],
            [face(t) for t in TIMES],
            readout_s=0.003,
            exposure_s=0.001,
            visible=VISIBLE,
        )
        for exact, linear in zip(a, b, strict=True):
            for name in ("ball", "club"):
                row = exact[name + "_px"][1]
                expected_t = exact["time_s"] + 0.003 * (
                    np.clip((row + 0.5) / 540, 0, 1) - 0.5
                )
                self.assertAlmostEqual(exact[name + "_row_s"], expected_t, places=8)
                np.testing.assert_allclose(
                    linear[name + "_m"], exact[name + "_m"], atol=1e-8
                )
        self.assertFalse(a[12]["ball_target"] or a[12]["club_target"])
        self.assertFalse(a[0]["club_target"])
        self.assertTrue(a[11]["club_target"] and a[13]["ball_target"])

    def test_invalid_timestamps_and_offscreen(self):
        times = TIMES.copy()
        times[17] += 0.001
        with self.assertRaises(ValueError):
            camera.labels(self.cam, times, ball, face)
        with self.assertRaises(ValueError):
            camera.labels(self.cam, TIMES, ball, face, readout_s=0.005)
        with self.assertRaises(ValueError):
            camera.labels(self.cam, TIMES, ball, face, visible=np.ones((37, 2)))
        behind = np.array(self.cam["eye"]) - self.cam["matrix"][2]
        frames = camera.labels(self.cam, TIMES, ball, lambda t: behind, visible=VISIBLE)
        self.assertFalse(any(f["club_target"] or f["club_visible"] for f in frames))

    def test_unknown_occluded_contact_and_stationary(self):
        unknown = camera.labels(self.cam, TIMES, ball, face)
        self.assertIsNone(unknown[13]["ball_visible"])
        self.assertFalse(any(f["ball_target"] or f["club_target"] for f in unknown))
        check = VISIBLE.copy()
        check[13, 0] = False
        frames = camera.labels(
            self.cam,
            TIMES,
            ball,
            face,
            visible=check,
            first_contact_s=0.008,
            exposure_s=0.002,
        )
        self.assertFalse(frames[13]["ball_target"])
        self.assertFalse(frames[14]["ball_target"])
        miss = camera.labels(
            self.cam, TIMES, lambda t: ball(0), face, hit=False, visible=VISIBLE
        )
        self.assertFalse(any(f["ball_target"] for f in miss))
        self.assertTrue(any(f["club_target"] for f in miss))


class LeadReview(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.cam = camera.camera(np.random.default_rng(5), 0.0)
        self.frames = camera.labels(self.cam, TIMES, ball, face, visible=VISIBLE)
        self.image = np.zeros(dataset.SHAPE, np.uint8)

    def save(self, name, motion, split, value=1):
        self.image[0, 0, 0] = value
        return dataset.write_clip(
            self.root, name, motion, split, self.image, self.frames, self.cam
        )

    def test_pixels_are_isolated_from_answers_and_test_targets(self):
        path = self.save("one", "m1", "test")
        with self.assertRaisesRegex(ValueError, "Held-out"):
            dataset.review_targets(self.root, "one")
        with self.assertRaisesRegex(ValueError, "frozen"):
            dataset.review_score(self.root, "one", ball_px=[], club_px=[])
        (path.parent / "targets.json").write_text("{}")
        self.assertTrue(np.array_equal(dataset.pixels(self.root, "one"), self.image))
        with self.assertRaisesRegex(ValueError, "substituted Lead targets"):
            dataset.audit(self.root)
        with self.assertRaises(FileExistsError):
            self.save("one", "m1", "test")
        with self.assertRaises(ValueError):
            self.save("../escape", "m1", "train")

    def test_cross_split_duplicates_and_tampering(self):
        self.save("one", "m1", "train")
        self.save("two", "m1", "dev", 2)
        with self.assertRaisesRegex(ValueError, "crossed splits"):
            dataset.audit(self.root)

    def test_duplicate_copies_and_bad_pixels(self):
        path = self.save("one", "m1", "train")
        self.save("two", "m2", "test")
        with self.assertRaisesRegex(ValueError, "Repeated pixel"):
            dataset.audit(self.root)
        (path.parent / "pixels.npz").write_bytes(b"bad pixels")
        with self.assertRaisesRegex(ValueError, "substituted Lead pixels"):
            dataset.pixels(self.root, "one")

    def test_cannot_emit_stale_coordinates_or_masks(self):
        self.frames[11]["club_px"][0] += 5
        with self.assertRaisesRegex(ValueError, "projection"):
            self.save("one", "m1", "train")
        self.frames[11]["club_px"][0] -= 5
        self.frames[11]["club_visible"] = False
        with self.assertRaisesRegex(ValueError, "target"):
            self.save("one", "m1", "train")
        self.assertFalse((self.root / "one").exists())

    def test_temporal_score_uses_adjacent_valid_pairs_and_counts_misses(self):
        path = self.save("one", "m1", "dev")
        self.assertAlmostEqual(json.loads(path.read_text())["impact_tick"], 0.25)
        self.assertEqual(
            dataset.audit(self.root)["splits"], dict(train=0, dev=1, test=0)
        )
        bp, cp, moving, approach = dataset.review_targets(self.root, "one")
        self.assertEqual(bp.shape, (37, 3))
        self.assertEqual(cp.shape, (37, 2))
        actual = bp[:, :2] + [3, 4]
        actual[14] = np.nan
        cp[:] = np.nan
        report = dataset.review_score(self.root, "one", ball_px=actual, club_px=cp)
        self.assertEqual(report["ball"]["misses"], 1)
        self.assertEqual(report["ball"]["pairs"], moving.sum() - 3)
        self.assertAlmostEqual(report["ball"]["mean_error_px"], 5)
        self.assertAlmostEqual(report["ball"]["mean_velocity_error_px_s"], 0)
        self.assertEqual(report["club"]["misses"], approach.sum())
        self.assertIsNone(report["club"]["mean_velocity_error_px_s"])
