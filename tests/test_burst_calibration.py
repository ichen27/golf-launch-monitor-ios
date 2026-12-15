import unittest
from importlib.util import find_spec

import numpy as np

from flight import RADIUS
from vision.burst_calibration import align_screen, ball_height
from vision.contrast import BurstCamera


def camera(yaw=0):
    pitch = np.radians(20)
    front = np.array([0, np.sin(pitch), np.cos(pitch)])
    up = np.array([0, np.cos(pitch), -np.sin(pitch)])
    heading = np.radians(yaw)
    target = front * np.cos(heading) + np.array([np.sin(heading), 0, 0])
    return BurstCamera(700, np.array([target, np.cross(up, target), up]), 0.9, 0.002)


class BurstCalibrationTests(unittest.TestCase):
    @unittest.skipUnless(find_spec("cv2"), "Requires vision dependencies")
    def test_level_screen_corrects_yaw_without_altering_timing(self):
        original = camera(-7)
        image = np.zeros((540, 960, 3), np.uint8)
        image[:252] = 190
        image[:245, 300:550] = 255
        image[:, 410:455] = 0
        aligned = align_screen(original, image, (135, 257), (815, 248))
        np.testing.assert_allclose(aligned.rotation, camera().rotation, atol=1e-6)
        self.assertGreater(aligned.rotation[0] @ original.rotation[1], 0)
        self.assertEqual(aligned.readout, original.readout)
        self.assertEqual(aligned.height_above_tee, original.height_above_tee)
        with self.assertRaises(ValueError):
            align_screen(original, image, (115, 415), (815, 415))
        with self.assertRaises(ValueError):
            align_screen(original, image, (115, 250), (815, 539))

    def test_known_ball_geometry(self):
        cam = camera()
        photo = np.zeros((1080, 1920, 3), np.uint8)
        y, x = np.mgrid[500:580, 920:1000]
        radius = 15
        luminance = 220 * np.clip(radius + 0.5 - np.hypot(x - 959.5, y - 539.5), 0, 1)
        photo[500:580, 920:1000] = luminance[:, :, None]
        corrected, center = ball_height(cam, [photo, photo], (479, 269))
        np.testing.assert_allclose(center, [479.5, 269.5], atol=0.1)
        distance = RADIUS * np.hypot(2 * cam.focal, radius) / radius
        height = RADIUS + distance * np.sin(np.radians(20))
        self.assertAlmostEqual(corrected.height_above_tee, height, delta=0.01)
        np.testing.assert_array_equal(corrected.rotation, cam.rotation)
        self.assertEqual(cam.height_above_tee, 0.9)

    def test_rejects_missing_ball_and_invalid_windows(self):
        frame = np.zeros((1080, 1920, 3), np.uint8)
        for frames, point in [
            ([], (500, 300)),
            ([frame], (0, 0)),
            ([frame], (500, 300)),
            ([frame[::2, ::2]], (500, 300)),
        ]:
            with self.assertRaises(ValueError):
                ball_height(camera(), frames, point)
