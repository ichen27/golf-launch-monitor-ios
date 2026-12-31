"""The renderer must keep the same labels across restarts and all three views."""

import unittest

import numpy as np

from vision import (
    expansion_motion,
    expansion_plan,
    flight_optics,
    omni_exposure,
    sweep_plan,
    sweep_rtx,
)


class CameraSweep(unittest.TestCase):
    def test_driver_posture_preserves_bag_and_split_heights(self):
        solved = [
            sweep_plan.strike_heights("Driver", i, lead_driver_tees=True)
            for i in range(4)
        ]
        self.assertEqual(
            solved, [(0.035, 0.020), (0.040, 0.024), (0.040, 0.024), (0.035, 0.020)]
        )
        for club in expansion_plan.CLUB_NAMES:
            for i in range(4):
                original = sweep_plan.strike_heights(club, i)
                self.assertEqual(original, (sweep_plan.TEE.get(club, 0), 0.003))
                if club != "Driver":
                    self.assertEqual(
                        sweep_plan.strike_heights(club, i, lead_driver_tees=True),
                        original,
                    )
                for high in (False, True):
                    self.assertEqual(
                        sweep_plan.strike_heights(
                            club, i, lead_tees=not high, lead_high_tees=high
                        ),
                        (sweep_plan.lead_tee(club, i, high=high), 0.003),
                    )
        with self.assertRaisesRegex(ValueError, "one tee"):
            sweep_plan.strike_heights(
                "Driver", 0, lead_high_tees=True, lead_driver_tees=True
            )
        with self.assertRaisesRegex(ValueError, "Unknown delivery"):
            sweep_plan.strike_heights("Driver", -1, lead_driver_tees=True)

    @staticmethod
    def motions():
        return [
            dict(
                id=f"s{j:02}_{k}",
                club=club,
                tee_m=sweep_plan.TEE.get(club, 0),
                venues=["Fairway", "Range", *(["Home", "Bay"] if j else [])],
            )
            for j, club in enumerate(expansion_plan.CLUB_NAMES)
            for k, _ in enumerate(sweep_plan.RATES)
        ]

    def test_club_delivery_and_clock(self):
        self.assertEqual(len(expansion_plan.CLUB_NAMES), 13)
        self.assertEqual(set(expansion_motion._MASS), set(expansion_plan.CLUB_NAMES))
        for rate in sweep_plan.RATES:
            ticks = expansion_motion._clock(rate)
            np.testing.assert_array_equal(ticks[[0, 324, 592]], [0, 324, 592])
            self.assertTrue((np.diff(ticks) > 0).all())

    def test_complete_cycles_leave_out_rejected_indoor_trajectories(self):
        family = self.motions()
        seeds = set()
        for venue in sweep_rtx.r.omni_eval.VENUES:
            available = [m for m in family if venue in m["venues"]]
            seen, timings, lights, stationary = set(), set(), set(), set()
            for index in range(len(available)):
                row, setup = sweep_rtx.scenario(venue, index, family)
                self.assertIn(venue, row["venues"])
                self.assertNotIn(setup["seed"], seeds)
                seeds.add(setup["seed"])
                seen.add(row["id"])
                lights.add(setup["light"])
                stationary.add(setup["stationary"])
                timings.add((setup["exposure_s"], setup["light"]))
                self.assertEqual(set(setup["cameras"]), set(flight_optics.VIEWS))
                for camera in setup["cameras"].values():
                    matrix = np.array(camera["matrix"])
                    np.testing.assert_allclose(matrix @ matrix.T, np.eye(3), atol=1e-9)
                    x, y, d = flight_optics.project(
                        camera, [0, 0, flight_optics.RADIUS + row["tee_m"]]
                    )
                    self.assertTrue(40 < x < 919 and 40 < y < 499 and d > 0)
                _, weights = omni_exposure.schedule(
                    540,
                    setup["exposure_s"],
                    setup["readout_s"],
                    setup["shutter_samples"],
                )
                np.testing.assert_allclose(weights.sum(axis=1), 1)
            self.assertEqual(seen, {m["id"] for m in available})
            self.assertEqual(lights, set(sweep_rtx.LEVELS))
            self.assertEqual(len(timings), 30)
            self.assertEqual(stationary, {False, True})

    def test_sensor_noise_is_reproducible_and_unmarked(self):
        rgb = np.full((64, 64, 3), 100, np.uint8)
        base = sweep_rtx.sensor_luma(rgb, {}, "behind", 0)
        self.assertTrue((base == 100).all())
        settings = dict(seed=31, read_noise=2.0, shot_noise=0.03)
        frame = sweep_rtx.sensor_luma(rgb, settings, "lead", -2)
        self.assertAlmostEqual(frame.mean(), 100, delta=0.2)
        self.assertGreater(frame.std(), 1.5)
        self.assertTrue(
            np.array_equal(frame, sweep_rtx.sensor_luma(rgb, settings, "lead", -2))
        )
        self.assertFalse(
            np.array_equal(frame, sweep_rtx.sensor_luma(rgb, settings, "lead", -1))
        )
        self.assertFalse(
            np.array_equal(frame, sweep_rtx.sensor_luma(rgb, settings, "trail", -2))
        )

    def test_restart_matches_registered_seed(self):
        rows = self.motions()
        first = sweep_rtx.scenario("Range", 122, rows)
        for index in range(8):
            sweep_rtx.scenario("Bay", index, rows)
        self.assertEqual(first, sweep_rtx.scenario("Range", 122, rows))
        self.assertNotIn("outfit", sweep_rtx.scenario("Range", 15, rows)[1])
        self.assertIn("outfit", sweep_rtx.scenario("Range", 16, rows)[1])
        for venue, index in [("Other", 0), ("Bay", -1)]:
            with self.assertRaises(ValueError):
                sweep_rtx.scenario(venue, index, rows)
