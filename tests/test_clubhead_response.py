"""Checks for the learned contact surface and the paired date-separated replay."""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from flight import RADIUS
from tests.test_hybrid_experiment import example
from tests.test_hybrid_impact import row
from vision.clubheads import model, response
from vision.clubheads import response_study as study
from vision.hybrid import data, impact


def _shots(n, seed):
    rng = np.random.default_rng(seed)
    return [
        row(
            club_mph=rng.uniform(48, 113),
            attack_deg=rng.uniform(-7, 5),
            face_deg=rng.uniform(-9, 9),
            path_deg=rng.uniform(-8, 8),
            loft_deg=rng.uniform(7, 35),
            toe_mm=rng.uniform(-36, 36),
            high_mm=rng.uniform(-17, 18),
        )
        | {"club": "Driver" if i % 2 else "7Iron"}
        for i in range(n)
    ]


class ContactResponse(unittest.TestCase):
    def setUp(self):
        self.training = _shots(32, 23)
        self.y = impact.predict({"name": "unfit"}, self.training)

    def test_center_restitution_and_symmetry(self):
        head = model.PROFILES["tsi3"]
        shots = [
            row(club_mph=80, attack_deg=0, loft_deg=0, toe_mm=s) | {"club": "Driver"}
            for s in (0, -20, 20)
        ]
        _, x, c = impact._read(shots)
        shape = response._geometry(head, x, c)
        p = response._CENTER.copy()
        gain, spin = response._mechanics(shape, p)
        self.assertAlmostEqual(gain[0], 1.8 / (1 + 0.04593 / 0.2025))
        np.testing.assert_allclose(spin[0], 0, atol=1e-12)
        self.assertAlmostEqual(gain[1], gain[2])
        self.assertAlmostEqual(spin[1, 0], -spin[2, 0])
        self.assertLess(spin[2, 0], 0)
        # No rotation, no tangential speed and no variation in face rebound.
        p[:2] = 0
        fixed, gear = response._mechanics(shape, p)
        np.testing.assert_allclose(gear, 0, atol=1e-12)
        np.testing.assert_allclose(fixed, gain[0])
        p[7] = -0.05
        flex, _ = response._mechanics(shape, p)
        self.assertAlmostEqual(flex[0], fixed[0])
        self.assertAlmostEqual(flex[1], 1.75 / (1 + 0.04593 / 0.2025))

    def test_tangent_coupling_and_grip(self):
        head = model.PROFILES["tsi3"]
        _, x, c = impact._read([row() | {"club": "Driver"}])
        geometry = response._geometry(head, x, c)
        p = response._CENTER.copy()
        p[:2] = 0
        ratio, spin = response._mechanics(geometry, p)
        self.assertAlmostEqual(spin[0, 0], 0)
        self.assertAlmostEqual(
            spin[0, 1], np.sin(np.deg2rad(29)) / (3.5 + 0.04593 / 0.2025)
        )
        p[4] = 0.05
        _, coupled = response._mechanics(geometry, p)
        self.assertGreater(coupled[0, 0], 0)
        p[4] = 0
        p[3] = 0.6
        _, weak = response._mechanics(geometry, p)
        self.assertAlmostEqual(weak[0, 1], 0.6 * spin[0, 1])
        self.assertGreater(ratio[0], 1)

    def test_state_roundtrip_and_label_isolation(self):
        y = self.y.copy()
        x = row() | {"club": "Driver"}
        other = [row(), x | {"hand": None}, x | {"hand": "Left"}, x | {"delivery": {}}]
        for name in response.VARIANTS:
            state = response.fit("tsi3", self.training, y, name)
            copy = json.loads(json.dumps(state, allow_nan=False))
            expected = response.predict(copy, [x])[0]
            self.assertEqual(response.predict(copy, []).shape, (0, 5))
            pred = response.predict(
                copy, [*other, x, x | {"launch": {"axis_deg": 89}, "date": "later"}]
            )
            self.assertTrue(np.isnan(pred[:-2]).all())
            self.assertTrue(np.isfinite(pred[-2:]).all())
            np.testing.assert_allclose(pred[-2:], [expected, expected], atol=1e-10)
            copy["parameters"][0] = 1.01
            with self.assertRaises(ValueError):
                response.predict(copy, [x])
        np.testing.assert_array_equal(self.y, y)
        with self.assertRaises(ValueError):
            response.fit("tsi3", self.training, y, "missing")
        with self.assertRaisesRegex(ValueError, "examples of this club"):
            response.fit("tsi3", [row()], y[:1])

    def test_impulse_energy_restitution_and_friction(self):
        # Reconstruct angular impulse, translational head recoil and rotational
        # work independently of the implementation's contact mass matrix.
        for key, h in model.PROFILES.items():
            rows = [r | {"club": h.club} for r in _shots(128, 71)]
            _, x, c = impact._read(rows)
            u, _, n, right, up, _ = impact._basis(x, c)
            u = u * x[:, 0, None] * 0.44704
            d, s, height = model._lever(h, "speed", x[:, 5:]).T
            yaw = h.yaw_g_cm2 * 1e-7
            pitch = h.pitch_g_cm2 * 1e-7 if h.pitch_g_cm2 else yaw * (38 / 50) ** 2
            mb, mh = 0.04593, h.mass_g / 1000
            for v in response.VARIANTS:
                state = response.fit(key, self.training, self.y, v)
                pred = response.predict(state, rows)
                self.assertTrue(np.isfinite(pred).all())
                speed, launch, bearing, rpm, tilt = pred.T
                direction = impact._unit(bearing, launch)
                vel = speed[:, None] * 0.44704 * direction
                j = mb * vel
                n0, t0, h0 = [impact._dot(j, axis) for axis in (n, right, up)]
                tz, ty = s * n0 - d * t0, d * h0 - height * n0
                a, b = state["parameters"][:2]
                wz, wy = a * tz / yaw, b * ty / pitch
                head = u - j / mh
                spin_r = rpm * np.pi / 30 * RADIUS
                after = (
                    mh * impact._dot(head, head)
                    + mb * (impact._dot(vel, vel) + 0.4 * spin_r**2)
                    + tz * wz
                    + ty * wy
                )
                self.assertTrue(np.all(after <= mh * impact._dot(u, u) + 1e-8))
                lat = impact._unit(bearing + 90, np.zeros(len(x)))
                tilt = np.deg2rad(tilt)[:, None]
                w = spin_r[:, None] * (
                    -np.cos(tilt) * lat + np.sin(tilt) * np.cross(direction, lat)
                )
                off = np.cross(w, direction) / (2.5 * speed[:, None] * 0.44704)
                normal = off + direction * np.sqrt(1 - impact._dot(off, off))[:, None]
                np.testing.assert_allclose(w, 2.5 * np.cross(vel, normal), atol=1e-9)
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
                    head
                    + (wy * height - wz * s)[:, None] * n
                    + (wz * d)[:, None] * right
                    - (wy * d)[:, None] * up
                )
                e = impact._dot(vel - point, normal) / impact._dot(u, normal)
                self.assertTrue(np.all((e >= -1e-8) & (e <= 1 + 1e-8)))

    def test_split_model_parity(self):
        from vision.impact_sources import LAUNCH_FIELDS

        rows = [
            r
            | {
                "launch": dict(zip(LAUNCH_FIELDS, y, strict=True)),
                "impact_full_candidate": True,
            }
            for r, y in zip(self.training, self.y, strict=True)
        ]
        fitted = study._fits("tsi3", rows)
        for v in response.VARIANTS:
            direct = response.fit("tsi3", self.training, self.y, v)
            self.assertEqual(direct, study.state_for(fitted, v))

    def test_grouped_date_isolation_for_both_impact_and_air(self):
        with tempfile.TemporaryDirectory() as tmp:
            files = []
            for i in range(1, 7):
                path = Path(tmp) / f"{i}.json"
                sample = example(i)
                if i % 2 == 1:
                    sample["strokes"][0]["club"] = "Driver"
                path.write_text(json.dumps(sample))
                files.append(path)
            rows, _ = data.load(files)
        plan = {r["date"]: i // 2 for i, r in enumerate(rows)}

        def fit_air(stage, name, train):
            self.assertEqual((stage, name), ("air", "rbf_ridge"))
            return {"state": {r["date"] for r in train}}

        def fit_head(key, train):
            return {"base": {"control": {r["date"] for r in train}}}

        def compare(fitted, test, law, control):
            self.assertEqual(control, law)
            self.assertEqual(len(control), 4)
            folds = {plan[r["date"]] for r in test}
            self.assertTrue(folds.isdisjoint(plan[d] for d in law))
            self.assertEqual(len(test), 1)
            return tuple(
                {v: data.targets(test, stage) for v in study._NAMES}
                for stage in ("impact", "air")
            )

        with (
            patch.object(study.experiment, "_fit", fit_air),
            patch.object(study, "_fits", fit_head),
            patch.object(study, "_compare", compare),
        ):
            summary = study.development(rows, plan)
        for key in model.PROFILES:
            results = summary["heads"][key]
            self.assertEqual(results["same_launch"], 3)
            self.assertEqual(results["air"]["combined"]["landing_delta"]["ties"], 3)
            # Prevent a candidate that drops reads or sacrifices speed from winning.
            for v in response.VARIANTS:
                if v == "joint":
                    results["impact"][v]["objective"] = 0.1
                elif v == "axis":
                    results["impact"][v]["overall"]["speed_mph"]["mae"] = 0.11
                else:
                    results["air"][v]["overall"]["no_reads"] = 1
            self.assertEqual(study.select(results)[0], "joint")

    def test_forbid_transfer_fit(self):
        with patch.object(study, "_fits", side_effect=AssertionError("fit called")):
            with self.assertRaisesRegex(ValueError, "transfer"):
                study.development([{"date": "later"}], {"later": -1})


if __name__ == "__main__":
    unittest.main()
