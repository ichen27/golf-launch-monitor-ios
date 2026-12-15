"""Check calibrated launch, held-out pairing, model export and missed reads."""

import tempfile
import unittest
from pathlib import Path

import numpy as np
from sklearn.ensemble import ExtraTreesRegressor

from flight import RADIUS
from vision.dual_data import FORMATS, crop_at, identifiers, setup
from vision.dual_features import candidate_path, launch
from vision.dual_model import SEED, apply, load, save, spin_input, tree_fit
from vision.dual_study import paired, summarize


class CameraTests(unittest.TestCase):
    def test_stations_share_event_and_settings(self):
        event = dict(id="a", family="iron-1")
        self.assertNotEqual(identifiers(event, True), identifiers(event, False))
        with self.assertRaises(ValueError):
            setup("rear", np.random.default_rng(1), 0)
        for mode in FORMATS:
            cam = setup(mode, np.random.default_rng(412), 0.0038)
            center = cam.project([0, 0, RADIUS])[:2]
            offset = crop_at(cam, center)
            self.assertTrue(np.all(center - offset > 0))
            self.assertTrue(np.all(offset + [464, 192] <= [cam.width, cam.height]))
            origin = np.array([0, 0, RADIUS])
            v = np.array([42.0, -2.0, 15.0])
            path = []
            for i in range(7, 12):
                dt = (i - 6.1) / 240
                for _ in range(6):
                    point = (
                        origin
                        + v * dt * (1 - 0.003 * np.linalg.norm(v) * dt)
                        - [0, 0, 4.903325 * dt * dt]
                    )
                    u, w, d = cam.project(point)
                    scan = (
                        0.5 - (u + 0.5) / cam.width
                        if mode == "portrait"
                        else (w + 0.5) / cam.height - 0.5
                    )
                    dt = (i - 6.1) / 240 + cam.readout * scan
                path.append([i, u - offset[0], w - offset[1], d, 0.95])
            meta = dict(
                mode=mode,
                focal=cam.focal,
                club="7i",
                eye=cam.eye,
                matrix=cam.matrix,
                offset=offset,
                scan=cam.readout,
            )
            fit = launch(meta, np.array(path))
            self.assertAlmostEqual(fit[0], np.linalg.norm(v) / 0.44704, delta=1.0)
            self.assertAlmostEqual(fit[2], np.degrees(np.arctan2(-2, 42)), delta=0.5)

    def test_still_ball_overrules_an_unrelated_moving_path(self):
        r = [10, 10, 10, 0.9]
        frames = [[r] for _ in range(16)]
        for i in range(7, 16):
            frames[i].append([10 + 4 * (i - 5), 9, 9, 0.93])
        self.assertIsNone(candidate_path(frames, np.array([10, 10]), 10))
        for i in range(7, 16):
            frames[i] = frames[i][1:]
        self.assertEqual(len(candidate_path(frames, np.array([10, 10]), 10)), 9)


class ModelTests(unittest.TestCase):
    def test_numeric_export_matches_forest_and_checks_orientation(self):
        rng = np.random.default_rng(39)
        x = rng.normal(size=(180, 8))
        y = rng.normal(size=(180, 2))
        test = rng.normal(size=(12, 8))
        expected = (
            ExtraTreesRegressor(
                n_estimators=52,
                min_samples_leaf=4,
                max_features=0.62,
                max_depth=14,
                random_state=SEED,
                n_jobs=1,
            )
            .fit(x, y)
            .predict(test)
        )
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            (root / "ball").mkdir()
            for name in ("precision.pt", "dense-15.pt"):
                (root / "ball" / name).write_bytes(b"test")
            save(root, dict(axis=tree_fit(x, y)), np.zeros(3), "horizontal", {})
            models, _, _ = load(root, "horizontal")
            np.testing.assert_allclose(expected, apply(models["axis"], test))
            with self.assertRaises(ValueError):
                load(root, "portrait")
            (root / "ball/precision.pt").write_bytes(b"changed")
            with self.assertRaises(ValueError):
                load(root, "horizontal")

    def test_control_excludes_predicted_delivery_and_strike(self):
        x = np.zeros((2, 99))
        p = np.ones((2, 10))
        p[1, 3:] = 3.0
        control = spin_input(p, x, False)
        np.testing.assert_allclose(control[0], control[1])
        treated = spin_input(p, x, True)
        self.assertFalse(np.array_equal(treated[0], treated[1]))

    def test_count_missing_launches_controls_and_wrapped_axes(self):
        ref = [0.0] * 14
        ref[11] = -179
        row = ref.copy()
        row[11] = 179
        answer = dict(miss=False, values=ref)
        prediction = dict(
            values=row, geometry=row[:3], launchSpin=row[10:12], calibrated=row[-2:]
        )
        truth = {"a": answer, "b": answer, "c": dict(miss=True, values=None)}
        p = dict(a=prediction, b=None, c=prediction)
        h = dict(a=prediction, b=prediction, c=None)
        s = summarize(p, truth)
        self.assertEqual(
            (s["attempts"], s["noReads"], s["passed"], s["whiffs"], s["falseLaunches"]),
            (2, 1, 1, 1, 1),
        )
        self.assertEqual(s["mae"]["axis"], 2.0)
        self.assertEqual(s["spinFromLaunch"], [0.0, 2.0])
        pair = paired(p, h, truth)
        self.assertEqual(pair["common"], 1)
        self.assertEqual(pair["horizontalOnlyPass"], 1)
        with self.assertRaises(ValueError):
            paired(dict(a=None), h, truth)
        with self.assertRaises(ValueError):
            summarize({}, truth)


if __name__ == "__main__":
    unittest.main()
