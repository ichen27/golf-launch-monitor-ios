import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from vision import rtx_trigger_export as exporter


def stump():
    return np.array(
        [
            [1, 2, 14, 0.375, 0, 0, 0, 0, 0, 0],
            [-1, -1, -2, -2, 0, 0.9, 0, 0, 0.1, 0],
            [-1, -1, -2, -2, 0, 0, 0, 0, 0.875, 0.125],
        ],
        dtype=float,
    )


class TriggerExportTests(unittest.TestCase):
    def test_threshold_and_absolute_offsets(self):
        data = exporter.encode([stump()] * 48, "trail", False, 0.65)
        self.assertEqual(
            exporter.HEADER.unpack_from(data), (b"RTG1", 1, 429, 48, 144, 0.65)
        )
        unpack = exporter.NODE.unpack_from
        offset = exporter.HEADER.size + 3 * exporter.NODE.size
        self.assertEqual(unpack(data, offset), (14, 5, 0.375))
        self.assertEqual(unpack(data, offset + exporter.NODE.size), (-1, -1, 0.1))

    def test_prune_only_when_strike_values_match(self):
        tree = stump()
        tree[1, 4:] = [0.125, 0, 0, 0, 0.875, 0]
        data = exporter.encode([tree] * 48, "lead", True, 0.6)
        self.assertEqual(
            exporter.HEADER.unpack_from(data), (b"RTG1", 2, 33, 48, 48, 0.6)
        )
        self.assertEqual(
            exporter.NODE.unpack_from(data, exporter.HEADER.size), (-1, -1, 0.875)
        )

    def test_invalid_nodes(self):
        for i, j, value in (
            (0, 1, 1),
            (0, 0, 3),
            (0, 2, 33),
            (0, 3, np.nan),
            (2, 8, 2),
            (2, 2, 1.5),
        ):
            tree = stump()
            tree[i, j] = value
            with self.assertRaises(ValueError):
                exporter.encode([tree] * 48, "behind", True, 0.75)

    def test_registration_input_dimensions_and_scaling(self):
        valid = dict(
            threshold=np.array(0.45),
            mean=np.zeros(41),
            scale=np.ones(41),
            weights=np.zeros(42),
        )
        self.assertEqual(len(exporter.encode_registration(valid, "lead")), 1008)
        for name, value in (
            ("threshold", np.array(0.0)),
            ("scale", np.zeros(41)),
            ("weights", np.zeros(41)),
            ("mean", np.full(41, np.nan)),
        ):
            with self.assertRaises(ValueError):
                exporter.encode_registration({**valid, name: value}, "behind")

    def test_reject_changed_weights_before_parsing(self):
        with TemporaryDirectory() as d:
            root = Path(d)
            path = root / "register/behind.npz"
            path.parent.mkdir()
            path.write_bytes(b"wrong")
            (root / "frozen.json").write_text(
                json.dumps({"assets": {"register/behind.npz": "0" * 64}})
            )
            with self.assertRaisesRegex(ValueError, "Changed frozen"):
                exporter.export(root, root / "out")
