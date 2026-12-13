import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch
from zipfile import ZipFile

import numpy as np

from vision.shot_bundle import package, validate


class ShotBundleTests(unittest.TestCase):
    def setUp(self):
        self.data = dict(
            seeds=np.array([41, 42]),
            positive=np.array([1, 0]),
            x=np.zeros((2, 32, 32, 3), dtype=np.uint8),
            y=np.array([[1, 0.1, 0.2, 0.3], [0, 0, 0, 0]], dtype=np.float32),
        )

    def test_reusable_inputs_exclude_unrelated_files(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "crops").mkdir()
            np.savez(root / "crops/00000.npz", **self.data)
            (root / "crops/notes.txt").write_text("unrelated")
            output = root / "training.zip"
            with patch("vision.shot_bundle.plan", return_value=[(41,), (42,)]) as plan:
                package(root, output)
                plan.assert_called_once_with("train")
            with ZipFile(output) as archive:
                self.assertEqual(archive.namelist(), ["data/crops/00000.npz"])
                with (
                    archive.open("data/crops/00000.npz") as file,
                    np.load(file, allow_pickle=False) as data,
                ):
                    for k, v in self.data.items():
                        np.testing.assert_array_equal(data[k], v)

    def test_reject_mixed_seeds_or_invalid_labels(self):
        for change in (
            dict(seeds=np.array([41, 99])),
            dict(positive=np.array([2, 0])),
            dict(y=np.full((2, 4), np.nan, dtype=np.float32)),
            dict(extra=np.zeros(1)),
        ):
            with self.assertRaises(ValueError):
                validate(self.data | change, [41, 42])
