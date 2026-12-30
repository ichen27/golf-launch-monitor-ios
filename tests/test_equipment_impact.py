"""Synthetic evidence for the opt-in equipment assumptions."""

import json
import unittest

import numpy as np

from flight import RADIUS
from tests.test_hybrid_impact import row
from vision.equipment import model, reference
from vision.hybrid import impact


class EquipmentImpact(unittest.TestCase):
    def setUp(self):
        self.shots = [
            row(
                club_mph=55 + i * 2, face_deg=i % 3, toe_mm=i % 7 - 3, high_mm=i % 5 - 2
            )
            | {"club": ("Driver", "7Iron", "PitchingWedge", "56Wedge")[i % 4]}
            for i in range(30)
        ]
        self.y = impact.predict({"name": "unfit"}, self.shots)
        self.y[:, 0] *= 0.95
        self.y[:, 3] *= 1.12

    def test_crossover_and_unknown_equipment(self):
        h = reference.HEADS
        self.assertNotIn("2Hybrid", h)
        self.assertNotIn("SandWedge", h)
        self.assertNotEqual(h["3Wood"].surface, h["5Wood"].surface)
        self.assertNotEqual(h["7Iron"].structure, h["8Iron"].structure)
        self.assertEqual(h["PitchingWedge"].name, reference.IRON)
        self.assertEqual(h["54Wedge"].structure, h["56Wedge"].structure)
        self.assertEqual(h["54Wedge"].surface, h["52Wedge"].surface)
        self.assertNotEqual(h["54Wedge"].surface, h["56Wedge"].surface)
        self.assertAlmostEqual(reference.PRO_V1.kg, 0.04561722, places=7)
        self.assertAlmostEqual(reference.PRO_V1.radius_m, 0.02134235)

    def test_mass_and_radius_reach_projection(self):
        shots = [
            row(attack_deg=0, loft_deg=0, club_mph=100, toe_mm=s) | {"club": "Driver"}
            for s in (0, -20, 20, 55)
        ]
        _, x, _, b, frame, g = model._prepare("specimen", shots)
        basis = model._basis(x, frame, g, [])
        raw = impact._contact(x, basis, np.zeros((4, 5)))
        m = 1 / (1 / 0.2005 + (x[:, 5] * 0.001) ** 2 / 0.0005242)
        np.testing.assert_allclose(raw[:, 0], 180 / (1 + b.kg / m))
        self.assertLess(raw[3, 0], raw[2, 0])
        self.assertNotAlmostEqual(
            raw[0, 0], impact.predict({"name": "unfit"}, shots)[0, 0]
        )
        _, x, c, b, frame, g = model._prepare(
            "specimen", [row() | {"club": "6Iron"}, row()]
        )
        np.testing.assert_allclose(frame[1] * b.kg / impact._BALL, [0.2558, c[1][1]])

    def test_default_basis_preserves_locked_control(self):
        _, x, c, b, frame, g = model._prepare("generic_response", self.shots)
        self.assertEqual(b.radius_m, RADIUS)
        for before, after in zip(
            impact._basis(x, c), model._basis(x, frame, g, []), strict=True
        ):
            np.testing.assert_allclose(before, after, atol=1e-12)

    def test_saved_models_missing_inputs_and_unseen_groups(self):
        labels = self.y.copy()
        unseen = row() | {"club": "5Wood"}
        bad = [
            row() | {"hand": "Left"},
            row() | {"club": "unidentified"},
            row(face_deg=None),
        ]
        for name in model.VARIANTS:
            state = json.loads(
                json.dumps(model.fit(name, self.shots, self.y), allow_nan=False)
            )
            self.assertEqual(model.predict(state, []).shape, (0, 5))
            result = model.predict(
                state, [*bad, unseen, unseen | {"date": "ignored", "launch": {}}]
            )
            self.assertTrue(np.isnan(result[:-2]).all())
            self.assertTrue(np.isfinite(result[-2:]).all())
            np.testing.assert_allclose(result[-2], result[-1])
            if name.startswith("pooled_"):
                _, x, _, _, frame, g = model._prepare(name, [unseen])
                np.testing.assert_allclose(
                    model._basis(x, frame, g, state["curves"])[-1],
                    model._basis(x, frame, g, [])[-1],
                )
        np.testing.assert_equal(labels, self.y)
        with self.assertRaises(ValueError):
            model.fit("pooled_response", self.shots, self.y[:1])
        with self.assertRaises(ValueError):
            model.fit("unknown", self.shots, self.y)

    def test_rebound_shape_and_channel_isolation(self):
        v = np.linspace(15, 50, 50)
        for slope in (-0.2, 0.1):
            fit = model._fit_curve(
                [("head", "surface")] * len(v),
                v,
                0,
                np.ones(len(v)),
                0.8 + slope * (v - 35) / 15,
                True,
            )
            self.assertAlmostEqual(
                fit["coef"][1], -0.05 if slope < 0 else 0.0, places=6
            )
        normal, grip = model.fit("pooled_response", self.shots, self.y)["curves"]
        self.assertEqual(
            model.fit("pooled_rebound", self.shots, self.y)["curves"], [normal, None]
        )
        self.assertEqual(
            model.fit("pooled_grip", self.shots, self.y)["curves"], [None, grip]
        )
        self.assertGreater(max(abs(c) for c in normal["coef"]), 0.001)

    def test_physical_energy_with_actual_ball_units(self):
        rng = np.random.default_rng(17)
        shots = [
            row(
                club_mph=rng.uniform(25, 125),
                loft_deg=rng.uniform(5, 58),
                toe_mm=rng.uniform(-50, 50),
                high_mm=rng.uniform(-24, 24),
                face_deg=rng.uniform(-12, 12),
            )
            | {"club": rng.choice(["Driver", "6Iron", "3Hybrid", "54Wedge"])}
            for _ in range(150)
        ]
        for name in model.VARIANTS:
            state = model.fit(name, self.shots, self.y)
            speed, elev, yaw, rpm, _ = model.predict(state, shots).T
            _, x, clubs, b, frame, _ = model._prepare(name, shots)
            mass = reference.effective_mass(
                x,
                clubs,
                [
                    reference.HEADS[r["club"]] if b == reference.PRO_V1 else None
                    for r in shots
                ],
            )
            u = frame[0] * x[:, 0, None] * 0.44704
            v = impact._unit(yaw, elev) * speed[:, None] * 0.44704
            recoil = u - v * (b.kg / mass[:, None])
            before = mass * impact._dot(u, u)
            after = (
                mass * impact._dot(recoil, recoil)
                + b.kg * impact._dot(v, v)
                + 0.4 * b.kg * (b.radius_m * rpm * np.pi / 30) ** 2
            )
            self.assertTrue(np.all(after <= before + 1e-9))
