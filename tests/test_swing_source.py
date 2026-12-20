"""Synthetic trajectory checks for the private body-reference extractor."""

import tempfile
import unittest
from pathlib import Path

import numpy as np
from scipy.spatial.transform import Rotation

from vision.swing_source import normalize, prepare


def sample():
    t = np.arange(-160, 131) / 100.0
    p = np.zeros((len(t), 21, 3))
    p[:, :, 1] = 0.02 * np.arange(21) + 0.9
    p[:, [3, 6]] = [[-0.20, 0.083, 0.0], [0.20, 0.083, 0.0]]
    p[:, [16, 20], 0] = np.interp(t, [-1.2, -0.30, 0.04, 0.38], [0.0, -0.5, 0.0, 0.5])[
        :, None
    ]
    p[:, [16, 20], 1] = (0.8 + 0.65 * np.exp(-(((t + 0.27) / 0.16) ** 2)))[:, None]
    return t, p


class SourceTests(unittest.TestCase):
    def test_single_clock_joint_map_and_inferred_toes(self):
        result = normalize(*sample())
        xyz = result["xyz"]
        self.assertEqual(xyz.shape, (593, 21, 3))
        self.assertTrue(np.isfinite(xyz).all())
        np.testing.assert_allclose(np.diff(result["t"]), 1 / 240)
        self.assertAlmostEqual(result["t"][324], 0)
        self.assertAlmostEqual(result["hand_offset_s"], 0.04)
        self.assertAlmostEqual(result["top_s"], -0.31)
        np.testing.assert_allclose(xyz[0, [6, 7, 10, 11], 1], [1.26, 1.28, 1.18, 1.20])
        np.testing.assert_allclose(xyz[0, 16], [0.2, 0, 0.155], atol=1e-8)
        np.testing.assert_allclose(xyz[0, 20], [-0.2, 0, 0.155], atol=1e-8)

    def test_stance_alignment_removes_camera_yaw_and_translation(self):
        t, p = sample()
        rotated = p @ Rotation.from_euler("y", 0.8).as_matrix() + [1.7, -0.9, 0.2]
        a = normalize(t, p)
        b = normalize(t, rotated)
        np.testing.assert_allclose(a["xyz"], b["xyz"], atol=1e-8)
        self.assertAlmostEqual(a["hand_offset_s"], b["hand_offset_s"])

    def test_rejects_incomplete_or_ambiguous_motion(self):
        t, p = sample()
        keep = np.abs(t + 0.12) > 0.04
        for times, joints in (
            (t[::-1], p),
            (t, p[:, :-1]),
            (t[50:], p[50:]),
            (t, p * 100),
            (t[keep], p[keep]),
            (t, p * np.nan),
        ):
            with self.assertRaises(ValueError):
                normalize(times, joints)
        p[:, [16, 20], 1] = 0.80
        with self.assertRaisesRegex(ValueError, "apex"):
            normalize(t, p)
        p[:, [16, 20], 0] = 0.0
        with self.assertRaisesRegex(ValueError, "crossing"):
            normalize(t, p)

    def test_only_body_channels_written_without_overwriting_inputs(self):
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "input.npz"
            dest = Path(tmp) / "poses.npz"
            t, p = sample()
            np.savez(src, time_s=t, joints_m=p, extra="omit")
            prepare(src, dest)
            with np.load(dest, allow_pickle=False) as archive:
                self.assertEqual(
                    set(archive.files), {"t", "xyz", "top_s", "hand_offset_s"}
                )
            with self.assertRaises(FileExistsError):
                prepare(src, src)
