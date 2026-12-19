import unittest
from importlib.util import find_spec

import numpy as np

from vision.contrast import BurstCamera
from vision.iron_speed import fit_edges, measure


def synthetic(speed):
    """A pitched 18° rear camera looking at an iron tracing a tilted circle."""
    pitch, yaw, tilt, attack = np.radians([24, 18, 57, -3])
    up = np.array([0, np.cos(pitch), -np.sin(pitch)])
    horizontal = np.array([0, np.sin(pitch), np.cos(pitch)])
    forward = np.cos(yaw) * horizontal + np.sin(yaw) * np.array([1, 0, 0])
    camera = BurstCamera(690, np.stack([forward, np.cross(up, forward), up]), 0.9, 0)
    ball = np.array([479.5, 269.5])
    seconds = (np.arange(13) - 5.6) / 240
    distance = (camera.height_above_tee - 0.021335) / np.sin(pitch)
    axis = np.array([np.cos(attack), 0, np.sin(attack)])
    normal = np.cross(axis, np.cross([0, -np.cos(tilt), np.sin(tilt)], axis))
    normal /= np.linalg.norm(normal)
    angle = seconds[:, None] * (speed * 1609.344 / 3600) / 1.5
    center = 1.5 * normal + [-0.036, 0, 0]
    positions = center + 1.5 * (np.sin(angle) * axis - np.cos(angle) * normal)
    sensor = positions @ camera.rotation + [0, 0, distance]
    px = sensor[:, :2] / sensor[:, 2:] * [1380, -1380] + [959.5, 539.5]
    return camera, ball, seconds, px


class IronSpeedTests(unittest.TestCase):
    def test_preserves_new_speed(self):
        for speed in (68, 80, 92):
            c, b, t, px = synthetic(speed)
            found = fit_edges(c, b, np.c_[t, px, np.full(len(t), 0.03)][1:6])
            self.assertAlmostEqual(found["clubSpeed"], speed, delta=0.20)
            self.assertGreater(found["sensitivity_mph"], 1)

    def test_motion_and_timing_gates(self):
        c, b, t, px = synthetic(80)
        measurements = np.c_[t, px, np.full(len(t), 0.03)][1:6]
        with self.assertRaises(ValueError):
            fit_edges(c, b, measurements[::-1])
        with self.assertRaises(ValueError):
            fit_edges(c, b, np.c_[t, px, np.full(len(t), 0.03)])
        self.assertIsNone(fit_edges(c, b, measurements[:3])["clubSpeed"])
        measurements[2, 1] += 100
        self.assertIsNone(fit_edges(c, b, measurements)["clubSpeed"])
        measurements[:, 3] = 0
        self.assertEqual(fit_edges(c, b, measurements)["reason"], "insufficient motion")

    @unittest.skipUnless(find_spec("cv2"), "requires vision dependencies")
    def test_timed_cavity_and_stationary_glints(self):
        c, b, t, px = synthetic(78)
        origin = np.array([500, 240])
        gray = np.full((len(t), 530, 940), 141, "uint8")
        gray[:, 230:235, 380:400] = 234
        self.assertIsNone(measure(c, b, gray, t, origin)["clubSpeed"])
        for i, (x, y) in enumerate(np.rint(px - origin).astype(int)):
            if t[i] < 0:
                for offset in (-11, 11):
                    gray[i, y - 2 : y + 3, x + offset - 4 : x + offset + 5] = 253
        result = measure(c, b, gray, t, origin)
        self.assertEqual(result["paired"], 5)
        self.assertAlmostEqual(result["clubSpeed"], 78, delta=0.75)

    def test_bad_calibration_or_frames(self):
        c, b, t, _ = synthetic(80)
        with self.assertRaises(ValueError):
            measure(c, b, np.zeros((len(t), 60, 60)), t, [0, 0])
        c = BurstCamera(c.focal, c.rotation, c.height_above_tee, 0.001)
        with self.assertRaisesRegex(ValueError, "mid-scan"):
            measure(c, b, np.zeros((len(t), 60, 60), "uint8"), t, [0, 0])
