"""Synthetic camera tests independent of the private video library."""

import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import numpy as np
from scipy.spatial.transform import Rotation

from vision.video_club_camera import fit_camera, fit_clip, fit_motion, project


def camera(yaw):
    right, up, toward = Rotation.from_euler(
        "yxz", [yaw, 11, -7], degrees=True
    ).as_matrix()
    return dict(right=right, up=up, toward=toward, scale=243.2, center=[671, 602])


def samples():
    rng = np.random.default_rng(482)
    xyz = rng.normal(0, 0.14, (7, 13, 3))
    xyz[:, :, 1] += np.array(
        [1.4, 1.4, 1.1, 1.1, 0.85, 0.85, 0.89, 0.89, 0.49, 0.49, 0.08, 0.08, 1.61]
    )
    uv = project(xyz, camera(35))
    obs = np.zeros((7, 33, 7))
    obs[:, :, [5, 6]] = 1.0
    obs[:, [11, 12, 13, 14, 15, 16, 23, 24, 25, 26, 27, 28], 3:5] = uv[:, :12]
    obs[:, 7:9, 3:5] = uv[:, 12:13]
    return xyz, obs


class TestVideoClubCamera(unittest.TestCase):
    def test_projection_includes_v_down_and_origin(self):
        basis = dict(right=[1, 0, 0], up=[0, 1, 0], scale=10, center=[700, 500])
        np.testing.assert_allclose(
            project([[0, 0, 1], [1, 1, 0]], basis), [[700, 500], [710, 490]]
        )

    def test_oblique_side_and_reverse_camera(self):
        world, _ = samples()
        x = world.reshape(-1, 3)
        for yaw in (-90, 19, 89, 171):
            expected = camera(yaw)
            fit = fit_camera(x, project(x, expected), np.ones(len(x)), 370)
            for field in ("right", "up", "toward", "center", "scale"):
                np.testing.assert_allclose(fit[field], expected[field], atol=1e-6)
            np.testing.assert_allclose(
                np.cross(fit["right"], fit["up"]), fit["toward"], atol=1e-8
            )

    def test_minimum_elevation_refits_only_low_views(self):
        x, _ = samples()
        x = x.reshape(-1, 3)
        high = camera(28)
        low = dict(high, up=-high["up"], toward=-high["toward"])
        for view in (high, low):
            xy = project(x, view)
            fit = fit_camera(x, xy, np.ones(len(x)), 350, min_elevation_deg=2)
            self.assertGreaterEqual(fit["toward"][1], np.sin(np.deg2rad(2)) - 1e-9)
            if view is high:
                np.testing.assert_allclose(fit["toward"], high["toward"], atol=1e-7)
            else:
                self.assertAlmostEqual(fit["toward"][1], np.sin(np.deg2rad(2)))
                np.testing.assert_allclose(
                    np.cross(fit["right"], fit["up"]), fit["toward"], atol=1e-8
                )
        with self.assertRaises(ValueError):
            fit_camera(x, xy, np.ones(len(x)), 350, min_elevation_deg=90)

    def test_noisy_and_dropped_pixels(self):
        x, _ = samples()
        x = x.reshape(-1, 3)
        uv = project(x, camera(-28))
        errors = uv.copy()
        errors[:3] += 600
        errors[4] = np.nan
        errors[5:10] -= 80
        w = np.ones(len(uv))
        w[5:10] = 0
        fit = fit_camera(x, errors, w, 375)
        self.assertLess(np.median(np.linalg.norm(project(x, fit) - uv, axis=1)), 2)

    def test_partial_support_and_missing_wrist(self):
        x, obs = samples()
        obs[1] = np.nan
        obs[3, 15, 5] = 0.01
        fit = fit_motion(x, obs, np.arange(7) * 2, 6)
        self.assertEqual(fit["samples"], 6)
        self.assertEqual(fit["wrist_samples"], 5)
        self.assertIsNone(fit["impact_wrist_px"])
        self.assertLess(fit["p90_px"], 1e-5)
        with self.assertRaises(ValueError):
            fit_motion(x, obs, np.arange(7)[::-1], 6)

    def test_source_frame_alignment_and_full_pixels(self):
        x, obs = samples()
        keys = np.arange(7) * 2
        with TemporaryDirectory() as d:
            path = Path(d) / "sample.npz"
            np.savez(path, obs=obs, frame=keys + 173, crop=[180, 20, 1000, 719])
            row = dict(source_start=173, frames=13, impact_key=8)
            with patch("vision.video_club_camera._points", return_value=x) as read:
                fit = fit_clip(row, "rig.usdc", path, 1280, 720)
            np.testing.assert_array_equal(read.call_args.args[1], keys)
            np.testing.assert_allclose(fit["center"], camera(35)["center"], atol=1e-5)
            self.assertLess(fit["impact_wrist_px"], 1e-5)
            self.assertEqual(fit["crop"], [180, 20, 1000, 719])
            with self.assertRaises(ValueError):
                fit_clip(dict(row, frames=12), "rig.usdc", path, 1280, 720)

    def test_reject_underdetermined_geometry(self):
        x, obs = samples()
        with self.assertRaises(ValueError):
            fit_camera(np.zeros((9, 3)), np.zeros((9, 2)), np.ones(9), 200)
        obs[:, :, 5] = 0
        with self.assertRaises(ValueError):
            fit_motion(x, obs, np.arange(7), 3)
