import math
import unittest

from vision.strike_approach import features


class StrikeApproachTests(unittest.TestCase):
    def track(self):
        # Synthetic image-plane curve at 400 px/m and 36 m/s, including
        # inverse row-time distortion. The linearized slope and offset are
        # half a normalized unit each.
        points = []
        for x in (-0.50, -0.35, -0.20, -0.05):
            y = -0.30 * x * x + 0.06 * x + 0.0125
            span = 0.095 + 0.025 * x
            t = 100 + x / 36 - 400 * y * (0.003 / 540)
            points.append(
                [319.5 + 400 * (x - 0.021335), 269.5 + 400 * y, t, 400 * span]
            )
        return {"rest": [319.5, 269.5, 400 * 0.04267], "clubPoints": points}

    def test_projected_tangent_and_span_survive_one_missed_frame(self):
        for skip in (False, True):
            p = self.track()
            if skip:
                del p["clubPoints"][1]
            expected = [0, 0, 0.5, 0.5, 0, 0, 0.5, 0.5]
            for value, target in zip(features(p), expected, strict=True):
                self.assertAlmostEqual(value, target, places=6)

    def test_unsupported_tracks_return_neutral_inputs(self):
        self.assertEqual(features({}), [0] * 8)
        for column, bad in enumerate([850.0, math.nan, 200.0, 0.0]):
            p = self.track()
            p["clubPoints"][0][column] = bad
            self.assertEqual(features(p), [0] * 8)
