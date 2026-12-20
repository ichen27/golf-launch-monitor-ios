"""Exercise the temporal contract without a GPU or private recordings."""

import tempfile
import unittest
from pathlib import Path

import numpy as np
from sklearn.ensemble import ExtraTreesClassifier

from vision.measurement_splits import check
from vision.temporal_features import STATES, peaks, signals, window
from vision.temporal_model import Forest, export, sample, sensor_floor
from vision.temporal_plan import schedule
from vision.temporal_score import match
from vision.temporal_sequences import labels
from vision.temporal_stream import decode, occlude


class Continuous(unittest.TestCase):
    def test_grouped_unseen(self):
        names = [f"club{i}" for i in range(39)]
        rows = schedule(names, "unseen")
        self.assertEqual(rows, schedule(names, "unseen"))
        self.assertTrue(
            {r["seed"] for r in rows}.isdisjoint(
                r["seed"] for r in schedule(names, "other")
            )
        )
        inventory = [
            dict(
                dataset="temporal",
                version="1",
                seed=r["seed"],
                modality="rendered",
                family_id=r["family"],
                event_id=r["id"],
                split=r["split"],
                view=v,
            )
            for r in rows
            for v in ("behind", "lead", "trail")
        ]
        result = check(inventory, check_holdout=True, three_views=True)
        self.assertEqual(result["family_splits"], dict(train=585, dev=78, test=117))
        self.assertEqual(result["test_fraction"], 0.15)
        for role in ("train", "test"):
            hits = [r for r in rows if r["split"] == role and r["kind"] == "strike"]
            self.assertEqual({r["teeMM"] for r in hits}, set(range(103)))
            for club in names:
                levels = {r["teeMM"] for r in hits if r["club"] == club}
                self.assertIn(0, levels)
                self.assertEqual({(h - 1) // 34 for h in levels if h}, {0, 1, 2})
        inventory[2]["split"] = "test"
        with self.assertRaises(ValueError):
            check(inventory)
        with self.assertRaises(ValueError):
            schedule(names[:10], "bad")

    def test_removal_not_lost_to_idle_sampling(self):
        y = np.zeros(350, dtype=int)
        y[40:130] = STATES.index("stationary")
        sampled = set(sample(y, np.random.default_rng(3)))
        self.assertTrue(set(range(130, 137)) <= sampled)
        self.assertTrue(set(range(35, 40)) <= sampled)

    def test_training_noise_preserves_observations(self):
        x = np.zeros((26, 33), dtype="f")
        changed = sensor_floor(x, np.random.default_rng(25))
        self.assertTrue((changed[:, 22] > 0).all())
        self.assertFalse(x.any())
        np.testing.assert_array_equal(
            changed, sensor_floor(x, np.random.default_rng(25))
        )

    def test_causal_window(self):
        rgb = np.random.default_rng(3).integers(
            20, 240, (36, 192, 192, 3), dtype=np.uint8
        )
        x, _ = signals(rgb)
        before, _ = signals(rgb[:22])
        np.testing.assert_array_equal(window(x)[:22], window(before))
        np.testing.assert_array_equal(window(x, (0,)), x)
        self.assertEqual(list(peaks(np.ones(95), 0.2)), [0, 38, 76])
        with self.assertRaises(ValueError):
            signals(rgb[:, ::2])

    def test_contact_and_early_false(self):
        alerts = [
            dict(trigger=t, accepted=True, frame=10.25, reason="accepted")
            for t in (1, 12, 80)
        ]
        hit = match(alerts, "strike", 10, 10, 1)
        self.assertEqual(hit["extra"], 2)
        self.assertEqual(hit["false_timing_accepts"], 2)
        self.assertEqual(hit["frame_error"], 0.25)
        self.assertEqual(match(alerts, "strike", 10, 11, 1)["frame_error"], 0)
        false = match(alerts, "practice", None, None, 1)
        self.assertTrue(false["detected"])
        self.assertEqual(false["extra"], 2)
        self.assertEqual(false["false_timing_accepts"], 3)
        self.assertIsNone(false["frame_error"])
        self.assertFalse(match(alerts[:1], "strike", 10, 11, 1)["detected"])
        # Camera PTS can skip a frame. Interpolate at the fractional index.
        times = np.arange(20) / 240
        times[11:] += 2 / 240
        t = match(alerts[1:2], "strike", 10, 10, 1, times)
        self.assertAlmostEqual(t["frame_error"], 0.75)

    def test_portable_export(self):
        rng = np.random.default_rng(3)
        x = rng.normal(size=(230, 22)).astype("f")
        y = np.arange(len(x)) % len(STATES)
        model = ExtraTreesClassifier(n_estimators=5, max_depth=8, random_state=2).fit(
            x, y
        )
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "trees.npz"
            export(p, model)
            forest = Forest(p)
            np.testing.assert_allclose(forest.predict(x), model.predict_proba(x))
            with self.assertRaises(FileExistsError):
                export(p, model)
            with self.assertRaises(ValueError):
                forest.predict(x[:, :1])
            with self.assertRaises(ValueError):
                forest.predict(x * np.nan)

    def test_opaque_camera_stress_and_train_only(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d) / "train"
            root.mkdir()
            p = root / "bank.npz"
            bank = np.full((54, 192, 192, 3), 75, dtype=np.uint8)
            np.savez(
                p,
                bank=bank,
                index=np.zeros(90, "u1"),
                sensor=15,
                cover=[[44, 95, 95, 4, 195, -1]],
            )
            rgb = decode(p)
            stress = decode(p, True)
            self.assertTrue(np.array_equal(rgb[:31], stress[:31]))
            self.assertTrue(np.any(stress[44] != rgb[44]))
            self.assertTrue(np.array_equal(rgb, decode(p)))
            occlude(rgb, [0, -450, -450, 3, 32, 1])
            action = dict(
                split="train", frames=90, ticks=[0] * 90, frame=44, kind="strike"
            )
            state = labels([action], "original", p)
            self.assertEqual(STATES[state[46]], "strike")
            self.assertEqual(STATES[labels([action], "covered", p)[46]], "obstructed")
            whiff = dict(action, kind="whiff", ticks=[0] * 80 + [4] * 10)
            state = labels([whiff], "covered", p)
            self.assertEqual(
                [STATES[state[i]] for i in (50, 70, 85)],
                ["practice", "stationary", "empty"],
            )
            with self.assertRaises(ValueError):
                labels([dict(action, split="test")], "original", p)
