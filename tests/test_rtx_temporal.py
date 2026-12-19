import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from vision import rtx_run
from vision import rtx_temporal as rt
from vision.rtx_data import labels
from vision.temporal_features import STRIKE


class RefitTests(unittest.TestCase):
    def test_no_strike_supervision_on_pass(self):
        for kind in ("whiff", "practice"):
            y = rt.target(np.arange(27), 17.95, kind)
            self.assertFalse(np.any(y == STRIKE))
        self.assertEqual(
            np.flatnonzero(
                rt.target(np.arange(27), 17.95, "strike") == STRIKE
            ).tolist(),
            list(range(19, 24)),
        )

    def test_threshold_and_extra_calls(self):
        probabilities = np.zeros(205)
        probabilities[[11, 66, 133]] = [0.44, 0.62, 0.62]
        rows = rt.counts_for(probabilities, [64.5])
        self.assertEqual(rows[0].tolist(), [1, 0, 2])
        self.assertEqual(rt.choose(rows), len(rows) - 1)
        self.assertEqual(rt.choose(np.array([[1, 0, 0], [1, 0, 0], [0, 1, 0]])), 1)

    def test_pair_never_resets_at_clock_boundary(self):
        truth = {
            k: dict(family="pair", frames=100, frame=50, club="7 iron", kind=kind)
            for k, kind in [("a", "whiff"), ("b", "strike")]
        }
        alerts = [
            dict(trigger=i, reason="none", accepted=False) for i in (42, 100, 151)
        ]
        streams = [
            dict(events=["a", "b"], view=v, results={"m": alerts}, frames=200)
            for v in rt.VIEWS
        ]
        scores = rt.summarize(rt.assess(truth, streams, "m"))
        self.assertEqual(
            (scores["tp"], scores["fp"], scores["extra"], scores["false_alarms"]),
            (3, 3, 3, 6),
        )
        with self.assertRaises(ValueError):
            rt.assess(truth, streams[1:], "m")

    def test_truth_closed_until_all_arms_return(self):
        with TemporaryDirectory() as d:
            root = Path(d)
            with self.assertRaises(ValueError):
                labels(root, "test")
            with self.assertRaises(ValueError):
                rtx_run.seals(root)
            (root / "frozen.json").write_text("{}")
            for arm in rtx_run.ARMS:
                (root / arm).mkdir()
                for name in ("predictions", "receipt"):
                    (root / arm / (name + ".json")).write_text("{}")
            seals = rtx_run.seals(root)
            (root / "temporal/predictions.json").write_text("[]")
            self.assertNotEqual(seals, rtx_run.seals(root))

    def test_invalid_pose_rejected(self):
        with self.assertRaises(ValueError):
            rt.playback([np.zeros((27, 1))], [[27]], "a")
