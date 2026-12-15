"""Synthetic windows for the portrait and horizontal ball models."""

import importlib.util
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision.dual_ball import (
    SHAPE,
    BallReader,
    frames_from,
    samples,
    schedule,
    training_data,
)
from vision.dual_data import identifiers

HAS_CV = importlib.util.find_spec("cv2") is not None
HAS_TORCH = importlib.util.find_spec("torch") is not None


def event(n):
    return {"id": str(n), "family": f"family-{n}", "split": "train"}


class ScheduleTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def write_rows(self, rows):
        (self.root / "train.jsonl").write_text(
            "".join(json.dumps(r) + "\n" for r in rows)
        )

    def test_controls_are_distinct_and_share_the_same_family(self):
        self.write_rows([event(n) for n in range(12)])
        rows = schedule(self.root, 11)
        self.assertEqual(len(rows), 13)
        self.assertEqual(len(set(k for k, _, _ in rows)), 13)
        self.assertEqual(
            [k for k, _, miss in rows if miss],
            [identifiers(event(i), True) for i in (0, 10)],
        )
        self.assertEqual(rows[0][1], rows[1][1])
        self.assertEqual(rows[-1][1], "family-10")
        self.assertEqual(schedule(self.root, 11), rows)

    def test_never_pad_with_another_split_or_repeat_families(self):
        for rows in (
            [event(1)],
            [event(1), event(1)],
            [event(1), dict(event(2), split="dev")],
        ):
            self.write_rows(rows)
            with self.assertRaises(ValueError):
                schedule(self.root, 2)

    @unittest.skipUnless(HAS_CV, "OpenCV required")
    def test_reject_mismatched_camera_and_answer(self):
        for name in ("inputs", "answers"):
            (self.root / "horizontal" / name / "train").mkdir(parents=True)
        label = self.root / "horizontal" / "answers" / "train" / "key.json"
        meta = self.root / "horizontal" / "inputs" / "train" / "key.json"
        label.write_text(json.dumps({"family": "a", "miss": False}))
        meta.write_text(json.dumps({"mode": "portrait"}))
        for family, miss, reason in (
            ("a", True, "key"),
            ("b", False, "key"),
            ("a", False, "format"),
        ):
            with self.assertRaisesRegex(ValueError, reason):
                training_data(self.root, "horizontal", [("key", family, miss)])

    @unittest.skipUnless(HAS_CV, "OpenCV required")
    def test_only_rear_windows_allow_missing_station(self):
        import cv2

        for mode, required in (("portrait", "trailArm"), ("horizontal", "rear")):
            folder = self.root / mode
            for name in ("inputs", "answers"):
                (folder / name / "train").mkdir(parents=True)
            meta = folder / "inputs" / "train" / "key.json"
            label = folder / "answers" / "train" / "key.json"
            label.write_text(
                json.dumps(dict(family="a", miss=False, dots=[[100, 100, 14]] * 16))
            )
            self.assertTrue(
                cv2.imwrite(
                    str(meta.with_suffix(".jpg")), np.zeros((3072, 464), np.uint8)
                )
            )
            for station in (None, "faceOn", "rear", "trailArm"):
                with self.subTest(mode=mode, station=station):
                    row = {"mode": mode}
                    if station is not None:
                        row["station"] = station
                    meta.write_text(json.dumps(row))
                    args = (self.root, mode, [("key", "a", False)])
                    if station == required or (
                        station is None and mode == "horizontal"
                    ):
                        dense, detail = training_data(*args)
                        self.assertEqual((len(dense[0]), len(detail[0])), (7, 5))
                    else:
                        with self.assertRaisesRegex(ValueError, "station"):
                            training_data(*args)


@unittest.skipUnless(HAS_CV, "OpenCV required")
class PatchTests(unittest.TestCase):
    def setUp(self):
        self.frames = np.broadcast_to(
            np.arange(16, dtype=np.uint8)[:, None, None], SHAPE
        ).copy()
        self.dots = np.tile(np.array([100.0, 101.0, 14.0]), (16, 1))

    def test_upright_grayscale_stack_does_not_resize(self):
        import cv2

        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "image.png"
            self.assertTrue(cv2.imwrite(str(path), np.vstack(self.frames)))
            np.testing.assert_array_equal(frames_from(path), self.frames)
            self.assertTrue(cv2.imwrite(str(path), np.vstack(self.frames[:-1])))
            with self.assertRaises(ValueError):
                frames_from(path)

    def test_sampler_excludes_offscreen_centers_and_keeps_own_reference(self):
        self.dots[8:, 0] = 999.0
        dense, detail = samples(self.frames, self.dots, 814)
        self.assertEqual((len(dense), len(detail)), (7, 5))
        self.assertEqual(dense[-1][1][3], 0)
        for image, label in dense[:5]:
            self.assertEqual(image.shape, (80, 80, 2))
            self.assertEqual(label[2:], [14, 1])
            np.testing.assert_array_equal(image[..., 1], 0)
        for i, (crop, label) in enumerate(detail):
            self.assertEqual(crop.shape, (32, 32, 6))
            np.testing.assert_array_equal(crop[..., 3:], 0)
            np.testing.assert_array_equal(crop[..., :3], 7 if i else 0)
            self.assertEqual(label[2], 2)

    def test_bad_reference_or_no_late_centers(self):
        for key, value in ((0, np.nan), (0, 1000), (slice(7, None), 999)):
            bad = self.dots.copy()
            bad[key, 0] = value
            with self.assertRaises(ValueError):
                samples(self.frames, bad, 1)

    @unittest.skipUnless(HAS_TORCH, "PyTorch required")
    def test_no_cross_shot_reference_and_pixel_coordinates(self):
        import torch

        reader = BallReader.__new__(BallReader)
        reader.device = "cpu"

        def dense(x):
            self.assertEqual(tuple(x.shape), (32, 96, 232, 6))
            self.assertTrue(torch.all(x[:16, ..., 3:] == 0))
            self.assertTrue(torch.all(x[16:, ..., 3:] == 50))
            return torch.zeros((32, 1))

        def detail(x):
            self.assertTrue(torch.all(x[:16, ..., 3:] == 0))
            self.assertTrue(torch.all(x[16:, ..., 3:] == 50))
            return torch.tensor([0.25, -0.25, 2.0]).expand(32, -1), torch.zeros((32, 3))

        reader.dense = dense
        reader.detail = detail
        detections = [[80.2, 65.7, 12.0, 0.75], [12, 12, 9, 0.12]]
        with patch("vision.trajectory_detect.proposals", return_value=detections):
            out = reader.batch([self.frames, self.frames + 50])
        for rows in out:
            self.assertEqual(len(rows), 16)
            self.assertEqual(rows[0], [[80.75, 65.25, 14.0, 0.75, 1.0, 1.0, 1.0]])
        with self.assertRaises(ValueError):
            reader(self.frames[:-1])
        with self.assertRaises(ValueError):
            reader(self.frames.astype(float))
