import unittest

import numpy as np

from vision.impact_signal import candidates, changes, compare


class ImpactSignalTests(unittest.TestCase):
    def test_local_motion_and_background(self):
        clip = np.zeros((116, 120, 120, 3), dtype=np.uint8)
        clip[55:, :20] = 255
        self.assertFalse(candidates(changes(clip))[0])
        clip[55:, 68:96, 41:71] = 180
        self.assertTrue(candidates(changes(clip))[0])
        self.assertFalse(candidates(np.full(115, 400))[0])
        with self.assertRaises(ValueError):
            changes(clip[:-1])

    def test_compare_on_distinct_events(self):
        def trace(i):
            a = np.zeros(115)
            a[i] = 500
            return a

        noise = np.full(115, 20)
        train = [trace(i) for i in range(20, 30)] + [noise] * 10
        for mask in compare(train, [1] * 10 + [0] * 10, [noise, trace(70)]).values():
            np.testing.assert_array_equal(mask, [False, True])
        with self.assertRaises(ValueError):
            compare(train, [1] * 20, [noise])
