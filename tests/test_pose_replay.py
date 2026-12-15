import unittest

import numpy as np

from vision.pose_replay import compare, predictions


class PoseReplayTests(unittest.TestCase):
    def setUp(self):
        rng = np.random.default_rng(122)
        pose = rng.normal(size=(36, 18))
        pose[:, :2] /= 1000
        flight = rng.normal(size=(36, 4))
        base = np.tile([0.0, 0.0, 3000.0, 179.0], (36, 1))
        truth = (
            base
            + np.c_[
                pose[:, 0] * 1000,
                pose[:, 1] * 1000,
                400 * flight[:, 0],
                3 * pose[:, 11],
            ]
        )
        truth[:, 3] = (truth[:, 3] + 180) % 360 - 180
        self.data = dict(base=base, truth=truth, pose=pose, flight=flight)

    def test_held_labels_do_not_change_predictions(self):
        for forward in (False, True):
            rows, old = predictions(**self.data, forward=forward)
            held = rows if forward else np.array_split(rows, 5)[0]
            truth = self.data["truth"].copy()
            truth[held] = np.nan
            _, new = predictions(**(self.data | dict(truth=truth)), forward=forward)
            np.testing.assert_allclose(new["combined"][held], old["combined"][held])
            report = compare(**self.data, forward=forward)
            self.assertEqual(report["attempts"], 12 if forward else 36)
            m = report["models"]
            self.assertAlmostEqual(m["combined"]["mae"][0], 0)
            self.assertLess(m["combined"]["mae"][2], m["baseline"]["mae"][2])
            self.assertLess(m["baseline"]["mae"][3], 5)

    def test_missing_cues_and_targets(self):
        self.data["pose"][-1, 3] = np.nan
        self.data["base"][-2, 2:] = np.nan
        self.data["flight"][-3] = np.nan
        self.data["truth"][-4, :2] = np.nan
        _, out = predictions(**self.data, forward=True)
        np.testing.assert_array_equal(out["combined"][-1], out["baseline"][-1])
        self.assertTrue(np.isnan(out["combined"][-2, 2:]).all())
        self.assertEqual(out["combined"][-3, 2], 3000)
        stats = compare(**self.data, forward=True)
        self.assertEqual(stats["models"]["combined"]["n"], [11] * 4)
        self.assertEqual(stats["pose_reads"], 11)
        self.assertEqual(stats["flight_reads"], 11)

    def test_dual_rolling_keeps_direct_strike_and_no_peeking(self):
        diff = self.data["pose"].copy()
        diff[:, 1] = 0.012
        diff[18] = np.nan
        data = self.data | dict(difference=diff, rolling=True)
        rows, out = predictions(**data)
        np.testing.assert_array_equal(rows, np.arange(15, 36))
        self.assertEqual(out["dual"][17, 1], 12)
        self.assertEqual(out["dual"][18, 1], 0)
        self.assertEqual(out["dual"][18, 2], 3000)
        self.assertEqual(compare(**data)["difference_reads"], 20)
        changed = self.data["truth"].copy()
        changed[15:] = np.nan
        _, alt = predictions(**(data | dict(truth=changed)))
        np.testing.assert_allclose(alt["dual"][15:21], out["dual"][15:21])
        with self.assertRaises(ValueError):
            predictions(**data, forward=True)
        with self.assertRaises(ValueError):
            predictions(**self.data, difference=diff[:5])

    def test_geometric_tilt_needs_no_labels_or_calibration_examples(self):
        pose = np.zeros((36, 18))
        launch = np.tile([103.0, 13.0, 0.0], (36, 1))
        launch[0, 1] = 0  # coincident vectors have no plane normal
        launch[1, :] = np.nan
        pose[2, :] = np.nan
        args = self.data | dict(
            launch=launch, pose=pose, difference=pose, truth=np.full((36, 4), np.nan)
        )
        _, out = predictions(**args)
        np.testing.assert_array_equal(out["plane"][:3, 3], 179)
        np.testing.assert_allclose(out["plane"][3:, 3], 0, atol=1e-8)
        np.testing.assert_allclose(out["blend"][3:, 3], 89.5, atol=1e-8)
        np.testing.assert_allclose(out["dual_plane"][:, 2], 3000)
        with self.assertRaises(ValueError):
            predictions(**(args | dict(launch=launch[:, 1:])))

    def test_gear_uses_mm_and_original_simulation_signs(self):
        launch = np.tile([104.0, 20.0, 0.0], (36, 1))
        pose = np.zeros((36, 18))
        pose[:2, 0] = [0.010, -0.010]
        other = np.zeros_like(pose)
        other[:3, 1] = [0.004, -0.002, 0.001]
        wood = np.zeros(36)
        wood[1] = 1
        wood[2] = np.nan
        args = self.data | dict(launch=launch, pose=pose, difference=other, wood=wood)
        _, out = predictions(**args)
        np.testing.assert_allclose(
            out["gear"][:3, 2:], [[2860, -1.2], [3070, 5], [2965, 179]], atol=1e-8
        )
        np.testing.assert_allclose(out["dual_gear"][:, 2], out["dual"][:, 2])
        np.testing.assert_allclose(out["dual_gear"][:, 3], out["gear"][:, 3])
        missing = np.full((36, 4), np.nan)
        _, empty = predictions(**(args | dict(base=missing)))
        self.assertTrue(np.isnan(empty["gear"]).all())
        with self.assertRaises(ValueError):
            predictions(**(args | dict(wood=np.full(36, 2))))

    def test_invalid(self):
        for key in self.data:
            with self.assertRaises(ValueError):
                compare(**(self.data | {key: self.data[key][1:]}))
        self.data["base"][0, 2] = -1
        with self.assertRaises(ValueError):
            compare(**self.data)
