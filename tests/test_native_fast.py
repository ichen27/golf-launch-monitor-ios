import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision import flight_study
from vision import native_fast as fast

try:
    import cv2
except ImportError:
    cv2 = None


class FastSideViewTrainingTests(unittest.TestCase):
    def test_augments_only_training_directions_with_larger_faster_silhouettes(self):
        with self.assertRaises(ValueError):
            fast.trajectory(flight_study.DETECTOR.stop, 0)
        with self.assertRaises(ValueError):
            fast.trajectory(flight_study.DETECTOR[0], len(fast.SHUTTERS))
        wide, long = set(), set()
        for seed in flight_study.DETECTOR[:16]:
            for i in range(len(fast.SHUTTERS)):
                view, path = fast.trajectory(seed, i)
                self.assertIn(view, ("lead", "trail"))
                self.assertTrue(np.isfinite(path).all())
                self.assertEqual(len(path) % 2, 1)
                if np.any(path[:, :2] < 0) or np.any(path[:, :2] >= [960, 540]):
                    continue
                diameter = path[len(path) // 2, 2]
                if diameter >= 20:
                    wide.add(view)
                if np.linalg.norm(path[-1, :2] - path[0, :2]) > 1.5 * diameter:
                    long.add(view)
        self.assertIn("lead", wide)
        self.assertEqual(long, {"lead", "trail"})

    @unittest.skipUnless(cv2 is not None, "OpenCV required for optical rendering")
    def test_repeatable_no_ball_and_center_shutter_labels(self):
        cases = set()
        for seed in flight_study.DETECTOR[:12]:
            for variant in range(len(fast.SHUTTERS)):
                pair = fast.local_pair(seed, variant)
                if pair is None:
                    continue
                view, base, frame, target = pair
                cases.add((view, target is None))
                self.assertEqual(base.shape, (80, 80))
                self.assertEqual(frame.dtype, np.uint8)
                other = fast.local_pair(seed, variant)
                np.testing.assert_array_equal(frame, other[2])
                if target is not None:
                    np.testing.assert_array_equal(target, other[3])
                    _, path = fast.trajectory(seed, variant)
                    self.assertEqual(target[2], path[len(path) // 2, 2])
                    self.assertTrue(np.all(target[:2] > target[2] / 2))
                    self.assertTrue(np.all(target[:2] < 80 - target[2] / 2))
        self.assertEqual(
            cases, {(v, miss) for v in ("lead", "trail") for miss in (True, False)}
        )

    def test_checkpoint_replay_ignores_new_batches_and_rejects_changed_receipts(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            lines = [f"DONE {v} {i}" for i, v in enumerate(fast.omni_eval.VENUES)]
            (root / "manifest-digests.txt").write_text("\n".join(lines))
            model = root / "FlightDetector.json"
            model.write_text("{}")
            (root / "flight-detector-receipt.json").write_text(
                json.dumps(
                    dict(
                        manifests=["0", "1", "2", "3"],
                        detector=fast.digest(model),
                        sweep_components=1,
                        optical_seeds=[
                            flight_study.DETECTOR.start,
                            flight_study.DETECTOR.stop,
                        ],
                    )
                )
            )
            existing = {"Home-000000": {"complete.json": "a", "rows.npz": "b"}}
            (root / "sweep.json").write_text(
                json.dumps(
                    dict(plan="plan", receipts=existing, selected=1, selected_disks=1)
                )
            )
            latest = {
                **existing,
                "Range-000004": {"complete.json": "c", "rows.npz": "d"},
            }
            rows = [
                (dict(id="s00_1"), np.ones((1, 26), np.float32)),
                (dict(id="s00_3"), np.full((1, 26), 2.0, np.float32)),
            ]
            with (
                patch.object(
                    fast.sweep_rtx, "checked", return_value=(None, "plan", [])
                ),
                patch.object(fast.sweep, "batches", return_value=latest),
                patch.object(fast.sweep, "manifest", return_value=[]) as rendered,
                patch.object(fast.sweep, "packed", return_value=rows),
            ):
                _, sample = fast.sources(root, root, root, root)
                self.assertEqual(len(sample), 1)
                self.assertTrue(np.all(sample[0][0] == 1))
                rendered.assert_called_once()
                self.assertEqual(rendered.call_args.args[1], "Home-000000")
                latest["Home-000000"] = {"complete.json": "a", "rows.npz": "z"}
                with self.assertRaisesRegex(ValueError, "Checkpoint differs"):
                    fast.sources(root, root, root, root)


if __name__ == "__main__":
    unittest.main()
