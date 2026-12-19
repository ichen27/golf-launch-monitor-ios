import json
import unittest
from importlib.util import find_spec
from unittest.mock import patch

import numpy as np

from vision.phone_response import _decode, apply_response, fit_response, measure

CENTER = (110, 127)


def disk(ball=(201, 198, 207), turf=(84, 110, 71)):
    x, y = CENTER
    v, u = np.ogrid[:256, :256]
    image = np.empty((256, 256, 3), dtype="u1")
    image[:] = turf
    image[(u - x) ** 2 + (v - y) ** 2 <= 11**2] = ball
    return image


@unittest.skipUnless(find_spec("cv2"), "OpenCV unavailable")
class ResponseTest(unittest.TestCase):
    def test_native_scale_sharpness_and_noise(self):
        import cv2

        image = disk()
        rng = np.random.default_rng(3)
        frames = []
        for i in range(8):
            noise = rng.normal(0, 2, (256, 256, 1))
            frames.append(
                np.rint(image.astype(float) + noise + (-1) ** i * 3).astype("u1")
            )
        stats = measure(iter(frames), CENTER)
        self.assertAlmostEqual(stats["noise_sigma"], 2, delta=0.2)
        self.assertAlmostEqual(stats["alternating_luma"], 3, delta=0.2)
        self.assertAlmostEqual(stats["radius_px"], 11, delta=0.5)
        self.assertLess(stats["noise_correlation"], 0.1)
        np.testing.assert_allclose(stats["background_rgb"], [84, 110, 71], atol=0.6)
        np.testing.assert_allclose(stats["ball_rgb"], [201, 198, 207], atol=1)
        soft = cv2.GaussianBlur(image, (0, 0), 1.8)
        self.assertGreater(
            measure([soft] * 3, CENTER)["edge_width_px"], stats["edge_width_px"] + 1
        )

    def test_response_moves_toward_target_without_changing_geometry(self):
        import cv2

        sharp = disk()
        target_frame = cv2.GaussianBlur(
            disk((220, 219, 210), (128, 140, 90)), (0, 0), 1.4
        )
        target = measure([target_frame] * 5, CENTER)
        profile = json.loads(
            json.dumps(fit_response(sharp, CENTER, target), allow_nan=False)
        )
        self.assertGreater(profile["blur_sigma_px"], 1.0)
        out = apply_response(sharp, profile, seed=11, frame=3)
        stats = measure([out] * 3, CENTER)
        self.assertAlmostEqual(
            stats["edge_width_px"], target["edge_width_px"], delta=0.22
        )
        self.assertAlmostEqual(stats["radius_px"], target["radius_px"], delta=0.3)
        np.testing.assert_allclose(stats["ball_rgb"], target["ball_rgb"], atol=1)
        np.testing.assert_allclose(
            stats["background_rgb"], target["background_rgb"], atol=1
        )
        np.testing.assert_array_equal(sharp, disk())

    def test_common_flicker_and_grain_use_sensor_tick(self):
        image = disk()
        target = measure([image] * 4, CENTER)
        target.update(noise_sigma=2.8, noise_correlation=0.6, alternating_luma=4.0)
        profile = fit_response(image, CENTER, target)
        frames = [apply_response(image, profile, seed=12, frame=i) for i in range(8)]
        stats = measure(frames, CENTER)
        self.assertAlmostEqual(stats["noise_sigma"], 2.8, delta=0.35)
        self.assertAlmostEqual(stats["noise_correlation"], 0.6, delta=0.14)
        self.assertAlmostEqual(stats["alternating_luma"], 4.0, delta=0.3)
        np.testing.assert_array_equal(
            frames[5], apply_response(image, profile, seed=12, frame=5)
        )
        self.assertFalse(np.array_equal(frames[0], frames[2]))
        self.assertFalse(
            np.array_equal(frames[0], apply_response(image, profile, seed=88, frame=0))
        )
        self.assertEqual(frames[0].dtype, np.uint8)
        past = apply_response(image, profile, seed=12, frame=-1)
        self.assertFalse(np.array_equal(past, frames[1]))
        with self.assertRaises(ValueError):
            apply_response(image, profile, seed=12, frame=0.125)

    def test_fit_bounded_detail_once_when_the_render_is_soft(self):
        import cv2

        image = disk()
        target = measure([image] * 3, CENTER)
        soft = cv2.GaussianBlur(image, (0, 0), 1.4)
        profile = fit_response(soft, CENTER, target)
        self.assertGreater(profile["detail_gain"], 0)
        enhanced = apply_response(soft, profile, seed=3, frame=7)
        self.assertLessEqual(np.abs(enhanced.astype(int) - soft).max(), 12)
        self.assertLess(
            measure([enhanced] * 3, CENTER)["edge_width_px"],
            measure([soft] * 3, CENTER)["edge_width_px"],
        )
        with self.assertRaises(ValueError):
            apply_response(soft, dict(profile, detail_gain=2), seed=3, frame=7)

    def test_no_fabricated_ball_and_no_deconvolution(self):
        import cv2

        image = disk()
        target = measure([image] * 3, CENTER)
        soft = cv2.GaussianBlur(image, (0, 0), 2)
        profile = fit_response(soft, CENTER, target)
        self.assertEqual(profile["blur_sigma_px"], 0)
        empty = np.zeros_like(soft)
        result = apply_response(empty, profile, seed=3, frame=20)
        np.testing.assert_array_equal(result, empty)
        with self.assertRaises(ValueError):
            fit_response(empty, CENTER, target)
        with self.assertRaises(ValueError):
            measure([image] * 3, (16, 4))

    def test_invalid_inputs(self):
        image = disk()
        target = measure([image] * 3, CENTER)
        for invalid in [
            [image] * 2,
            [image, image, image[:-1]],
            [image.astype(float)] * 3,
            [image[:, :, 0]] * 3,
        ]:
            with self.assertRaises(ValueError):
                measure(invalid, CENTER)
        for updates in [
            dict(noise_sigma=float("nan")),
            dict(edge_width_px=-2),
            dict(ball_rgb=[10, 11, 260]),
            dict(noise_correlation=2.5),
            dict(alternating_luma=100),
        ]:
            with self.assertRaises(ValueError):
                fit_response(image, CENTER, dict(target, **updates))

    def test_calibration_from_native_unrotated_crop(self):
        frame = np.roll(disk(), (128 - CENTER[1], 128 - CENTER[0]), axis=(0, 1))
        row = dict(movie="sample.mov", center_xy=(640, 240), start_s=0.31)
        with patch(
            "vision.phone_response.subprocess.check_output",
            side_effect=[b"1920,1080", frame.tobytes() * 8],
        ) as decoder:
            stats = _decode(row)
        cmd = decoder.call_args.args[0]
        self.assertIn("-noautorotate", cmd)
        self.assertIn("crop=256:256:512:112", cmd)
        self.assertEqual(stats["noise_sigma"], 0)
        with patch(
            "vision.phone_response.subprocess.check_output", return_value=b"960,540"
        ):
            with self.assertRaises(ValueError):
                _decode(row)
        with patch(
            "vision.phone_response.subprocess.check_output",
            side_effect=[b"1920,1080", frame.tobytes() * 7],
        ):
            with self.assertRaises(ValueError):
                _decode(row)
