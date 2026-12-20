import importlib.util
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision import rtx_data
from vision import rtx_metrics as metrics
from vision.temporal_stream import checksum, read, write


def strike():
    return dict(
        family="family1",
        club="7 iron",
        teeMM=2,
        kind="strike",
        event=dict(
            launch=dict(speed=100, loft=18, direction=-2, spin=6000, axis=179),
            delivery=dict(
                club="7 iron",
                clubSpeed=75,
                path=1,
                attack=-4,
                face=-3,
                dynamicLoft=25,
                side=-9,
                height=4,
            ),
            carry=148,
            offline=-18,
            elevation=0,
        ),
    )


class MetricTests(unittest.TestCase):
    def test_targets_use_launch_instead_of_landing(self):
        row = strike()
        self.assertEqual(
            metrics.targets(row).tolist(),
            [100, 18, -2, 6000, 179, 75, 1, -4, -3, 25, -9, 4, 148, -18],
        )
        for bad in (dict(row, club="PW"), dict(row, kind="whiff")):
            with self.assertRaises(ValueError):
                metrics.targets(bad)

    def test_no_motion_across_a_gap(self):
        self.assertEqual(metrics._motion([(2, 1), None, (500, 10)], 3), [0.0] * 8)
        out = metrics._motion([(1, 1), (4, 5), None, (12, 2), (15, 6)], 2)
        np.testing.assert_allclose(out[:7], [2, 3, 4, 6, 8, 10, 10])

    @unittest.skipUnless(importlib.util.find_spec("cv2"), "OpenCV research environment")
    def test_pixel_motion_and_no_read(self):
        import cv2

        rgb = np.zeros((27, 192, 192, 3), np.uint8)
        self.assertIsNone(metrics.features(rgb))
        for i in (0, *range(11, 27)):
            dx = max(i - 18, 0)
            cv2.circle(rgb[i], (87 + dx * 7, 112 - dx * 3), 6, (230, 140, 44), -1)
        x = metrics.features(rgb)
        np.testing.assert_allclose(x[3:6], [3, 7, -3])
        np.testing.assert_allclose(x[11:14], [4, 7, -3])
        self.assertTrue(np.isfinite(x).all())
        with self.assertRaises(ValueError):
            metrics.features(rgb[1:])

    def test_exported_forest_descends_and_stops_at_leaves(self):
        model = dict(
            roots=np.array([[0, 3]]),
            depth=2,
            feature=np.array([0] * 4),
            cut=np.array([1, 0, 0, 0]),
            left=np.array([1, 1, 2, 3]),
            right=np.array([2, 1, 2, 3]),
            value=np.array([0, 6, 10, 2]),
        )
        np.testing.assert_allclose(
            metrics.residuals(model, np.array([[1], [3]])), [[4], [6]]
        )

    def test_error_pairing_no_read_and_controls(self):
        truth = {"a": strike(), "b": strike(), "c": dict(strike(), kind="practice")}
        ref = metrics.values(metrics.targets(truth["a"]))
        sample = dict(
            view="trail",
            club="7 iron",
            values=dict(ref, ball_mph=99, axis_deg=-179),
            baseline=dict(ref, ball_mph=88),
        )
        predictions = [
            dict(sample, event_id="a"),
            dict(sample, event_id="b", values=None),
            dict(sample, event_id="c"),
        ]
        scores = metrics.summarize(truth, predictions, ["trail"])
        view = scores["by_view"]["trail"]
        self.assertEqual(view["coverage"], 0.5)
        self.assertEqual((view["control_outputs"], view["controls"]), (1, 1))
        field = view["by_club"]["7 iron"]["metrics"]["ball_mph"]
        self.assertEqual(
            [field[k] for k in ("mae", "p95", "bias", "baseline_mae")], [1, 1, -1, 12]
        )
        self.assertEqual(view["metrics"]["axis_deg"]["mae"], 2)
        panel = scores["measurement"]["panels"][0]
        self.assertEqual(panel["joint"]["launch"]["supported_reads"], 0)
        self.assertEqual(panel["joint"]["launch"]["no_read"], 1)
        for invalid in (predictions[:-1], predictions + [predictions[0]]):
            with self.assertRaises(ValueError):
                metrics.summarize(truth, invalid, ["trail"])

    def test_predict_blind_then_reject_mutated_file_before_labels(self):
        with tempfile.TemporaryDirectory() as t:
            root = Path(t)
            dest = root / "metrics"
            dest.mkdir()
            views = rtx_data.VIEWS
            baseline = metrics.targets(strike())[None, :]
            files = {}
            for v in views:
                name = v + ".npz"
                np.savez(
                    dest / name,
                    clubs=["7 iron"],
                    baseline=baseline,
                    centers=[[1]],
                    minimum=baseline[0],
                    maximum=baseline[0],
                    roots=np.zeros((len(metrics.FIELDS), 1), dtype=int),
                    depth=1,
                    feature=[0],
                    cut=[0.0],
                    left=[0],
                    right=[0],
                    value=[0.0],
                )
                files[name] = checksum(dest / name)
            write(
                dest / "training.json",
                dict(fields=metrics.FIELDS, views=views, files=files),
            )
            params = {"a": dict(club="7 iron", teeMM=0)}
            with (
                patch.object(
                    rtx_data, "labels", side_effect=AssertionError("Opened answer key")
                ),
                patch.object(rtx_data, "settings", return_value=params),
                patch.object(
                    rtx_data, "clips", return_value=[("a", v, None) for v in views]
                ),
                patch.object(metrics, "features", return_value=np.array([1.0])),
            ):
                metrics.predict(root)
                path = dest / "predictions.json"
                saved = read(path)
                self.assertEqual(len(saved), 3)
                self.assertEqual(saved[0]["values"]["spin_rpm"], 6000)
                path.write_text("[]")
                with self.assertRaisesRegex(ValueError, "Changed"):
                    metrics.score(root)
