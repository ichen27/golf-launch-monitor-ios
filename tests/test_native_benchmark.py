import io
import json
import tempfile
import unittest
from hashlib import sha256
from pathlib import Path
from zipfile import ZipFile

import numpy as np

from vision import native_benchmark as run


class NativeBenchmarkTests(unittest.TestCase):
    def test_calibrated_rest_and_right_axis_with_off_axis_tee(self):
        info = dict(
            camera=dict(
                eye=[-2.2, 0.6, 0.77],
                aim=[0.15, 0.1, 0.27],
                focal=830,
                k1=-0.12,
                readout=0.002,
            ),
            fps=240,
            diameter_mm=42.67,
            tee_m=0.046,
        )
        cam, raw, mount = run.camera_setup("test", info)
        np.testing.assert_allclose(
            np.cross(mount["up"], mount["forward"]), cam.matrix[:, 1], atol=1e-12
        )
        p = np.array([0, 0, 0.046 + 0.021335])
        np.testing.assert_allclose(cam.project(p), raw)
        self.assertAlmostEqual(
            mount["height"] + np.dot(mount["rest"], mount["up"]), p[2]
        )
        # Swift has applied row time in the distorted image. Correct only
        # geometry before fitting and preserve the detector's confidence.
        time = 0.0283
        (point,) = run.pinhole(cam, [[time, *raw, 0.82]])
        cam.k1 = 0
        np.testing.assert_allclose(point, [time, *cam.project(p), 0.82], atol=1e-7)

    def test_unresolved_and_reversed_tracks_are_not_predictions(self):
        fit = dict(
            result="resolved", velocity=[20, 1, 2], mph=45, elevation=5, direction=2
        )
        self.assertEqual(run.launch(fit), [45, 5, 2])
        self.assertIsNone(run.launch(dict(fit, result="tentative")))
        self.assertIsNone(run.launch(dict(fit, velocity=[-20, 1, 2])))
        self.assertIsNone(run.launch(dict(result="noFit")))

    def test_streamed_split_detects_missing_duplicate_and_changed_clips(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            blob = b"fixture"
            metadata = json.dumps({"a": {"sha256": sha256(blob).hexdigest()}}).encode()
            (root / "dev-inputs.json").write_bytes(metadata)
            lock = dict(
                split="dev", count=1, inputs_sha256=sha256(metadata).hexdigest()
            )
            with self.assertRaisesRegex(ValueError, "Incomplete"):
                list(run.archived_inputs(root, lock))

            def save(i, data):
                with ZipFile(root / f"dev-{i}.zip", "w") as z:
                    z.writestr("a.npz", data)

            save(1, b"bad")
            with self.assertRaisesRegex(ValueError, "Corrupt"):
                list(run.archived_inputs(root, lock))
            save(1, blob)
            (row,) = run.archived_inputs(root, lock)
            self.assertEqual(row[0], "a")
            self.assertIsInstance(row[2], io.BytesIO)
            self.assertEqual(row[2].read(), blob)
            save(2, blob)
            with self.assertRaisesRegex(ValueError, "duplicate"):
                list(run.archived_inputs(root, lock))
