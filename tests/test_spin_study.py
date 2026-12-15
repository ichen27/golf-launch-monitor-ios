import csv
import tempfile
import unittest
from datetime import date
from pathlib import Path

import numpy as np

from spin_study import FEATURES, LABELS, compare, errors, inputs, records


class SpinStudyTests(unittest.TestCase):
    def test_common_shots_and_strict_time_split(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "source.csv"
            with path.open("w") as f:
                writer = csv.writer(f)
                writer.writerow(
                    [
                        "shot_key",
                        "activity",
                        "activity_date_et",
                        "reduced_accuracy",
                        *FEATURES,
                        *LABELS,
                    ]
                )
                for i in range(1, 7):
                    values = [90, 20, 0, 70, -2, 0, 25, 1, 4500, 2]
                    if i == 2:
                        values[4] = ""
                    writer.writerow(
                        [
                            str(i),
                            "Virtual range",
                            f"2026-01-0{i}",
                            "flag" if i == 3 else "",
                            *values,
                        ]
                    )
            counts, train, test = records(path, date(2026, 1, 5), [date(2026, 1, 4)])
            self.assertEqual(counts, {"train": 3, "test": 1})
            self.assertEqual((len(train), len(test)), (1, 1))
            self.assertEqual(len(compare(train, test)), 6)
            with path.open("a") as f:
                csv.writer(f).writerow(
                    ["1", "Virtual range", "2026-01-05", "", *values]
                )
            with self.assertRaisesRegex(ValueError, "Duplicate"):
                records(path, date(2026, 1, 5), [])

    def test_face_features_stay_out_of_motion_model(self):
        x = np.array([[100, 20, 2, 75, -4, 1, 26, 3], [100, 20, 2, 75, -4, 1, 19, -3]])
        sets = inputs(x)
        for key in ["launch", "launch + motion"]:
            np.testing.assert_array_equal(sets[key][0], sets[key][1])
        full = sets["launch + motion + face"]
        self.assertAlmostEqual(full[0, -2], 37.5)
        self.assertAlmostEqual(full[0, -1], -full[1, -1])

    def test_axis_wrap(self):
        q = np.radians(179)
        pred = np.array([[np.cos(q), np.sin(q)]]) * 5000
        result = errors(pred, np.array([[5100, -179]]))
        np.testing.assert_allclose(result["mean_absolute"], [100, 2])
