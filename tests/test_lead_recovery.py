import math
import unittest
from importlib.util import find_spec
from unittest.mock import patch

import numpy as np

from vision.lead_recovery import _track, recover, solve
from vision.scene import Camera


class LeadRecoveryTests(unittest.TestCase):
    def setUp(self):
        self.rest = [319.5, 269.5, 17]
        self.raw = dict(
            rest=self.rest, raw_detections=[[*self.rest, 3 / 240]], club_mps=34
        )
        angle = math.radians(58)
        eye = np.array([0.4, 1.9 * math.cos(angle), 1.9 * math.sin(angle)])
        self.camera = Camera(eye, np.array([0.4, 0, 0]), 760.0)
        self.meta = dict(
            height=eye[2] + 0.021335,
            tee=0,
            focal=760,
            k1=0,
            readout=0.003,
            exposure=0.0015,
        )

    def points(self, azimuth):
        theta, az = np.radians([16, azimuth])
        velocity = 54 * np.array(
            [
                math.cos(theta) * math.cos(az),
                math.cos(theta) * math.sin(az),
                math.sin(theta),
            ]
        )
        tracks = []
        for frame in range(4, 10):
            y = 269.5
            for _ in range(10):
                t = (frame - 3.4) / 240 + 0.003 * (y - 269.5) / 540
                xyz = velocity * t + np.array([0, 0, -4.903325 * t**2])
                x, y, _ = self.camera.project(xyz)
            tracks.append([frame, x, y])
        return np.array(tracks)

    def test_velocity_sign_and_rolling_scan(self):
        for direction in (-4, 3):
            solution = solve(3, self.rest, self.meta, self.points(direction))
            self.assertAlmostEqual(solution["speed_mps"], 54, delta=0.8)
            self.assertAlmostEqual(solution["azimuth_deg"], direction, delta=0.6)
            self.assertAlmostEqual(solution["elevation_deg"], 16, delta=0.6)
            self.assertAlmostEqual(
                solution["lead_recovery"]["impact_seconds"], 3.4 / 240, delta=0.0001
            )

    def test_insufficient_support_and_clutter(self):
        points = self.points(1)
        self.assertIsNone(_track(self.rest, points[:3]))
        self.assertIsNone(_track(self.rest, points[::-1]))
        self.assertIsNone(_track(self.rest, np.repeat(points, 60, axis=0)))
        points[2, 1:] -= [90, 0]
        self.assertEqual(len(_track(self.rest, points)), 5)

    def test_no_pixel_access_for_original_reading_or_no_rest(self):
        for raw in (
            {},
            dict(self.raw, speed_mps=52, elevation_deg=18, azimuth_deg=2),
            dict(self.raw, azimuth_deg=1),
        ):
            self.assertEqual(recover(None, raw), raw)

    @unittest.skipUnless(find_spec("cv2"), "OpenCV required for burst tracking")
    def test_blurred_ball_and_stationary_negative(self):
        frames = np.full((12, 540, 960), 30, np.uint8)
        with patch("vision.paired_native.load", return_value=(self.meta, frames)):
            self.assertEqual(recover(None, self.raw), self.raw)
            # A uniform motion streak, with optical properties distinct from
            # those of the paired renderer. No spin or club is synthesized.
            for j, x, y in self.points(1):
                v, u = np.ogrid[:540, :960]
                dist = np.maximum(0, abs(u - x + (v - y) * 0.17) - 10)
                frames[int(j)][dist**2 + (v - y + 0.17 * (u - x)) ** 2 <= 8**2] = 160
            row = recover(None, self.raw)
            self.assertAlmostEqual(row["speed_mps"], 54, delta=1.5)
            self.assertEqual(row["club_mps"], 34)
            self.assertNotIn("spin_rpm", row)
            self.assertNotIn("speed_mps", self.raw)
            self.meta["readout"] = 0.01
            with self.assertRaises(ValueError):
                recover(None, self.raw)
