"""Synthetic tests of head swaps, rotational energy and CT lever geometry."""

import json
import unittest

import numpy as np

from flight import RADIUS
from tests.test_hybrid_impact import row
from vision.clubheads import model
from vision.hybrid import impact


class HeadPhysics(unittest.TestCase):
    def setUp(self):
        self.rows = [
            row(
                club_mph=66 + i,
                toe_mm=(i % 9 - 4) * 4,
                high_mm=(i % 7 - 3) * 3,
                loft_deg=13 + i % 5,
            )
            | {"club": "Driver" if i % 2 else "7Iron"}
            for i in range(28)
        ]
        self.labels = impact.predict({"name": "unfit"}, self.rows)

    def test_center_and_mirrored_strikes(self):
        for key, h in model.PROFILES.items():
            rows = [
                row(club_mph=90, attack_deg=0, loft_deg=0, toe_mm=x) | {"club": h.club}
                for x in (0, -20, 20)
            ]
            center, heel, toe = model.prior(key, rows)
            self.assertAlmostEqual(
                center[0], 1.8 * 90 / (1 + 0.04593 / (h.mass_g / 1000))
            )
            self.assertAlmostEqual(center[3], 0.0)
            self.assertLess(toe[0], center[0])
            self.assertLess(toe[4], 0.0)
            self.assertGreater(toe[2], 0.0)
            np.testing.assert_allclose(heel, toe * [1, 1, -1, 1, -1], atol=1e-10)

    def test_curvature_changes_moment_arm_without_angle_change(self):
        off = np.array([[22.0, 0.0], [0.0, -12.0]])
        for key, h in model.PROFILES.items():
            flat = model._lever(h, "flat", off)
            curved = model._lever(h, "profile", off)
            np.testing.assert_allclose(flat[:, 1:], off / 1000)
            if key == "pro241":
                np.testing.assert_equal(flat, curved)
                continue
            radius = h.radii[0][0]
            a = np.arctan(22 / radius)
            # Independent two-dimensional cross product about the CG.
            arm = 22 * np.cos(a) - (h.depth_mm - 22**2 / (2 * radius)) * np.sin(a)
            self.assertAlmostEqual(curved[0, 1] * 1000, arm)
            self.assertLess(abs(curved[1, 2]), abs(flat[1, 2]))
            _, x, c = impact._read(self.rows)
            basis, _ = model._basis(x, c, h, "profile")
            np.testing.assert_allclose(basis[2], impact._unit(x[:, 3], x[:, 4]))
            self.assertNotAlmostEqual(
                model._mobility(h, "profile", off)[0, 0, 0],
                model._mobility(h, "flat", off)[0, 0, 0],
            )

    def test_units_and_registration(self):
        h = model.PROFILES["tsi3"]
        off = np.array([[20.0, 0.0], [0.0, 10.0]])
        k = model._mobility(h, "flat", off)
        self.assertAlmostEqual(k[0, 0, 0], 1 / 0.2025 + 0.020**2 / 0.0004895)
        self.assertAlmostEqual(k[1, 0, 0], 1 / 0.2025 + 0.010**2 / 0.0003089)
        self.assertAlmostEqual(k[0, 0, 1], -0.020 * 0.0404 / 0.0004895)
        self.assertAlmostEqual(
            model._lever(h, "registered", np.zeros((1, 2)))[0, 2], -0.0069
        )
        with self.assertRaises(ValueError):
            model._mobility(h, "restrained", off, [1.01, 0])
        for f in ((0, 0), (0.4, 0.8), (1, 1)):
            k = model._mobility(h, "restrained", off, f)
            self.assertTrue(np.all(np.linalg.eigvalsh(k) > 0))

    def test_only_target_club_roundtrip_and_missing(self):
        before = self.labels.copy()
        for key, head in model.PROFILES.items():
            target = row() | {"club": head.club}
            bad = [
                row() | {"club": "PitchingWedge"},
                target | {"hand": "Left"},
                target | {"hand": None},
                target | {"delivery": {}},
            ]
            for variant in model.VARIANTS:
                state = model.fit(key, variant, self.rows, self.labels)
                restored = json.loads(json.dumps(state, allow_nan=False))
                self.assertEqual(model.predict(restored, []).shape, (0, 5))
                pred = model.predict(
                    restored,
                    [
                        *bad,
                        target,
                        target | {"launch": {"speed_mph": 200}, "date": "hidden"},
                    ],
                )
                self.assertTrue(np.isnan(pred[:-2]).all())
                self.assertTrue(np.isfinite(pred[-2:]).all())
                np.testing.assert_array_equal(pred[-2], pred[-1])
                np.testing.assert_array_equal(
                    pred[-1], model.predict(state, [target])[0]
                )
            self.assertTrue(np.isnan(model.prior(key, bad)).all())
        np.testing.assert_array_equal(before, self.labels)
        with self.assertRaises(ValueError):
            model.fit("pro241", "profile", self.rows, self.labels[:1])
        with self.assertRaises(ValueError):
            model.fit("pro241", "missing", self.rows, self.labels)

    def test_rotating_head_energy_and_restitution(self):
        # Independently sum linear recoil, yaw and pitch kinetic energies
        # using the actual lever and inertias, without the mobility matrix.
        rng = np.random.default_rng(38)
        for key, head in model.PROFILES.items():
            shots = [
                row(
                    attack_deg=rng.uniform(-8, 7),
                    loft_deg=rng.uniform(5, 35),
                    club_mph=rng.uniform(40, 120),
                    toe_mm=rng.uniform(-43, 43),
                    high_mm=rng.uniform(-20, 22),
                    face_deg=rng.uniform(-9, 9),
                )
                | {"club": head.club}
                for _ in range(180)
            ]
            _, x, c = impact._read(shots)
            for variant in ("profile", "restrained", "speed"):
                state = model.fit(key, variant, self.rows, self.labels)
                y = model.predict(state, shots)
                self.assertTrue(np.isfinite(y).all())
                mph, elev, yaw, rpm, tilt = y.T
                direction = impact._unit(yaw, elev)
                v = direction * mph[:, None] * 0.44704
                mb = 0.04593
                mh = head.mass_g / 1000
                u, _, n, right, up, _ = impact._basis(x, c)
                u = u * x[:, 0, None] * 0.44704
                j = mb * v
                jn, jt, jh = (impact._dot(j, t) for t in (n, right, up))
                d, s, h = model._lever(head, variant, x[:, 5:]).T
                iz = head.yaw_g_cm2 * 1e-7
                iy = (
                    head.pitch_g_cm2 * 1e-7 if head.pitch_g_cm2 else iz * (38 / 50) ** 2
                )
                a, b = state["fractions"]
                tz = s * jn - d * jt
                ty = d * jh - h * jn
                wz, wy = a * tz / iz, b * ty / iy
                recoil = u - j / mh
                spin = RADIUS * rpm * np.pi / 30
                after = (
                    mh * impact._dot(recoil, recoil)
                    + mb * (impact._dot(v, v) + 0.4 * spin**2)
                    + tz * wz
                    + ty * wy
                )
                self.assertTrue(np.all(after <= mh * impact._dot(u, u) + 1e-8))
                # Reconstruct the normal that generated both launch and spin.
                lat = impact._unit(yaw + 90, np.zeros(len(x)))
                w = (
                    -np.cos(np.deg2rad(tilt))[:, None] * lat
                    + np.sin(np.deg2rad(tilt))[:, None] * np.cross(direction, lat)
                ) * spin[:, None]
                t = np.cross(w, direction) / (2.5 * mph[:, None] * 0.44704)
                normal = t + np.sqrt(1 - impact._dot(t, t))[:, None] * direction
                np.testing.assert_allclose(w, 2.5 * np.cross(v, normal), atol=1e-9)
                self.assertTrue(
                    np.all(impact._dot(n, normal) >= np.cos(np.deg2rad(7)) - 1e-10)
                )
                self.assertTrue(
                    np.all(
                        np.linalg.norm(np.cross(j, normal), axis=1)
                        <= 0.45 * impact._dot(j, normal) + 1e-10
                    )
                )
                point = (
                    recoil
                    + (wy * h - wz * s)[:, None] * n
                    + (wz * d)[:, None] * right
                    - (wy * d)[:, None] * up
                )
                restitution = impact._dot(v - point, normal) / impact._dot(u, normal)
                self.assertTrue(
                    np.all((restitution >= -1e-8) & (restitution <= 1 + 1e-8))
                )
