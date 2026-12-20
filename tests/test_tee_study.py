"""Unseen bag design, optical features and controls on disposable examples."""

import unittest

import numpy as np

from vision.tee_capture import control
from vision.tee_registration import extract, fit, predict
from vision.tee_score import stats, verify_design
from vision.tee_study import engine, poses, schedule


class TeeStudyTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.names = engine(None)
        cls.rows = schedule(cls.names, "discarded-test-key")

    def test_schedule(self):
        rows = self.rows
        verify_design(rows)
        self.assertEqual(len(rows), 858)
        self.assertEqual(len([r for r in rows if r["split"] == "test"]), 156)
        self.assertEqual(len({r["seed"] for r in rows}), 858)
        alt = schedule(self.names, "different-key")
        self.assertFalse({r["seed"] for r in rows} & {r["seed"] for r in alt})
        for field, value in (
            ("id", rows[1]["id"]),
            ("seed", rows[1]["seed"]),
            ("club", "unknown"),
            ("split", "test"),
        ):
            with self.subTest(field=field), self.assertRaises(ValueError):
                verify_design([dict(rows[0], **{field: value}), *rows[1:]])

    def test_every_club_from_deck_and_high_tee(self):
        rows = [
            r for r in self.rows if r["split"] == "train" and r["teeMM"] in (0, 102)
        ]
        self.assertEqual(
            {(r["club"], r["teeMM"]) for r in rows},
            {(n, h) for n in self.names for h in (0, 102)},
        )
        for r, event in zip(rows, engine(rows), strict=True):
            shot, uv = poses(r, event)
            self.assertEqual(set(uv), {"behind", "trail", "lead"})
            rest, last = shot["frames"][0], shot["frames"][-1]
            self.assertAlmostEqual(rest["ball"][2], 0.021335 + r["teeMM"] / 1000)
            self.assertGreater(last["ball"][0], 0)
            paired = control(last, rest, shot["miss_offset"])
            self.assertEqual(paired["ball"], rest["ball"])
            self.assertNotEqual(paired["head"], last["head"])
            self.assertGreater(last["ball"][0], 0)

    def test_motion_features_and_logistic_direction(self):
        y, x = np.ogrid[:192, :192]
        f = np.zeros((7, 192, 192, 3), dtype=np.uint8)
        f[:, (x - 92) ** 2 + (y - 108) ** 2 < 49] = 255
        stationary, loc = extract(f)
        self.assertLess(np.linalg.norm(loc[:2] - [92, 108]), 2)
        f[4:] = 0
        departed, _ = extract(f)
        train = np.tile(
            np.stack([departed, stationary])[None, :, None, :], (6, 1, 3, 1)
        )
        model = fit(train)
        shuffled = np.array([stationary, departed, departed, stationary])
        np.testing.assert_array_equal(
            predict(model, shuffled), [False, True, True, False]
        )
        with self.assertRaises(ValueError):
            extract(f[:6])

    def test_include_every_missed_strike_and_false_trigger(self):
        labels = [dict(club="driver", teeMM=0), dict(club="iron", teeMM=102)]
        pred = np.zeros((2, 2, 3), dtype=bool)
        pred[0, 0, 0] = pred[1, 1, 2] = True
        stats_out = stats(labels, pred)
        self.assertEqual(
            stats_out["total"],
            dict(attempts=6, registered=1, missed=5, practice_false=1),
        )
        self.assertEqual(stats_out["club"]["iron"]["lead"]["practice_false"], 1)
        self.assertEqual(stats_out["height"]["ground"]["behind"]["registered"], 1)
