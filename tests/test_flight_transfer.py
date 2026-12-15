import unittest

import numpy as np

from flight import INITIAL, simulate
from flight_transfer import TARGETS, FlightTransfer


class FlightTransferTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.x = np.array(
            [
                [100, 20, 0, 4100, 12],
                [110, 15, 0, 3600, -8],
                [70, 32, 0, 7900, 4],
                [125, 14, 0, 2500, -7],
            ],
            dtype=float,
        )
        flight = simulate(cls.x, INITIAL, dt=0.015)
        flight[:, 0] += 2
        cls.y = np.column_stack(
            (
                flight,
                flight[:, 0] + 9,
                flight[:, 1] + np.sign(cls.x[:, 4]),
                flight[:, 1],
            )
        )
        cls.model = FlightTransfer(INITIAL).fit(cls.x, cls.y)

    def test_fit_learns_carry_and_roll(self):
        pred = self.model.predict(self.x)
        self.assertEqual(pred.shape, (len(self.x), len(TARGETS)))
        np.testing.assert_allclose(pred, self.y, atol=0.5)
        self.assertTrue((pred[:, 5] >= pred[:, 0]).all())
        self.assertTrue((abs(pred[:, 6]) <= pred[:, 5]).all())

    def test_reflection_and_straight_launch(self):
        shots = np.array(
            [[98, 22, 5, 4300, 10], [98, 22, -5, 4300, -10], [98, 22, 5, 4300, 0]]
        )
        original = shots.copy()
        right, left, straight = self.model.predict(shots)
        np.testing.assert_array_equal(shots, original)
        np.testing.assert_allclose(left, right * [1, -1, 1, 1, 1, 1, -1, -1])
        self.assertEqual(straight[7], 0)
        np.testing.assert_allclose(
            straight[[1, 6]], straight[[0, 5]] * np.sin(np.radians(5))
        )

    def test_heading_changes_projection_only(self):
        shots = np.repeat(self.x[:1], 2, axis=0)
        shots[1, 2] = 12
        a, b = self.model.predict(shots)
        np.testing.assert_allclose(a[[0, 2, 3, 4, 5, 7]], b[[0, 2, 3, 4, 5, 7]])
        angle = np.radians(12)
        for length, side in ((0, 1), (5, 6)):
            expected = np.sqrt(a[length] ** 2 - a[side] ** 2) * np.sin(angle) + a[
                side
            ] * np.cos(angle)
            self.assertAlmostEqual(b[side], expected)

    def test_input_validation(self):
        with self.assertRaises(ValueError):
            FlightTransfer([1.0, 0.0])
        with self.assertRaises(ValueError):
            FlightTransfer(np.full(5, np.nan))
        fresh = FlightTransfer(INITIAL)
        with self.assertRaises(RuntimeError):
            fresh.predict(self.x)
        for y in [self.y[1:], self.y[:, :7], np.full_like(self.y, np.nan), -self.y]:
            with self.assertRaises(ValueError):
                fresh.fit(self.x, y)
        for x in [
            self.x[:, :4],
            self.x[:0],
            self.x[0],
            [[90, 10, 95, 500, 10]],
            [[90, 10, 0, -1, 10]],
            np.full((1, 5), np.inf),
        ]:
            with self.assertRaises(ValueError):
                self.model.predict(x)
