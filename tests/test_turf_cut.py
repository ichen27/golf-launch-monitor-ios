"""Mass, contact order and work invariants independent of private scene files."""

import unittest

import numpy as np

from vision.turf_cut import DX, cut, fragments, lie, metrics


class CuttingTests(unittest.TestCase):
    @staticmethod
    def sweep(depth):
        # Forward 25 m/s. Cover one new row per 100 us.
        for i in range(20):
            x = np.arange(-10, 11) * DX
            y = np.full_like(x, 0.05 + i * DX)
            yield 0.002 + 0.0001 * i, np.column_stack([x, y, lie(x, y) - depth])

    def test_clearance_brush_and_cut(self):
        for depth in (-0.003, 0.0005):
            field = cut(self.sweep(depth))
            self.assertEqual(field.volume, 0)
            self.assertIsNone(fragments(field))
            self.assertEqual(field.soil_entry is None, depth < 0)
        field = cut(self.sweep(0.00465))
        self.assertAlmostEqual(field.volume, 20 * 21 * DX**2 * 0.004)
        self.assertAlmostEqual(metrics(field, None)["contact_ms"], 2)
        self.assertAlmostEqual(
            field.remaining(np.array(0.0), np.array(0.08)), lie(0, 0.08) - 0.004
        )

    def test_debris_mass_and_energy(self):
        field = cut(self.sweep(0.007))
        c = fragments(field)
        self.assertAlmostEqual(c["mass"].sum(), field.volume * 1150)
        self.assertAlmostEqual(c["energy"], 0.12 * field.volume * 120000)
        self.assertTrue((c["birth"] >= field.soil_entry).all())
        np.testing.assert_array_equal(c["velocity"], fragments(field)["velocity"])
        self.assertLess(
            np.linalg.norm(c["velocity"], axis=1).max(),
            0.55 * np.linalg.norm(field.velocity),
        )

    def test_no_second_excavation(self):
        sweep = list(self.sweep(0.008))
        field = cut(sweep + [(t + 0.01, p) for t, p in sweep])
        self.assertAlmostEqual(field.volume, cut(sweep).volume)
        self.assertLess(field.peak_time.max(), 0.004)
        with self.assertRaises(ValueError):
            cut(sweep[::-1])
        with self.assertRaises(ValueError):
            fragments(field, fraction=1.5)
