import json
import struct
import unittest

import numpy as np

from vision import rtx_measurement_export as export


def fixture():
    n = export.TREES * len(export.FIELDS)
    roots = np.arange(n) * 3
    left = np.arange(n * 3)
    right = left.copy()
    left[roots] += 1
    right[roots] += 2
    values = np.tile([0, -1.25, 2.5], n).astype("f")
    return dict(
        left=left,
        right=right,
        feature=np.full(len(left), export.INPUTS - 1),
        value=values,
        cut=np.zeros(len(left), dtype=float),
        roots=roots.reshape(-1, export.TREES),
        clubs=np.array([f"club {j}" for j in range(39)]),
        centers=np.zeros((39, export.VISUAL)),
        baseline=np.zeros((39, len(export.FIELDS))),
        minimum=np.zeros(len(export.FIELDS)),
        maximum=np.ones(len(export.FIELDS)),
        depth=export.DEPTH,
    )


class MeasurementExportTests(unittest.TestCase):
    def test_exact_float32_splits(self):
        model = fixture()
        # Each sample is the original double's upper bounding float32 value.
        for limit in (0.0, 0.1, -1.25, 55.0, -1312.568):
            threshold = np.nextafter(float(np.float32(limit)), -np.inf)
            model["cut"][0] = threshold
            packed = export.pack_nodes(model)
            column, jump, value = struct.unpack_from("<HHf", packed)
            self.assertEqual((column, jump), (216, 2))
            self.assertLessEqual(value, threshold)
            self.assertGreater(
                np.nextafter(np.float32(value), np.float32(np.inf)).item(), threshold
            )
            self.assertEqual(struct.unpack_from("<HHf", packed, 8), (0, 0, -1.25))
            self.assertEqual(struct.unpack_from("<HHf", packed, 16), (0, 0, 2.5))

    def test_schema_and_structure(self):
        model = fixture()
        raw = export.pack("lead", model)
        magic, size = struct.unpack_from("<8sI", raw)
        self.assertEqual(magic, b"RTXMEAS1")
        header = json.loads(raw[12 : 12 + size])
        self.assertEqual(header["fields"], list(export.FIELDS))
        self.assertEqual(header["view"], "lead")
        self.assertEqual(header["clubs"], model["clubs"].tolist())
        self.assertEqual(len(header["roots"]), 672)
        self.assertEqual(len(raw) - 12 - size, len(model["left"]) * 8)

    def test_refuse_invalid_assets(self):
        for field, bad in [
            ("right", 999_999),
            ("left", 2),
            ("feature", export.INPUTS),
            ("cut", np.nan),
            ("clubs", "club 3"),
        ]:
            model = fixture()
            model[field][0] = bad
            with self.subTest(field=field), self.assertRaises(ValueError):
                export.pack("behind", model)


if __name__ == "__main__":
    unittest.main()
