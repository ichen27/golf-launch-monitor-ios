"""CPU tests exercise renderer boundaries. They do not run Kit or render USD."""

import json
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace

import numpy as np

from flight import RADIUS
from vision import omni_exposure
from vision.lead_physics import camera, dataset, rtx


class LeadShutter(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.out = Path(temp.name)
        self.lead = SimpleNamespace(
            r=SimpleNamespace(omni_exposure=omni_exposure),
            sweep=SimpleNamespace(sensor_luma=lambda rgb, *args: rgb[:, :, 0]),
        )
        cam = camera.camera(np.random.default_rng(4), 0)
        times = (np.array(camera.TICKS) + 0.275) / camera.FPS
        frames = camera.labels(
            cam,
            times,
            lambda t: [30 * max(0, t), 0, RADIUS],
            lambda t: [22 * t, 0, 0.04],
            readout_s=0.001,
            exposure_s=0.001,
            visible=np.ones((37, 2), bool),
        )
        self.spec = dict(
            camera=cam,
            frames=frames,
            review_only=True,
            diagnostic=False,
            venue="Bay",
            seed=2,
            level=1,
            samples=3,
            clip_id="c1",
            motion_id="s06_1",
            split="train",
            stage_sha256="0" * 64,
        )

    def test_clock_rolling_exposure_and_unknown_visibility(self):
        codes, weights = rtx._schedule(self.lead, self.spec)
        self.assertEqual(codes.shape, (37, 3))
        self.assertAlmostEqual(codes[12, 1], 324.275)
        np.testing.assert_allclose(weights.sum(axis=1), 1)
        self.assertGreater(weights[0, 0], weights[-1, 0])

        def sample(code):
            return np.broadcast_to(
                np.uint8(round(20 + 3 * (code - 310))), (540, 960, 3)
            )

        path = rtx.capture(self.lead, self.spec, self.out, sample)
        rec = json.loads(path.read_text())
        self.assertTrue(rec["review_only"])
        self.assertEqual(rec["renderer"]["source"], rtx.REVISION)
        self.assertEqual(dataset.pixels(self.out, "c1").shape, dataset.SHAPE)
        result = dataset.audit(self.out)["coverage"]["train"]
        self.assertEqual(result["ball_targets"] + result["club_targets"], 0)
        self.assertGreater(result["ball_unknown"], 0)

    def test_reject_obstruction_and_split_changes(self):
        with self.assertRaisesRegex(ValueError, "Home"):
            rtx._schedule(self.lead, dict(self.spec, venue="Home"))
        with self.assertRaisesRegex(ValueError, "motion split"):
            rtx._schedule(self.lead, dict(self.spec, split="test"))
        dataset.write_clip(
            self.out,
            "a-Home-1",
            "s00_0",
            "train",
            np.zeros(dataset.SHAPE, np.uint8),
            self.spec["frames"],
            self.spec["camera"],
        )
        self.assertTrue(dataset.audit(self.out)["diagnostic"])
        with self.assertRaisesRegex(ValueError, "diagnostic"):
            dataset.review_targets(self.out, "a-Home-1")

    def test_scene_and_trajectory_hashes(self):
        folder = self.out / "scenes" / "c1"
        folder.mkdir(parents=True)
        trajectory = folder / "trajectory.json"
        trajectory.write_text("[]")
        spec = dict(
            self.spec,
            schema="dimple-lead-stage-v1",
            plan_sha256="1" * 64,
            model_sha256="2" * 64,
            trajectory_sha256=dataset._digest(trajectory),
        )
        path = folder / "scene.json"
        path.write_text(json.dumps(spec))
        case = dict(
            id="c1",
            motion="s06_1",
            split="train",
            diagnostic=False,
            sha256=dataset._digest(path),
        )
        (self.out / "collection.json").write_text(
            json.dumps(
                dict(
                    schema="dimple-lead-collection-v1",
                    review_only=True,
                    reference=rtx.REVISION,
                    cases=[case],
                    plan_sha256=spec["plan_sha256"],
                    model_sha256=spec["model_sha256"],
                )
            )
        )
        self.assertEqual(spec, rtx._spec(folder))
        trajectory.write_text("invalid")
        with self.assertRaisesRegex(ValueError, "review collection"):
            rtx._spec(folder)
        trajectory.write_text("[]")
        path.write_text(json.dumps(dict(spec, seed=3)))
        with self.assertRaisesRegex(ValueError, "review collection"):
            rtx._spec(folder)
