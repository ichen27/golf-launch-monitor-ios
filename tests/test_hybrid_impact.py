"""Independent checks of contact budgets, date grouping and raw launch labels."""

import json
import unittest
from unittest.mock import patch

import numpy as np

from flight import RADIUS
from vision.hybrid import impact


def row(**changes):
    delivery = dict(
        club_mph=81,
        attack_deg=-4,
        path_deg=0,
        face_deg=0,
        loft_deg=25,
        toe_mm=0,
        high_mm=0,
    )
    return {"club": "7Iron", "hand": "Right", "delivery": delivery | changes}


class HybridImpact(unittest.TestCase):
    def setUp(self):
        self.inputs = [
            row(
                club_mph=60 + i, face_deg=(i % 5) - 2, toe_mm=(i % 7) * 3, high_mm=i % 4
            )
            for i in range(15)
        ]
        self.dates = np.repeat(["A", "B", "C"], 5)
        self.y = impact.predict({"name": "unfit"}, self.inputs)
        self.y[:, 0] *= 0.96
        self.y[:, 3] *= 0.83

    def test_center_matches_original_and_offsets_are_not_clamped(self):
        shots = [row(), row(toe_mm=36), row(toe_mm=52)]
        browser = impact.predict({"name": "physics"}, shots)
        dry = impact.predict({"name": "unfit"}, shots)
        np.testing.assert_allclose(browser[0], dry[0], atol=1e-9)
        self.assertTrue(np.isnan(browser[1:]).all())
        self.assertTrue(dry[0, 0] > dry[1, 0] > dry[2, 0])

    def test_failed_reads_preserve_alignment(self):
        bad = [
            row() | {"hand": "Left"},
            row() | {"hand": None},
            row() | {"club": "unknown"},
            row(attack_deg=None),
            row(loft_deg=np.inf),
            row(club_mph=0),
        ]
        for name in impact.NAMES:
            state = impact.fit(name, self.inputs, self.y, self.dates)
            pred = impact.predict(state, [*bad, row()])
            self.assertTrue(np.isnan(pred[:-1]).all())
            self.assertTrue(np.isfinite(pred[-1]).all())
            self.assertEqual(impact.predict(state, []).shape, (0, 5))

    def test_serialization_and_joint_spin_mask(self):
        y = self.y.copy()
        y[:5, 3] = np.nan
        for name in impact.NAMES[2:]:
            state = impact.fit(name, self.inputs, y, self.dates)
            new = impact.predict(
                json.loads(json.dumps(state, allow_nan=False)), self.inputs
            )
            np.testing.assert_allclose(new, impact.predict(state, self.inputs))
            altered = y.copy()
            altered[:5, 4] = 123
            self.assertEqual(state, impact.fit(name, self.inputs, altered, self.dates))
            # Features cannot access ball results or date.
            contaminated = [r | {"launch": {}, "date": "hidden"} for r in self.inputs]
            np.testing.assert_allclose(new, impact.predict(state, contaminated))
        with self.assertRaises(ValueError):
            impact.fit(
                "contact_ridge", self.inputs, np.full_like(self.y, np.nan), self.dates
            )

    def test_stack_calibration_excludes_entire_dates(self):
        dates = {id(r): d for r, d in zip(self.inputs, self.dates, strict=True)}
        fit, predict = impact.fit, impact.predict
        training = []

        def record(name, x, y, d):
            training.append(set(d))
            return fit(name, x, y, d)

        def check(state, x):
            test = {dates[id(r)] for r in x}
            self.assertFalse(training[-1] & test)
            self.assertEqual(test | training[-1], set(self.dates))
            return predict(state, x)

        with (
            patch.object(impact, "fit", record),
            patch.object(impact, "predict", check),
        ):
            mix = impact._blend_weights(self.inputs, self.y, self.dates)
        self.assertEqual(len(training), 6)
        self.assertTrue(all(0 <= a <= 1 for a in mix))

    def test_extreme_corrections_respect_recoil_spin_and_friction(self):
        rng = np.random.default_rng(12)
        shots = [
            row(
                club_mph=rng.uniform(18, 125),
                toe_mm=rng.uniform(-43, 43),
                high_mm=rng.uniform(-30, 30),
                face_deg=rng.uniform(-15, 15),
                loft_deg=rng.uniform(2, 55),
            )
            for _ in range(300)
        ]
        _, x, clubs = impact._read(shots)
        basis = impact._basis(x, clubs)
        u, mass, face, *_ = basis
        delta = rng.normal(size=(len(x), 5)) * 2
        y = impact._contact(x, basis, delta)
        self.assertTrue(np.isfinite(y).all())
        # Reconstruct velocity and spin directly from the reported five fields.
        mph, elev, yaw, rpm, tilt = y.T
        vhat = impact._unit(yaw, elev)
        v = vhat * mph[:, None] * 0.44704
        right = impact._unit(yaw + 90, np.zeros(len(x)))
        omega = (
            -right * np.cos(np.deg2rad(tilt))[:, None]
            + np.cross(vhat, right) * np.sin(np.deg2rad(tilt))[:, None]
        ) * (rpm * np.pi / 30)[:, None]
        ball = 0.04593
        inertia = 0.4 * ball * RADIUS**2
        initial = u * x[:, 0, None] * 0.44704
        impulse = ball * v
        recoil = initial - impulse / mass[:, None]
        energy = 0.5 * (
            ball * impact._dot(v, v)
            + mass * impact._dot(recoil, recoil)
            + inertia * impact._dot(omega, omega)
        )
        self.assertTrue(
            np.all(energy <= 0.5 * mass * impact._dot(initial, initial) + 1e-9)
        )
        # Recover the effective normal from torque impulse and its forward branch.
        t = (
            inertia
            * np.cross(omega, vhat)
            / (RADIUS * np.linalg.norm(impulse, axis=1))[:, None]
        )
        n = t + vhat * np.sqrt(1 - impact._dot(t, t))[:, None]
        np.testing.assert_allclose(
            inertia * omega, np.cross(-RADIUS * n, impulse), atol=1e-12
        )
        self.assertTrue(np.all(impact._dot(n, face) >= np.cos(np.deg2rad(7)) - 1e-10))
        jn = impact._dot(impulse, n)
        self.assertTrue(
            np.all(
                np.linalg.norm(impulse - jn[:, None] * n, axis=1) <= 0.45 * jn + 1e-10
            )
        )
        e = impact._dot(v - recoil, n) / impact._dot(initial, n)
        self.assertTrue(np.all((e >= -1e-10) & (e <= 1 + 1e-10)))

    def test_no_forward_contact(self):
        miss = row(attack_deg=-30, loft_deg=75)
        self.assertTrue(np.isnan(impact.predict({"name": "unfit"}, [miss])).all())


if __name__ == "__main__":
    unittest.main()
