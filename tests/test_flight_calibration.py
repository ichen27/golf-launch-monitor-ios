"""Public launch fixtures for the offline flight comparison."""

import csv
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from evaluate import INPUTS, primary_flight_history
from evaluate import fit as fit_profile
from flight import INITIAL, simulate
from flight_calibration import (
    axis_candidate,
    basis,
    cartesian,
    engine,
    fit,
    legacy,
    spin_panels,
    study,
    summarize,
)
from vision.spin_evidence import spin_flights


class CalibrationTests(unittest.TestCase):
    def test_axis_candidate_checks_order_launch_and_unchanged_rate(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "predictions.npz"
            ids = np.arange(2)
            phone = np.ones((2, 10))
            replay = np.array([[3000, 5], [3456, -4]], float)
            split = replay + [0, 1]
            np.savez(path, id=ids, phone_inputs=phone, replay=replay, split=split)
            np.testing.assert_equal(axis_candidate(path, ids, phone, replay), split)
            for key, value in (
                ("id", ids[::-1]),
                ("phone_inputs", phone + 1),
                ("split", split + [1, 0]),
                ("split", split + [0, 200]),
            ):
                archive = dict(id=ids, phone_inputs=phone, replay=replay, split=split)
                archive[key] = value
                np.savez(path, **archive)
                with self.assertRaises(ValueError):
                    axis_candidate(path, ids, phone, replay)

    def test_primary_only_cutoff_flags_and_repeats(self):
        row = dict(zip(INPUTS, [120, 16, 1, 3000, -6]))
        row.update(
            activity="Virtual range",
            player_dexterity="Right",
            carry_yd=160,
            carry_side_yd=-8,
            max_height_ft=87,
            hang_time_s=5,
            landing_angle_deg=45,
            normalized_carry_yd=500,
            normalized_ball_speed_mph=90,
            reduced_accuracy="",
            measurement_kind="Measurement",
        )
        rows = [
            dict(
                row,
                activity_date_et=f"2026-01-0{d}",
                shot_key=str(d),
                measurement_id=str(d),
            )
            for d in range(1, 5)
        ]
        for change in (
            dict(reduced_accuracy="SpinRate"),
            dict(activity="Course play"),
            dict(player_dexterity="Left"),
            dict(ball_speed_mph=""),
            dict(measurement_kind="Normalized"),
        ):
            rows.append(dict(rows[0], **change, shot_key=str(len(rows) + 1)))
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "history.csv"

            def read():
                with path.open("w") as f:
                    w = csv.DictWriter(f, fieldnames=list(rows[0]))
                    w.writeheader()
                    w.writerows(rows)
                return primary_flight_history(path, "2026-01-04")

            dates, x, y = read()
            self.assertEqual(dates.tolist(), ["2026-01-01", "2026-01-02", "2026-01-03"])
            np.testing.assert_equal(x[:, 0], [120] * 3)
            np.testing.assert_equal(y, np.tile([160, -8, 87, 5, 45], (3, 1)))
            rows[0]["measurement_id"] = "2"
            with self.assertRaisesRegex(ValueError, "Repeated primary"):
                read()
            rows[0]["measurement_id"] = "1"
            rows[0]["shot_key"] = "3"
            with self.assertRaisesRegex(ValueError, "duplicate"):
                read()

    def test_whole_days_and_no_session_targets_reach_fit(self):
        dates = np.array(["a", "b", "c", "a", "c", "b"])
        x = np.tile(np.arange(1, 7)[:, None], (1, 5))
        y = np.c_[x[:, 0], np.zeros(len(x))]
        seen = []

        def fit_models(train, labels):
            np.testing.assert_equal(train[:, 0], labels[:, 0])
            return train[:, 0].tolist()

        def predict(settings, test):
            seen.append((settings, test[:, 0].tolist()))
            return {"mock": np.c_[test[:, 0], test[:, 0], np.zeros(len(test))]}

        with (
            patch("flight_calibration.fit_models", side_effect=fit_models),
            patch("flight_calibration.predict", side_effect=predict),
        ):
            report, pooled, _ = study(
                dates, x, y, np.full((1, 5), 7), np.array([[9, 0]])
            )
        self.assertEqual(
            seen,
            [
                ([2, 3, 5, 6], [1, 4]),
                ([1, 3, 4, 5], [2, 6]),
                ([1, 2, 4, 6], [3, 5]),
                ([1, 2, 3, 4, 5, 6], [7]),
            ],
        )
        np.testing.assert_equal(pooled["mock"][:, 0], x[:, 0])
        self.assertEqual(report["session"]["scores"]["mock"]["carry_bias"], -2)

    def test_isolated_spin_substitutions_keep_order_and_missing_values(self):
        replay = np.array([[3000.0, -8.0], [np.nan, 7.0]])
        truth = np.array([[3500.0, 10.0], [7000.0, -6.0]])
        cases = spin_panels(replay, truth)
        np.testing.assert_equal(cases["replay"], replay)
        np.testing.assert_equal(
            cases["replay_reference_rate"], [[3500.0, -8.0], [7000.0, 7.0]]
        )
        np.testing.assert_equal(
            cases["replay_reference_axis"], [[3000.0, 10.0], [np.nan, -6.0]]
        )
        np.testing.assert_equal(cases["replay_reference_spin"], truth)

    def test_mirror_invariant_bounded_weights(self):
        x = np.array(
            [[18, 20, -3, 12000, 6], [190, 25, 8, 100, -12], [100, 15, 3, 4000, 10.0]]
        )
        w = basis(x)
        self.assertTrue(np.all(w >= 0))
        np.testing.assert_allclose(w.sum(1), 1)
        np.testing.assert_equal(w[0], [0, 1, 0, 0])
        np.testing.assert_allclose(w, basis(x * [1, 1, -1, 1, -1]))
        self.assertTrue(np.all((w @ [75, 90, 115, 125]) <= 125))

    def test_engine_consistency_symmetry_and_no_reads(self):
        x = np.array(
            [
                [120.0, 17.0, 2.0, 4000.0, 10.0],
                [120.0, 17.0, -2.0, 4000.0, -10.0],
                [120.0, -10.0, 0.0, 4000.0, 0.0],
                [np.nan, 17.0, 0.0, 4000.0, 0.0],
            ]
        )
        p = engine(x, np.full((4, 2), 100))
        q = spin_flights(x[:, :3], {"test": x[:, 3:]})["test"]
        np.testing.assert_allclose(p[:, [0, 2]], q, equal_nan=True)
        np.testing.assert_allclose(p[0], p[1] * [1, 1, -1])
        np.testing.assert_allclose(p[:2, 1:], cartesian(q[:2]))
        self.assertTrue(np.isnan(p[2:]).all())
        params = [0.22, 0.14, 0.08, 1.9, 3.6]
        game = engine(x, np.tile(params, (len(x), 1)))
        np.testing.assert_allclose(game[0], game[1] * [1, 1, -1])
        self.assertGreater(abs(game[0, 0] - p[0, 0]), 0.1)
        # A five-coefficient game profile can also encode the lab's two scales.
        scaled = INITIAL * [1.08, 1.08, 1.08, 1.17, 1]
        np.testing.assert_allclose(
            engine(x, np.tile(scaled, (len(x), 1))),
            engine(x, np.tile([108, 117], (len(x), 1))),
            equal_nan=True,
            atol=1e-8,
        )
        self.assertTrue(np.isnan(game[2:]).all())

    def test_extreme_heading_keeps_signed_forward_landing(self):
        x = np.array(
            [[140.0, 19.0, 89.0, 4000.0, 35.0], [140.0, 19.0, -89.0, 4000.0, -35.0]]
        )
        p = simulate(x, include_forward=True)
        np.testing.assert_equal(p[:, :5], simulate(x))
        self.assertTrue(np.all(p[:, 5] < 0))
        game = engine(x, np.tile(INITIAL, (2, 1)))
        self.assertTrue(np.all(game[:, 1] < 0))
        np.testing.assert_allclose(game, engine(x, np.full((2, 2), 100)), atol=1e-8)
        np.testing.assert_allclose(legacy(x, INITIAL)[:, 1], p[:, 5])

    def test_landing_only_profile_needs_no_other_training_targets(self):
        x = np.array(
            [
                [80.0, 30.0, 1.0, 8000.0, -12.0],
                [110.0, 17.0, -2.0, 5000.0, 10.0],
                [138.0, 12.0, 0.0, 2900.0, 12.0],
            ]
        )
        y = simulate(x, INITIAL, dt=0.05)
        np.testing.assert_allclose(fit_profile(x, y[:, :2], landing_only=True), INITIAL)
        np.testing.assert_allclose(fit_profile(x, y), INITIAL)

    def test_fit_recovers_known_scales(self):
        rng = np.random.default_rng(73)
        x = rng.uniform([65, 8, -8, 1400, -25], [145, 36, 8, 8500, 25], size=(24, 5))
        expected = np.array([[108.0, 117.0]])
        y = engine(x, np.tile(expected, (len(x), 1)))[:, [0, 2]]
        np.testing.assert_allclose(fit(x, y, False), expected, atol=0.02)
        pars = fit(x, y, True)
        self.assertTrue(np.all((pars >= 75) & (pars <= 125)))
        result = engine(x, basis(x) @ pars)
        self.assertLess(np.mean(abs(result[:, 0] - y[:, 0])), 0.3)

    def test_coverage_uses_common_reads_and_cartesian_miss(self):
        target = np.array([[5.0, 3.0], [100.0, 0.0], [np.nan, np.nan]])
        default = np.array([[4.0, 4.0, 0.0], [115.0, 115.0, 0.0], [1.0, 1.0, 0.0]])
        other = np.array([[5.0, 4.0, -3.0], [np.nan] * 3, [1.0, 1.0, 0.0]])
        result = summarize({"A": default, "B": other}, target)
        self.assertEqual(result["reads"], {"A": 3, "B": 2})
        self.assertEqual(
            (result["total"], result["paired"], result["valid_target"]), (3, 1, 2)
        )
        self.assertEqual(result["scores"]["A"]["mean_miss"], 3)
        self.assertEqual(result["scores"]["B"]["side_bias"], -6)
        self.assertEqual(result["scores"]["B"]["within_5yd"], 0)
        with self.assertRaises(ValueError):
            cartesian(np.array([[3, 4]]))
