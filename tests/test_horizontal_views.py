import json
import unittest

import numpy as np

from vision.horizontal_views import MOUNTS, READINGS, compact, detail, score
from vision.impact_views import VIEWS, setup, trial


class HorizontalViewTests(unittest.TestCase):
    def test_right_is_positive_across_looking_downrange(self):
        swing, t = trial(104)
        for name, back, across in [("mild", 1.65, 0.60), ("across", 1.45, 0.70)]:
            cam, _ = setup(MOUNTS[name], swing, np.random.default_rng(1))
            np.testing.assert_allclose(cam.eye, [-back, across, 0.89])
            self.assertNotIn(name, VIEWS)
        self.assertEqual(MOUNTS["close"][0], MOUNTS["across"][0])
        self.assertEqual(MOUNTS["close"][1], VIEWS["range"][1])
        control = detail(swing, t["seed"], MOUNTS["range"], 0.001)
        near = detail(swing, t["seed"], MOUNTS["across"], 0.001)
        self.assertGreater(near[0], control[0])
        self.assertGreater(near[2], control[2])
        self.assertFalse(near[3])

    def test_failed_model_and_missing_track_stay_distinct(self):
        raw = dict(launch={}, clubError="Experimental club model unavailable.")
        self.assertEqual(compact(raw)["club_status"], "model_unavailable")
        raw["clubError"] = "Club model unavailable."
        self.assertEqual(compact(raw)["club_status"], "model_unavailable")
        raw["clubError"] = "No clear clubhead path. Try brighter lighting."
        self.assertEqual(compact(raw)["club_status"], "no_path")
        raw["clubError"] = "Unrecognized error."
        with self.assertRaises(ValueError):
            compact(raw)

    def test_no_unpaired_trials(self):
        rows = json.loads(READINGS.read_text())
        with self.assertRaises(ValueError):
            score(rows[:-1])
        del rows[0]["views"]["close"]
        with self.assertRaises(ValueError):
            score(rows)

    def test_saved_replay(self):
        results = score(json.loads(READINGS.read_text()))
        self.assertEqual([v["paths"] for v in results.values()], [11, 9, 7, 4, 9, 8])
        self.assertEqual(sum(v["model_unavailable"] for v in results.values()), 16)
        for view in results.values():
            self.assertEqual((view["strikes"], view["whiffs"]), (24, 2))
            self.assertEqual(view["false_launch"], 0)
            self.assertEqual(view["front"], 0)
            self.assertEqual(view["optical"], 0)
            self.assertEqual(
                view["both"], results["range"]["both"] + view["gained"] - view["lost"]
            )
