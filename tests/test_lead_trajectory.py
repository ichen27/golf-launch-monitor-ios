"""Physics and timing checks using synthetic launches only."""

import json
import unittest

import numpy as np

import flight
from vision.hybrid import air, ground
from vision.lead_physics import trajectory as tr

_DRIVER = [158, 12, 0, 2650, 0]
_IRON = [108, 20, 2, 6300, -7]


def _synthetic_state():
    # Nonzero air and ground corrections exercise both frozen maps.
    rng = np.random.default_rng(4)
    return {
        "air": {
            "state": dict(
                name="rbf_ridge",
                profile=air._CONTROL.tolist(),
                weights=rng.normal(0, 0.03, (90, 2)).tolist(),
            )
        },
        "ground": {
            "state": dict(
                name="conditioned_turf_soft", weights=rng.normal(0, 0.05, 64).tolist()
            )
        },
    }


class LeadTrajectoryTest(unittest.TestCase):
    def test_refit_excludes_future_dates_and_keeps_partial_air_rows(self):
        x = np.array([_DRIVER, _IRON, [80, 34, 1, 8800, 0], [70, 8, 0, 500, 20]])
        y = flight.simulate(x)
        rows = [
            dict(date=f"2025-01-0{i + 1}", normalized=[*s, *a, a[0] + 12])
            for i, (s, a) in enumerate(zip(x, y, strict=True))
        ]
        rows[2]["normalized"][-1] = None
        rows[3].pop("normalized")  # Future inputs must not be consulted.
        state = tr.fit(rows, through="2025-01-03")
        self.assertEqual(state["air"]["rows"], 3)
        self.assertEqual(state["ground"]["rows"], 2)
        self.assertEqual(state["ground"]["dates"], ["2025-01-01", "2025-01-02"])
        self.assertEqual(state["air"]["dates"][-1], "2025-01-03")
        tr.simulate(json.loads(json.dumps(state, allow_nan=False)), _DRIVER)

    def test_frozen_force_and_rollout_parity_on_level_fairway(self):
        state = _synthetic_state()
        for launch in [_DRIVER, [52, 7, 0, 600, 0], [70, 62, 0, 13000, 0]]:
            track = tr.simulate(state, launch)
            first, summary = track["events"][1], track["summary"]
            self.assertEqual(first["kind"], "landing")
            v = first["incoming_mps"]
            angle = np.degrees(np.arctan2(-v[2], np.hypot(*v[:2])))
            end = [
                summary["carry_yd"],
                summary["carry_side_yd"],
                summary["apex_m"] / 0.3048,
                summary["hang_s"],
                angle,
                np.linalg.norm(v),
            ]
            ref = air.predict(state["air"]["state"], [launch], include_speed=True)
            np.testing.assert_allclose(end, ref[0], atol=5e-4, rtol=0)
            roll = ground.predict(state["ground"]["state"], [[*launch, *end]])[0, 0]
            self.assertAlmostEqual(
                summary["total_yd"] - summary["carry_yd"], roll, places=8
            )
        self.assertLess(roll, 0)  # High backspin can reverse the roll direction.

    def test_event_clock_and_240_hz_sampling(self):
        track = tr.simulate(None, _IRON, tee_m=0.01)
        n = len(track["times_s"])
        self.assertEqual(track["fps"], 240)
        np.testing.assert_allclose(track["times_s"], np.arange(n) / 240)
        self.assertEqual(track["positions_m"][0], [0, 0, flight.RADIUS + 0.01])
        self.assertEqual(track["phases"][-1], "rest")
        self.assertEqual(track["positions_m"][-1], track["summary"]["rest_m"])
        self.assertEqual(track["velocities_mps"][-1], [0, 0, 0])
        v, axis, rim = flight.launch(_IRON)
        np.testing.assert_allclose(track["velocities_mps"][0], v[:, 0])
        np.testing.assert_allclose(
            track["angular_rates_rad_s"][0], axis[:, 0] * rim[0] / flight.RADIUS
        )
        events = track["events"]
        self.assertEqual(events[0]["kind"], "launch")
        self.assertEqual(events[1]["kind"], "landing")
        self.assertGreater(
            abs(events[1]["time_s"] * 240 - round(events[1]["time_s"] * 240)), 1e-6
        )
        for ev in events[1:]:
            self.assertGreaterEqual(ev["time_s"], 0)
            self.assertAlmostEqual(ev["position_m"][2], flight.RADIUS)
        slow = tr.simulate(None, _IRON, tee_m=0.01, fps=120)
        self.assertEqual(track["events"], slow["events"])
        np.testing.assert_allclose(
            track["positions_m"][::2], slow["positions_m"][: (n + 1) // 2]
        )
        json.dumps(track, allow_nan=False)

    def test_weather_terrain_and_surface_are_distinct(self):
        base = tr.simulate(None, _DRIVER)["summary"]
        rough = tr.simulate(None, _DRIVER, surface="rough")["summary"]
        self.assertEqual(rough["landing_m"], base["landing_m"])
        self.assertLess(rough["total_yd"], base["total_yd"])
        thin = tr.simulate(None, _DRIVER, elevation_m=2000)
        self.assertLess(thin["environment"]["density_kg_m3"], 1.184)
        self.assertGreater(thin["summary"]["carry_yd"], base["carry_yd"])
        breezy = tr.simulate(None, _DRIVER, wind_mps=(0, 5))
        self.assertGreater(breezy["summary"]["carry_side_yd"], 0)
        self.assertEqual(breezy["velocities_mps"][0][1], 0)
        for slope in [-0.05, 0.05]:
            track = tr.simulate(None, _IRON, slope=slope, surface="green")
            x, _, z = np.array(track["positions_m"]).T
            self.assertGreaterEqual((z - x * slope - flight.RADIUS).min(), -1e-10)
            self.assertAlmostEqual(z[-1], slope * x[-1] + flight.RADIUS)
            for e in track["events"][1:]:
                self.assertAlmostEqual(
                    e["position_m"][2], e["position_m"][0] * slope + flight.RADIUS
                )

    def test_net_clips_flight_or_ground_without_tunneling(self):
        far = tr.simulate(None, _DRIVER, net_m=450)
        self.assertFalse(far["summary"]["net_hit"])
        end = far["summary"]["rest_m"][0]
        for distance in [3.17, end - 1]:
            t = tr.simulate(None, _DRIVER, net_m=distance)
            self.assertTrue(t["summary"]["net_hit"])
            self.assertTrue(any(e["kind"] == "net" for e in t["events"]))
            self.assertAlmostEqual(
                max(p[0] for p in t["positions_m"]), distance - flight.RADIUS
            )
            self.assertAlmostEqual(t["summary"]["rest_m"][2], flight.RADIUS)
            self.assertEqual(t["velocities_mps"][-1], [0, 0, 0])
        self.assertEqual(t["summary"]["landing_m"], far["summary"]["landing_m"])

    def test_rotating_turf_contact_energy_and_friction(self):
        rng = np.random.default_rng(44)
        for surface, (e, k, mu, a) in tr._SURFACES.items():
            for _ in range(50):
                v = rng.uniform([-40, -20, -32], [45, 20, 0])
                w = rng.uniform(-550, 550, size=3)
                u, spin = tr._rebound(v, w, (e, k, mu, a, 0.025))

                def energy(v, w):
                    return v @ v + 0.4 * flight.RADIUS**2 * (w @ w)

                self.assertLessEqual(energy(u, spin), energy(v, w) + 1e-10)
                impulse = u[:2] - v[:2] / (1 - k * v[2])
                self.assertLessEqual(
                    np.linalg.norm(impulse), mu * (u[2] - v[2]) + 1e-10
                )
                np.testing.assert_allclose(
                    spin - w / (1 - k * v[2]),
                    [
                        impulse[1] / (0.4 * flight.RADIUS),
                        -impulse[0] / (0.4 * flight.RADIUS),
                        0,
                    ],
                    atol=1e-10,
                )

    def test_invalid_environments_cannot_be_serialized_as_tracks(self):
        for kw in [
            dict(tee_m=-0.01),
            dict(net_m=0.01),
            dict(wind_mps=[0, np.nan]),
            dict(elevation_m=8500),
            dict(surface="unknown"),
            dict(slope=0.9),
            dict(fps=0),
        ]:
            with self.assertRaises(ValueError):
                tr.simulate(None, _DRIVER, **kw)
        with self.assertRaises(ValueError):
            tr.simulate(None, [75, 1, 0, 400, 0], slope=0.05)
        with self.assertRaises(ValueError):
            tr.simulate(None, [np.nan, 18, 0, 400, 0])
