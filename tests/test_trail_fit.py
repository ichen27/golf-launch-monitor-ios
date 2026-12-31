import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision.trail_fit import LAUNCH, check, fit, inputs, predict
from vision.trail_fit import _train_model_archived as train_model
from vision.trail_score import summary


class TrailTest(unittest.TestCase):
    def test_only_stage_requested_calibration_and_clear_it_on_rebuild(self):
        script = (
            Path(__file__).resolve().parents[1] / "tests/archived-stage-fixtures.sh"
        )
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            (folder / "Fixtures").mkdir()
            model = folder / "Model.json"
            regression = fit(np.ones((8, 34)), np.ones((8, 8)), LAUNCH, 1.0)
            family = dict(
                simple=regression, motion=regression, use=[False] * 8, speedScale=1.0
            )
            model.write_text(json.dumps(dict(version=2, driver=family, iron=family)))
            staged = folder / "App/Experimental/TrailFit.json"

            def build(path):
                return subprocess.run(
                    ["bash", str(script)],
                    env={
                        "PATH": os.environ["PATH"],
                        "TARGET_BUILD_DIR": tmp,
                        "UNLOCALIZED_RESOURCES_FOLDER_PATH": "App",
                        "SRCROOT": tmp,
                        "TRAIL_FIT": path,
                    },
                    capture_output=True,
                )

            self.assertEqual(build(str(model)).returncode, 0)
            self.assertEqual(staged.read_bytes(), model.read_bytes())
            self.assertEqual(build("").returncode, 0)
            self.assertFalse(staged.exists())
            model.write_text('{"version": 2}')
            self.assertNotEqual(build(str(model)).returncode, 0)
            model.write_text(json.dumps(dict(version=1, driver=family, iron=family)))
            self.assertNotEqual(build(str(model)).returncode, 0)
            self.assertNotEqual(build(str(folder / "Missing.json")).returncode, 0)

    def test_separation(self):
        row = dict(ref=dict(seed=10, split="train"))
        with self.assertRaises(ValueError):
            check([row, row], "train")
        with self.assertRaises(ValueError):
            check([row], "test")
        with self.assertRaises(ValueError):
            train_model([row], [dict(ref=dict(seed=10, split="dev"))])

    def test_launch_control_cannot_see_contact(self):
        rng = np.random.default_rng(914)
        x = rng.normal(size=(40, 34))
        y = rng.normal(size=(40, 8))
        model = fit(x, y, LAUNCH, 1.0)
        a = inputs([41, 15, 3])
        b = inputs([41, 15, 3] + [1] * 25)
        np.testing.assert_array_equal(predict(model, a), predict(model, b))
        with self.assertRaises(ValueError):
            inputs([1, 2, float("nan")])

    def test_spin_vector_recovers_rpm_and_signed_axis(self):
        x = np.stack([inputs([v, 13, 0]) for v in range(45, 68)])
        y = np.zeros((len(x), 8))
        y[:, 6] = 50 * x[:, 0]
        y[:, 7] = -24
        model = fit(x, y, LAUNCH, 1.0, vector=True)
        np.testing.assert_allclose(predict(model, x), y)
        np.testing.assert_allclose(predict(model, x[2]), y[2])
        with self.assertRaises(ValueError):
            inputs([0, 12, -2])

    def test_no_read_counts_against_attempts(self):
        rows = [
            dict(
                ref=dict(
                    seed=5 + i,
                    split="test",
                    club="Driver",
                    miss=bool(i),
                    speed=95,
                    path=0,
                    face=2,
                    side=12,
                    height=6,
                    loft=14,
                    shot=[126, 13, 0, 3000, 4],
                ),
                pred={},
            )
            for i in range(2)
        ]
        s = summary(rows, {})["all"]
        self.assertEqual((s["attempts"], s["whiffs"], s["false_launches"]), (1, 1, 0))
        self.assertEqual(s["contact_pass"], 0)
        self.assertEqual(
            s["error"]["lateral_mm"],
            dict(reads=0, mae=None, control_mae=None, launch_only_mae=None),
        )
        self.assertEqual(s["launch_only_spin_pass"], 0)

    @staticmethod
    def scored_example():
        def constant(values):
            return dict(
                columns=[0], center=[0], scale=[1], weights=[[0]] * 8, bias=values
            )

        model = dict(
            driver=dict(
                simple=constant([93, 2, 1, 7, 1, 13, 3300, -1]),
                motion=constant([95, 0, 2, 10, 5, 14, 3010, 4]),
                use=[True] * 8,
                speedScale=1.02,
            )
        )
        ref = dict(
            seed=10,
            split="test",
            club="Driver",
            miss=False,
            speed=95,
            path=0,
            face=2,
            side=12,
            height=6,
            loft=14,
            shot=[126, 13, 0, 3000, 4],
        )
        launch = [126 * 0.44704 / 1.02, 13, 0]
        pred = dict(
            launch=launch,
            trail=launch + [0] * 25,
            speed_mps=126 * 0.44704,
            elevation_deg=13,
            azimuth_deg=0,
            club_mps=95 * 0.44704,
            path_deg=0,
            face_deg=2,
            lateral_mm=10,
            height_mm=5,
            loft_deg=14,
            spin_rpm=3010,
            axis_deg=4,
        )
        return model, ref, pred

    def test_matched_contacts_and_spin_include_boundary_but_not_missing_reads(self):
        model, ref, pred = self.scored_example()
        launch = {
            k: pred[k] for k in ("launch", "speed_mps", "elevation_deg", "azimuth_deg")
        }
        rows = [
            dict(ref=ref, pred=pred),
            dict(ref=dict(ref, seed=11, side=0, height=0), pred=launch),
            dict(ref=dict(ref, seed=12), pred={}),
            dict(ref=dict(ref, seed=13, miss=True), pred=launch),
        ]
        s = summary(rows, model)["all"]
        self.assertEqual(
            (s["attempts"], s["false_launches"], s["launch_pass"]), (3, 1, 2)
        )
        self.assertEqual((s["center_all"], s["center_matched"]), (1, 0))
        self.assertEqual(
            (s["paired_contact"], s["contact_pass"], s["launch_only_contact_pass"]),
            (1, 1, 1),
        )
        self.assertEqual(
            (s["paired_spin"], s["spin_pass"], s["launch_only_spin_pass"]), (1, 1, 1)
        )
        self.assertEqual(
            s["error"]["lateral_mm"],
            dict(reads=1, mae=2, control_mae=12, launch_only_mae=5),
        )
        self.assertEqual(
            s["error"]["height_mm"],
            dict(reads=1, mae=1, control_mae=6, launch_only_mae=5),
        )

    def test_disabled_height_and_abstained_spin_never_get_credit(self):
        model, ref, pred = self.scored_example()
        model["driver"]["use"][4] = False
        model["driver"]["motion"]["bias"][6] = 12500
        for key in ("height_mm", "spin_rpm", "axis_deg"):
            del pred[key]
        s = summary([dict(ref=ref, pred=pred)], model)["Driver"]
        self.assertEqual(s["error"]["lateral_mm"]["launch_only_mae"], 5)
        self.assertIsNone(s["error"]["height_mm"]["launch_only_mae"])
        for k in (
            "paired_contact",
            "launch_only_contact_pass",
            "paired_spin",
            "launch_only_spin_pass",
        ):
            self.assertEqual(s[k], 0)

    def test_swift_output_must_match_frozen_fit_and_raw_launch(self):
        model, ref, pred = self.scored_example()
        for change in (
            dict(lateral_mm=0),
            dict(spin_rpm=3000),
            dict(speed_mps=50),
            dict(azimuth_deg=2),
            dict(trail=[50] + pred["trail"][1:]),
        ):
            with self.subTest(change=change), self.assertRaises(ValueError):
                summary([dict(ref=ref, pred=dict(pred, **change))], model)
        model["driver"]["use"][3] = False
        with self.assertRaisesRegex(ValueError, "fall back"):
            summary([dict(ref=ref, pred=dict(pred, lateral_mm=7))], model)
