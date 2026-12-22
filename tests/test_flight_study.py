import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path
from unittest.mock import Mock, patch

import numpy as np

from vision import flight_observations as obs
from vision import flight_optics as optics
from vision import flight_study as study
from vision.flight_score import angles, score, summary


class StudyTests(unittest.TestCase):
    def test_every_variant_keeps_its_family_and_review_input_is_rejected(self):
        rows = list(study.inventory())
        result = study.check(rows, three_views=True)
        self.assertEqual(
            result["families"],
            len(study.DETECTOR) + len(study.CORRECTION) + len(study.DEVELOPMENT) + 1,
        )
        self.assertFalse(set(study.DETECTOR) & set(study.CORRECTION))
        self.assertTrue(
            all(r["split"] == "dev" for r in rows if r["dataset"] == "divot")
        )
        train = [r for r in rows if r["split"] == "train"]
        for bad in (
            dict(train[0], file="FullShot/All-Behind.mp4"),
            dict(train[0], dataset="divot"),
            dict(train[0], seed=study.ORIGINAL),
        ):
            with (
                patch.object(obs, "fit") as fitting,
                self.assertRaisesRegex(ValueError, "inventory"),
            ):
                study._train_archived(None, [bad] + train[1:], None)
            fitting.assert_not_called()
        with self.assertRaisesRegex(ValueError, "shared family_id"):
            study.check(
                rows + [dict(train[0], split="dev", event_id="extra", seed=999)]
            )

    def test_projection_and_mount_have_the_same_rest_and_handedness(self):
        cases = [optics.sample(223, v) for v in optics.VIEWS]
        for camera, xyz, v in cases:
            np.testing.assert_allclose(v, cases[0][-1])
            np.testing.assert_allclose(xyz, cases[0][1])
            mount = obs.mount("dev", camera, [])
            x, y, z = mount["rest"]
            expected = optics.MID + np.array([x, -y]) * camera["focal"] / z
            np.testing.assert_allclose(
                optics.project(camera, optics.REST)[:2], expected
            )
            self.assertAlmostEqual(
                np.dot(mount["up"], mount["rest"]) + mount["height"], optics.RADIUS
            )
            self.assertEqual(
                set(mount),
                {"height", "focal", "up", "forward", "rest", "id", "observations"},
            )

    def test_unseen_photometric_variants_use_image_brightness(self):
        image = np.full((540, 960), 55, dtype=np.uint8)
        image[0, 0] = 255
        self.assertEqual(obs.exposure_arm(image), "mixed")
        image[:128, :] = 205
        self.assertEqual(obs.exposure_arm(image), "day")

    def test_localizer_returns_zero_or_one_valid_point_per_tick(self):
        model, refiner = Mock(), Mock()
        model.predict_proba.return_value = np.array(
            [[0.3, 0.7], [0.1, 0.9], [0.05, 0.95], [0.05, 0.95], [0.9, 0.1]]
        )
        refiner.predict.return_value = np.tile([0, 0, 1], (5, 1))
        rows = obs.observe(
            [
                (j, x, y, 8, [])
                for j, x, y in [
                    (1, 4, 6),
                    (1, 6, 7),
                    (2, 959.6, 10),
                    (3, 10, 539.8),
                    (4, 60, 10),
                ]
            ],
            (model, refiner, {}),
        )
        self.assertEqual(rows, [[1 / 240, 6, 7, 8, 0.9]])
        self.assertEqual(obs.observe([], None), [])

    def test_only_resolved_strikes_enter_error_means(self):
        cam, positions, v = optics.sample(1278, "behind")
        key = dict(
            camera=cam,
            positions=positions[:, 2],
            velocity=v,
            id="a",
            control=False,
            arm="auto",
        )
        item = dict(
            input=dict(id="a", observations=[]),
            native=dict(id="a", count=0, result="noFit"),
        )
        no_read = score(item, key)
        hit = dict(
            no_read,
            status="resolved",
            native_abs=[1, 2, 3],
            model_abs=[1, 1, 1],
            position_cm=1.23,
        )
        rows = summary(
            [no_read, hit, dict(hit, status="tentative"), dict(hit, control=True)]
        )
        self.assertEqual(
            [
                rows[k]
                for k in (
                    "attempts",
                    "resolved",
                    "tentative",
                    "no_fit",
                    "controls",
                    "false_resolved",
                )
            ],
            [3, 1, 1, 1, 1, 1],
        )
        self.assertEqual(rows["native_mae"], [1, 2, 3])
        self.assertEqual(angles([1, -1, 0])[2], -45)
        self.assertIsNone(summary([no_read])["position_mae_cm"])
        with self.assertRaisesRegex(ValueError, "match"):
            score(item, dict(key, id="b"))

    def test_missing_solver_results_stop_the_run(self):
        with (
            tempfile.TemporaryDirectory() as t,
            patch("subprocess.run", return_value=Mock(returncode=0, stdout="")),
        ):
            with self.assertRaisesRegex(ValueError, "solver output"):
                study.geometry(Path(t) / "solver", [{"id": "one"}])

    @unittest.skipUnless(find_spec("cv2"), "Requires OpenCV")
    def test_sensor_arms_share_motion_and_empty_scene_stays_empty(self):
        camera, ticks, frames, y = optics.burst(112, "behind", "dim")
        _, _, bright, y2 = optics.burst(112, "behind", "lit")
        np.testing.assert_array_equal(y["positions"], y2["positions"])
        # Independent draws share noise outside the separately lit sphere.
        for _ in range(3):
            a, b = next(frames), next(bright)
            self.assertGreater(np.count_nonzero(a != b), 10)
            self.assertLess(np.count_nonzero(a != b), 600)
        _, _, _, control = optics.burst(112, "behind", "dim", True)
        self.assertTrue(np.all(control["positions"] == optics.REST))
        empty = (np.zeros((540, 960), np.uint8) for _ in ticks)
        self.assertEqual(obs.candidates(camera, ticks, empty)[0], [])
        with self.assertRaises(ValueError):
            obs.candidates(camera, ticks[::2], [])
        with self.assertRaises(ValueError):
            optics.sensor(a, "lit", np.random.default_rng(3))
