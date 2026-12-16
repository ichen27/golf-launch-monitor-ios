import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from vision.strike_spin_trial import inputs, labels, measure, project, read


class StrikeSpinTrialTests(unittest.TestCase):
    def test_supervision_roundtrip_and_masked_head(self):
        launch = dict(speed_mps=50, elevation_deg=22, azimuth_deg=2)
        x = inputs(launch)
        self.assertEqual(x[:3], [1.0, 0.88, 0.2])
        self.assertEqual(x[3:], [0.0] * 25)
        ref = dict(
            **launch,
            spin_rpm=4220,
            axis_deg=-14,
            attack_deg=-4,
            loft_deg=23,
            lateral_mm=7,
            height_mm=-3,
        )
        self.assertEqual(inputs(ref), x)
        baseline = np.array([[50 / 0.44704, 22, 2, 6000, 0]])
        values, used = project(np.array([labels(ref)]), baseline, "standard")
        self.assertEqual(used, 1)
        np.testing.assert_allclose(values[0, 3:], [4220, -14])

    def test_soft_or_extreme_outputs_keep_existing_spin(self):
        base = np.array([[50 / 0.44704, 12, 2, 1500, -5]] * 4)
        base[3, 1] = 0
        outputs = np.array([[0.1, 0], [-1, 0], [4, 1], [1, 0]])
        standard, count = project(outputs, base, "standard")
        self.assertEqual(count, 0)
        np.testing.assert_equal(standard, base)
        wide, count = project(outputs, base, "extended")
        self.assertEqual(count, 1)
        np.testing.assert_allclose(wide[0, 3:], [400, 0])
        np.testing.assert_equal(wide[1:], base[1:])

    def test_separate_recovered_reads_from_paired_scores(self):
        shots = np.array([[110.0, 17, 2, 4120, -2]] * 2)
        groups = dict(all=np.array([True, False]), recovered=np.array([False, True]))
        target = shots.copy()
        target[0, 3] = 4000
        result = measure(target, np.zeros((2, 2)), shots, groups)
        self.assertEqual(result["all"]["n"], 1)
        self.assertEqual(result["all"]["rpm"], 120)
        self.assertEqual(result["recovered"]["rpm"], 0)

    def test_reject_split_leakage_optical_and_duplicates(self):
        row = dict(
            ref=dict(seed=30_105_000, panel="core"),
            split="train",
            optical=False,
            tilt=58,
            shutter=6000,
            pred=dict(speed_mps=50),
        )
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "rows"
            path.write_text(json.dumps(row))
            self.assertEqual(read(path, "train"), [row])
            for split in ["dev", "test", "confirm", "approach"]:
                with self.assertRaises(ValueError):
                    read(path, split)
            for records in [
                [dict(row, optical=True)],
                [row, row],
                [dict(row, ref=dict(seed=30_104_999, panel="core"))],
            ]:
                path.write_text("\n".join(map(json.dumps, records)))
                with self.assertRaises(ValueError):
                    read(path, "train")
