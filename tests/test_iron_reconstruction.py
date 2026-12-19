import unittest

import numpy as np

from vision.iron_history import history, update
from vision.iron_reconstruction import _allowed, _bounded, calibrate, reconstruct
from vision.iron_replay_score import compare


def row(i, view="trail"):
    return dict(
        id=str(i),
        view=view,
        day=f"2026-01-{i:02d}",
        delivery=dict(
            club="7 Iron",
            clubSpeed=75,
            dynamicLoft=22,
            face=1,
            path=2,
            attack=-4,
            side=-3,
            height=1,
        ),
        launch=dict(speed=102, loft=18, direction=2),
    )


class ReconstructionTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.train = [row(i) for i in range(1, 13)]
        cls.dev = [row(13)]
        cls.model = calibrate(cls.train, cls.dev)

    def test_preserves_direction_and_limits(self):
        r = row(14)
        a = reconstruct(
            r, self.model, motion=dict(id=r["id"], clubSpeed=84, sensitivity_mph=6)
        )
        self.assertTrue(_allowed(a["delivery"]))
        for k in ("path", "attack", "face"):
            self.assertEqual(a["delivery"][k], r["delivery"][k])
        out = _bounded(np.array([74, 20, 0, 0]), np.array([74, 20, 32, 17]))
        self.assertAlmostEqual(np.hypot(out[2] / 32, out[3] / 17), 1.04)
        self.assertAlmostEqual(out[2] / 32, out[3] / 17)

    def test_excludes_leaks_and_wrong_camera(self):
        for r in [
            row(12),
            row(13),
            row(14, "lead"),
            dict(row(14), reference={}),
            dict(row(14), launch=dict(spin=3000)),
            dict(row(14), delivery=dict(row(14)["delivery"], spin=20)),
        ]:
            with self.assertRaises(ValueError):
                reconstruct(r, self.model)
        for data in [[row(11)], [dict(row(14), day=row(12)["day"])]]:
            with self.assertRaises(ValueError):
                calibrate(self.train, data)
        with self.assertRaises(ValueError):
            reconstruct(row(14, "behind"), self.model, face=dict(id="14"))
        with self.assertRaises(ValueError):
            reconstruct(row(14), self.model, motion=dict(id="13"))
        with self.assertRaises(ValueError):
            reconstruct(dict(row(14, "behind"), trace=[1, 2]), self.model)

    def test_missing_evidence_and_repeated_id(self):
        r = dict(row(15), launch=None)
        self.assertEqual(reconstruct(r, self.model)["delivery"], r["delivery"])
        self.assertIsNone(reconstruct(dict(r, delivery=None), self.model)["delivery"])
        with self.assertRaises(ValueError):
            history(self.train + self.train)
        archive = history(self.train)
        self.assertRaises(ValueError, update, row(14), row(15), archive)
        self.assertRaises(ValueError, update, row(11), row(11), archive)

    def test_height_conditioning_without_invented_speed(self):
        training = [
            dict(q, delivery=dict(q["delivery"], clubSpeed=None, height=5))
            for q in self.train
        ]
        r = row(15)
        result = update(r, r, history(training))
        self.assertEqual(result["delivery"]["clubSpeed"], 75)
        self.assertGreater(result["delivery"]["height"], 1)
        self.assertNotIn("clubSpeed", result["support"])

    def test_preserves_attempts_and_separates_inferred_from_measured(self):
        labels = [dict(row(i), spin=4000, axis=1) for i in [1, 2]]
        predictions = [
            dict(
                id=str(i),
                view="trail",
                baseline=dict(labels[i - 1], spin=3550),
                combined=dict(labels[i - 1], spin=4050) if i == 1 else None,
            )
            for i in [1, 2]
        ]
        panel = compare(labels, predictions, "combined")["panels"][0]
        self.assertEqual(panel["spin_changes"]["n"], 1)
        self.assertEqual(panel["spin_changes"]["mean_gain"], 400)
        gate = panel["joint"]["spin"]
        self.assertEqual(
            (gate["passed"], gate["supported_passed"], gate["no_read"]), (1, 0, 1)
        )
        for rows in [predictions[:1], predictions + predictions]:
            with self.assertRaises(ValueError):
                compare(labels, rows, "combined")
