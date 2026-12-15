import unittest
from importlib.util import find_spec

import numpy as np

from vision.flight_residual import _fit, _spot, replay


class FlightResidualTests(unittest.TestCase):
    def test_acceleration_and_intercept(self):
        t = np.arange(1, 15) / 240
        depth = 2.5 + 30 * t
        scale = 1350 / depth[:, None]
        error = scale * (t[:, None] * [0.13, -0.27] + 0.5 * t[:, None] ** 2 * [-3, 2])
        result = _fit(t, depth, 1350, error, np.ones_like(t))
        np.testing.assert_allclose(result, [-3, 2, -3, 2], atol=1e-8)
        shifted = _fit(t, depth, 1350, error + scale * [0.002, -0.002], np.ones_like(t))
        np.testing.assert_allclose(shifted[2:], [-3, 2], atol=1e-8)
        self.assertGreater(abs(shifted[0] + 3), 0.5)

    def test_insufficient_and_invalid_bursts(self):
        cfg = dict(
            rotation=np.eye(3),
            height_above_tee=0.9,
            ball=[480, 340],
            focal=700,
            readout=0.004,
            exposure=0.001,
            times=np.arange(60) / 240,
            impact_seconds=0.1,
        )
        self.assertIsNone(replay("unused", cfg, [100, 20, 1]))
        self.assertIsNone(
            replay("unused", cfg | dict(impact_seconds=0.25), [100, 20, 1])
        )
        for shot in ([0, 10, 5], [100, np.nan, 10]):
            with self.assertRaises(ValueError):
                replay("unused", cfg, shot)
        for params in [dict(exposure=0), dict(times=[0, 0.004, 0.003]), dict(k1=0.01)]:
            with self.assertRaises(ValueError):
                replay("unused", cfg | params, [100, 20, 1])

    @unittest.skipUnless(find_spec("cv2"), "needs vision dependencies")
    def test_blurred_ball_on_both_backgrounds(self):
        import cv2

        # Independently integrate a projected disc over a 1 ms exposure.
        y, x = np.mgrid[-28:29, -28:29]
        velocity = np.array([7100.0, -9500.0])
        shift = np.array([1.8, -1.4])
        uv = np.array([959.5, 539.5])
        mask = np.mean(
            [
                np.hypot(x - shift[0] - velocity[0] * t, y - shift[1] - velocity[1] * t)
                < 9
                for t in np.linspace(-0.0005, 0.0005, 100)
            ],
            axis=0,
        )
        mask = cv2.GaussianBlur(mask, (7, 7), 1.25)
        for bg_value, ball in [(30, 210), (220, 70)]:
            bg = np.full(mask.shape, bg_value, np.uint8)
            image = np.rint(bg * (1 - mask) + ball * mask).astype(np.uint8)
            found, _ = _spot(image, bg, uv, 9, velocity, 1300, 0.001, 0)
            np.testing.assert_allclose(found, shift, atol=0.25)
            self.assertIsNone(_spot(bg, bg, uv, 9, velocity, 1300, 0.001, 0))
