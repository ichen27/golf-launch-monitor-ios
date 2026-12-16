"""Pre-impact club study invariants, independent of private clips and assets."""

import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision.club_approach import features, join


class ClubApproachTests(unittest.TestCase):
    def test_geometry_only(self):
        setup = dict(
            eye=[-2.5, -0.3, 0.9],
            focal=677,
            matrix=np.eye(3),
            address=[200.0, 140.0],
        )
        trace = {
            "points": [{"x": 200 + i, "y": 172 - i * 6} for i in range(5)],
            "rmsPixels": 0.15,
        }
        before = features(setup, trace)
        self.assertEqual(before.shape, (28,))
        setup.update(club="Driver", teeMM=35, launch=[230, 18, 1], id=987)
        np.testing.assert_array_equal(features(setup, trace), before)
        trace["points"].pop()
        with self.assertRaises(ValueError):
            features(setup, trace)

    def test_no_read_whiff_and_split_isolation(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            for key, family, whiff in (
                ("a", "group", False),
                ("b", "group", True),
                ("c", "other", False),
            ):
                row = dict(
                    family=family, miss=whiff, values=None if whiff else list(range(14))
                )
                (folder / f"{key}.json").write_text(json.dumps(row))
            records = {"a": np.ones(28), "b": np.zeros(28), "c": None}
            seen = set()
            x, y, counts = join(records, folder, seen)
            self.assertEqual(x.shape, (1, 28))
            self.assertEqual(y.tolist(), [[3, 5, 7]])
            self.assertEqual(
                counts, dict(strikes=2, qualified=1, whiffs=1, whiff_traces=1)
            )
            with self.assertRaisesRegex(ValueError, "Overlapping"):
                join(records, folder, seen)
            with self.assertRaisesRegex(ValueError, "Unmatched"):
                join({"a": None}, folder, set())
