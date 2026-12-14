import unittest

import numpy as np

from flight import FoamAir, simulate
from vision.curriculum import VIDEO, block, scenario
from vision.paired_impact import compression, generate
from vision.shot_matrix import MatrixSwing


class FoamPhysicsTests(unittest.TestCase):
    def test_compression_energy_and_speed_response(self):
        closing = np.array([10.0, 30.0, 50.0])
        strain, cor, absorbed = compression(
            closing, 0.25, 0.007, 0.0426, 22000, 0.3, 1.5
        )
        energy = 0.5 * closing**2 / (1 / 0.25 + 1 / 0.007)
        np.testing.assert_allclose(
            energy, 0.5 * 22000 * (strain * 0.0426) ** 2 * (1 + 8 * strain**2)
        )
        np.testing.assert_allclose(absorbed + energy * cor**2, energy)
        self.assertTrue(np.all(np.diff(cor) < 0))
        self.assertTrue(np.all(np.diff(strain) > 0))
        self.assertTrue(np.all((absorbed > 0) & (absorbed < energy)))
        stiff = compression(closing, 0.25, 0.007, 0.0426, 44000, 0.3, 1.5)
        self.assertTrue(np.all(stiff[0] < strain))
        self.assertTrue(np.all(stiff[1] > cor))
        with self.assertRaises(ValueError):
            compression(10, 0.25, 0.007, 0.0426, 22000, 1.1, 1)

    def test_surface_spin_mass_and_wind(self):
        def flight(rpm=4000, tilt=0, mass=7, **options):
            return simulate([90, 23, 0, rpm, tilt], FoamAir(mass, 42.6, **options))[0]

        self.assertGreater(flight()[2], flight(rpm=0)[2])
        self.assertGreater(flight(mass=13)[0], flight(mass=4)[0])
        self.assertGreater(flight(tilt=15)[1], 0)
        self.assertAlmostEqual(flight(tilt=15)[1], -flight(tilt=-15)[1])
        self.assertGreater(flight(wind_right=3)[1], 0)
        self.assertGreater(flight(wind_forward=3)[0], flight(wind_forward=-3)[0])
        self.assertGreater(flight(decay=0)[2], flight(decay=1)[2])
        self.assertGreater(flight(surface=1)[0], flight(surface=0)[0])
        for kwargs in (
            dict(mass=0),
            dict(surface=1.2),
            dict(wind_forward=np.nan),
            dict(decay=-1),
        ):
            with self.assertRaises(ValueError):
                flight(**kwargs)

    def test_midpoint_and_swift_fixture(self):
        trace = []
        args = ([90, 23, 5, 4500, 15], FoamAir(7, 42.6))
        out = simulate(*args, 1 / 960, trace)[0]
        self.assertEqual(trace[-1][3], 0)
        np.testing.assert_allclose(
            trace[96][1:], [3.3331479891, 0.3195349994, 1.4877803654], atol=1e-8
        )
        np.testing.assert_allclose(out, simulate(*args, 1 / 1920)[0], atol=0.0001)
        self.assertAlmostEqual(out[0], np.hypot(*trace[-1][1:3]) / 0.9144)

    def test_camera_and_full_flight_use_same_forces(self):
        split = "field-test"
        a = block(split, 0)
        i = np.flatnonzero(a["foam"] & (a["kind"] == "full") & (a["venue"] == "range"))[
            0
        ]
        row = scenario(split, VIDEO[split] + int(i))
        swing = MatrixSwing(row)
        air = FoamAir(
            row["grams"],
            row["diameter"],
            row["texture"],
            row["air_forward"],
            row["air_right"],
            row["decay"],
        )
        trace = []
        simulate(row["shot"], air, 1 / 960, trace, tee_m=row["tee"])
        np.testing.assert_allclose(
            swing.samples,
            np.array(trace[:109])[:, 1:] + [0, 0, swing.radius],
            atol=1e-10,
        )

    def test_vectorized_delivery_panel(self):
        a = generate(435, 11512, extended=True)
        self.assertTrue((a["absorbed_j"] > 0).all())
        inside = np.isin(a["venue"], ["room", "simulator"])
        self.assertTrue((a["air_right"][inside] == 0).all())
        air = FoamAir(
            a["grams"],
            a["diameter"],
            a["texture"],
            a["air_forward"],
            a["air_right"],
            a["decay"],
        )
        out = simulate(a["practice"], air, tee_m=a["tee"])
        self.assertTrue(np.isfinite(out).all())
        self.assertTrue((out[:, 0] > 0).all())
