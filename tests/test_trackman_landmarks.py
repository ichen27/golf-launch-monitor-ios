"""Only synthetic inputs. The constrained result is a replay, never a prediction."""

import unittest

import numpy as np

from vision.trackman_landmarks import reconstruct


def flight(duration=1.0):
    # Curved horizontal flight with a known apex and fractional final key.
    t = np.arange(0, duration, 1 / 240)
    t = np.append(t[t < duration], duration)
    p = np.column_stack((30 * t - t**2, -2 * t + t**2, 5 * t * (duration - t)))
    v = np.array([30, -2, 5 * duration])
    arrival = np.hypot(30 - 2 * duration, -2 + 2 * duration)
    target = dict(
        forward=p[-1, 0],
        right=p[-1, 1],
        peak=1.25 * duration**2,
        hang=duration,
        descent=np.rad2deg(np.arctan(v[2] / arrival)),
    )
    return t, p, v, target


class FirstFlightReplayTests(unittest.TestCase):
    def check_landmarks(self, times, points, velocity, target):
        self.assertTrue(np.all(np.diff(times) > 1e-10))
        self.assertEqual(times[0], 0)
        self.assertEqual(times[-1], target["hang"])
        np.testing.assert_array_equal(points[0], [0, 0, 0])
        np.testing.assert_array_equal(
            points[-1], [target["forward"], target["right"], 0]
        )
        self.assertTrue(np.all(np.diff(points[:, 0]) > 0))
        height = points[:, 2]
        apex = height.argmax()
        self.assertEqual(height[apex], target["peak"])
        self.assertTrue(np.all(np.diff(height[: apex + 1]) > 0))
        self.assertTrue(np.all(np.diff(height[apex:]) < 0))
        np.testing.assert_allclose(points[1] / times[1], velocity, atol=1e-10)
        dx, dy, dz = points[-1] - points[-2]
        angle = np.rad2deg(np.arctan2(-dz, np.hypot(dx, dy)))
        self.assertAlmostEqual(angle, target["descent"], places=7)

    def test_unchanged_quadratic_keeps_all_original_samples(self):
        for duration in (1.0, 3.125, 1.371, 0.007):
            with self.subTest(duration=duration):
                t, p, v, target = flight(duration)
                keys, points = reconstruct(t, p, v, target)
                self.check_landmarks(keys, points, v, target)
                # A near-coincident apex is a single key, even after conversion.
                self.assertTrue(np.all(np.diff(324 + 240 * keys) > 0))
                nearest = np.abs(keys[None, :] - t[:, None]).argmin(axis=1)
                np.testing.assert_allclose(keys[nearest], t, atol=1e-11)
                np.testing.assert_allclose(points[nearest], p, atol=1e-11)

    def test_retiming_and_lateral_change_keep_launch_and_descent(self):
        for duration, hang in [(2.4, 2.573), (1, 0.930007), (0.0053, 0.0136)]:
            t, p, v, target = flight(duration)
            original = p.copy()
            target.update(
                hang=hang,
                peak=1.29 * hang**2,
                forward=hang * (30 - hang),
                right=0.1 * hang,
                descent=target["descent"] * hang / duration,
            )
            keys, points = reconstruct(t, p, v, target)
            self.check_landmarks(keys, points, v, target)
            np.testing.assert_array_equal(p, original)
            self.assertAlmostEqual(keys[points[:, 2].argmax()], hang / 2, places=10)

    def test_reject_bad_paths_and_impossible_or_absent_targets(self):
        t, p, v, target = flight()
        for bad in [
            None,
            {},
            dict(target, hang=0),
            dict(target, hang=np.inf),
            dict(target, right=np.nan),
            dict(target, descent=90),
            dict(target, forward=-1),
            dict(target, peak=True),
            dict(target, forward=0.001, hang=5),
        ]:
            with self.assertRaises(ValueError):
                reconstruct(t, p, v, bad)
        for bad_t, bad_p, bad_v in [
            (t + 1, p, v),
            (t, p[:-1], v),
            (t[::-1], p, v),
            (t, p, v[:2]),
            (t, p, -v),
            (t, p + 1, v),
            (t[:2], p[:2], v),
        ]:
            with self.assertRaises(ValueError):
                reconstruct(bad_t, bad_p, bad_v, target)
