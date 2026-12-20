"""Reference-label tests without recorded shots or private USD assets."""

import csv
import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision.range_labels import FPS, MID, angles, clock, export, project

CAMERA = {
    "width": 960,
    "height": 540,
    "eye": [-2, 0, 1],
    "matrix": [[0, 1, 0], [0, 0, 1], [1, 0, 0]],
    "focal": 600,
}
OFFSETS = (np.arange(8) - 3.5) * 0.00025


class RangeLabelsTests(unittest.TestCase):
    def test_sharp_and_central_clocks(self):
        frames, samples = clock(OFFSETS)
        self.assertEqual(samples.shape, (25, 8))
        np.testing.assert_allclose(frames[[0, MID, -1]], [-0.05, 0, 0.05])
        np.testing.assert_allclose(samples[MID], OFFSETS)
        np.testing.assert_allclose(np.diff(samples, axis=0), 1 / FPS)
        for bad in ([], [0] * 8, OFFSETS * 8, OFFSETS * np.nan, OFFSETS[::-1]):
            with self.assertRaises(ValueError):
                clock(bad)

    def test_downrange_right_up_and_offscreen(self):
        px, depth = project(CAMERA, [[0, 0, 1], [0, 0.2, 1.2], [2, 0, 0], [0, -2, 1]])
        np.testing.assert_allclose(
            px, [[479.5, 269.5], [539.5, 209.5], [479.5, 419.5], [-120.5, 269.5]]
        )
        np.testing.assert_allclose(depth, [2, 2, 4, 2])
        np.testing.assert_allclose(angles([1, 1, -np.sqrt(2)]), [45, -45])
        with self.assertRaises(ValueError):
            project(CAMERA, [-2, 0, 0])
        with self.assertRaises(ValueError):
            project(dict(CAMERA, matrix=-np.eye(3)), [[0, 0, 0]])

    def test_synthetic_iron_with_fractional_keys(self):
        try:
            from pxr import Usd, UsdGeom
        except ImportError:
            self.skipTest("OpenUSD is optional")
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "animated").mkdir()
            stage = Usd.Stage.CreateNew(str(root / "animated" / "Iron.usdc"))
            stage.SetStartTimeCode(0)
            stage.SetEndTimeCode(40)
            stage.SetTimeCodesPerSecond(FPS)
            UsdGeom.SetStageUpAxis(stage, "Y")
            UsdGeom.SetStageMetersPerUnit(stage, 1)
            shift = UsdGeom.Xform.Define(stage, "/Equipment").AddTranslateOp()
            for key in [0, 40]:
                shift.Set((1 + (key - 20) * 0.1, 1.0, 0.8), key)
            for name, z in (("Grip", -0.15), ("Butt", 0.1), ("Hosel", -0.80)):
                UsdGeom.Mesh.Define(stage, "/Equipment/Shaft/" + name).CreatePointsAttr(
                    [(0, 0, z)]
                )
            UsdGeom.Mesh.Define(stage, "/Equipment/Head/Grooves").CreatePointsAttr(
                [(0, -0.02, -0.02), (0, 0.02, -0.02), (0, 0.02, 0.02), (0, -0.02, 0.02)]
            )
            stage.GetRootLayer().Save()
            shot = dict(
                impact=20, fps=FPS, ball_m=[1, 0.021335, 0.8], velocity_mps=[35, 10, 2]
            )
            (root / "shot.json").write_text(json.dumps(shot))
            plan = dict(
                camera=CAMERA,
                fps=FPS,
                frames=25,
                impact_index=MID,
                offsets_s=OFFSETS.tolist(),
            )
            rows = export(root, plan, root / "answers")
            hit = rows[MID]
            self.assertAlmostEqual(hit["clubhead_x_m"], 0)
            self.assertAlmostEqual(hit["clubhead_speed_mps"], 24)
            self.assertAlmostEqual(hit["face_deg"], 0)
            self.assertAlmostEqual(hit["grip_end_y_m"], -0.15)
            self.assertAlmostEqual(hit["ball_z_m"], 0.021335)
            self.assertEqual(rows[MID - 1]["ball_speed_mps"], 0)
            self.assertEqual(hit["ball_vy_mps"], 2)
            self.assertAlmostEqual(rows[MID + 1]["ball_vz_mps"], 10 - 9.81 / FPS)

            with (root / "answers" / "samples.csv").open() as f:
                samples = list(csv.DictReader(f))
            self.assertEqual(len(samples), 200)
            self.assertAlmostEqual(
                float(samples[8 * MID]["clubhead_x_m"]), 24 * OFFSETS[0]
            )
            self.assertEqual(float(samples[8 * MID + 3]["ball_speed_mps"]), 0)
            self.assertGreater(float(samples[8 * MID + 4]["ball_speed_mps"]), 0)
