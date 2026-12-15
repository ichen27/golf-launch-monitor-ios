import unittest
from importlib.util import find_spec

import numpy as np

if find_spec("sklearn"):
    from vision.contact_replay import replay
    from vision.contact_sensitivity import EXACT, inputs
    from vision.contact_transfer import dev_choice, measure


class FixedSpin:
    def predict(self, x):
        np.testing.assert_allclose(
            x, np.tile([100, 14, -3, 85, -4, 1, 5, -3], (len(x), 1))
        )
        return np.tile([2500, -8], (len(x), 1))


@unittest.skipUnless(find_spec("sklearn"), "requires scikit-learn")
class ContactReplayTests(unittest.TestCase):
    def setUp(self):
        count = 4
        pose = np.zeros((count, 18))
        diff = pose.copy()
        pose[:, [0, 16]] = [0.005, 0.37]
        diff[:, [1, 5, 6, 7, 14, 15]] = [-0.003, 85, -4, 1, 0.94, 1]
        self.data = dict(
            launch=np.tile([100, 14, -3], (count, 1)),
            base=np.tile([5.0, -3.0, 4500.0, 2.0], (count, 1)),
            pose=pose,
            difference=diff,
            flight=np.full((count, 4), 5.0),
        )

    def test_missing_pose_keeps_baseline_and_missing_launch_stays_missing(self):
        self.data["difference"][1] = np.nan
        self.data["base"][2, 2:] = np.nan
        self.data["flight"][3] = np.nan
        self.data["difference"][:, 15] = 2
        p = replay(FixedSpin(), **self.data)
        np.testing.assert_equal(p["used_pose"], [True, False, False, True])
        np.testing.assert_equal(p["used_flight"], [True, False, False, False])
        for name in ("free", "cue", "blend"):
            np.testing.assert_equal(p[name][:, :3], self.data["launch"])
            np.testing.assert_equal(p[name][1:3], p["baseline"][1:3])
        np.testing.assert_allclose(p["free"][[0, 3], 3:], [[2500, -8]] * 2)
        np.testing.assert_allclose(p["cue"][[0, 3], 3:], [[4750, -8]] * 2)
        np.testing.assert_allclose(p["blend"][[0, 3], 3:], [[3625, -8]] * 2)
        self.data["difference"][:] = np.nan
        missing = replay(FixedSpin(), **self.data)
        np.testing.assert_equal(missing["free"], missing["baseline"])

    def test_adaptation_uses_only_prefix_and_preserves_missing_data(self):
        history = np.random.default_rng(7).normal(size=(20, 5))
        history[:, 4] = history[:, 0] * 400
        history[0, 1] = np.nan
        self.data["pose"][0] = np.nan
        p = replay(FixedSpin(), **self.data, history=history)
        self.assertNotEqual(p["historical"][1, 3], 4500)
        np.testing.assert_equal(p["historical"][0], p["baseline"][0])
        first = {k: v[:2] for k, v in self.data.items()}
        q = replay(FixedSpin(), **first, history=history)
        np.testing.assert_allclose(p["historical"][:2], q["historical"])
        with self.assertRaises(ValueError):
            replay(FixedSpin(), **self.data, history=history[:, :4])
        self.data["flight"] = self.data["flight"][:-1]
        with self.assertRaises(ValueError):
            replay(FixedSpin(), **self.data)

    def test_sensitivity_restores_only_the_requested_inputs(self):
        rows = np.tile([99, 18, 0, 68, -3, 0, 0, 0, 3200, 1], (12, 1))
        noisy = inputs(rows, 34, EXACT["noisy"])
        np.testing.assert_equal(inputs(rows, 34, EXACT["all"]), rows[:, :8])
        for cols in EXACT.values():
            selected = inputs(rows, 34, cols)
            expected = noisy.copy()
            expected[:, cols] = rows[:, cols]
            np.testing.assert_equal(selected, expected)

    def test_rank_uses_matching_dev_scores_only(self):
        rows = [
            dict(training="free", family=k, dev={"free": {"mae": m}})
            for k, m in [("forest", [100, 4]), ("linear", [150, 3])]
        ]
        rows.append(dict(training="range", family="net"))
        self.assertEqual(dev_choice(rows, "free"), "linear")
        for a in (np.zeros((0, 2)), np.ones((4, 1)), np.ones((4, 3)), -np.ones((4, 2))):
            with self.assertRaises(ValueError):
                measure(a, a)
