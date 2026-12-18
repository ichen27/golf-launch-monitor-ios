"""Numerical and clock checks for the paired swing comparison."""

import csv
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision.swing_fidelity import body_metrics, compare
from vision.video_swing_rig import _NAMES


def poses(turn):
    xyz = np.zeros((len(turn), len(_NAMES), 3))
    angles = np.deg2rad(turn)
    axis = np.stack([np.cos(angles), np.zeros(len(turn)), -np.sin(angles)], axis=1)
    xyz[:, 13] = axis * 0.1
    xyz[:, 17] = -xyz[:, 13]
    for k, sign in [(6, 1), (10, -1)]:
        xyz[:, k] = [0, 0.5, 0.5] + sign * 0.2 * axis
        xyz[:, k + 1] = xyz[:, k] - [0, 0.25, 0]
        xyz[:, k + 2] = xyz[:, k + 1] - [0, 0.25, 0]
    return xyz


def export(path, xyz, clock):
    with path.open("w", newline="") as out:
        writer = csv.writer(out)
        columns = [
            f"{name}_{axis}_m" for name in [*_NAMES, "Clubhead"] for axis in "xyz"
        ]
        writer.writerow(["key", "position", "relative_s", *columns])
        for i, (point, t) in enumerate(zip(xyz, clock, strict=True)):
            writer.writerow(
                [
                    i,
                    {0: "P1", 2: "P7", 4: "P10"}.get(i, ""),
                    f"{t:.7f}",
                    *point.ravel(),
                    2 * t,
                    0,
                    0,
                ]
            )


class FidelityTests(unittest.TestCase):
    def test_body_angles_and_arm_length_units(self):
        xyz = poses([160, 190, 250, 320, 360])
        xyz[-1, 8] = xyz[-1, 7] + [0, 0, 0.25]
        metrics = body_metrics(xyz)
        for name in ("pelvis_deg", "shoulders_deg"):
            np.testing.assert_allclose(metrics[name], [0, 30, 90, 160, 200])
        np.testing.assert_allclose(metrics["spine_deg"], 45)
        np.testing.assert_allclose(metrics["lead_deg"], [0, 0, 0, 0, 90])
        np.testing.assert_allclose(metrics["trail_deg"], 0)
        np.testing.assert_allclose(metrics["wrist_arm_lengths"][-1], [0, -0.75, 0.25])
        scaled = body_metrics(1.5 * xyz + [4, 5, 6])
        for key, value in metrics.items():
            np.testing.assert_allclose(scaled[key], value, atol=1e-7)
        xyz[2, 7] = xyz[2, 6]
        with self.assertRaises(ValueError):
            body_metrics(xyz)

    def test_segments_include_impact_once_and_reject_shifted_frames(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            source, old, new = (
                folder / "take.npz",
                folder / "old.csv",
                folder / "new.csv",
            )
            clock = np.arange(-2, 3) / 240
            reference = poses([0, 10, 20, 30, 40])
            np.savez(source, t=clock, xyz=reference)
            export(old, poses([0, 10, 5, 40, 20]), clock)
            export(new, reference, clock)
            report = compare(source, old, new)
            speed = report["modeled_speeds_centered"]["revised"]["clubhead"]
            self.assertAlmostEqual(speed["p7_mps"], 2)
            self.assertAlmostEqual(speed["peak_mps"], 2)
            for key, (n, err) in {
                "all": (5, 9),
                "through_p7": (3, 5),
                "after_p7": (2, 15),
                "p7": (1, 15),
                "p10": (1, 20),
            }.items():
                part = report["segments"][key]
                self.assertEqual(part["keys"], n)
                self.assertAlmostEqual(part["previous"]["pelvis_deg"], err)
                self.assertAlmostEqual(part["revised"]["shoulders_deg"], 0)
            self.assertAlmostEqual(report["poses"]["p10"]["source"]["pelvis_deg"], 40)
            export(new, reference, clock + 1 / 240)
            with self.assertRaisesRegex(ValueError, "clock"):
                compare(source, old, new)
