import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision import rtx_control as control
from vision import rtx_data as data
from vision import rtx_metrics as metrics
from vision.temporal_stream import read


def strike(club, mm):
    return dict(
        family="f",
        kind="strike",
        club=club,
        teeMM=mm,
        event=dict(
            launch=dict(speed=100 + mm, loft=15, direction=0, spin=5000, axis=0),
            delivery=dict(
                club=club,
                clubSpeed=80,
                path=1,
                attack=-2,
                face=0,
                dynamicLoft=20,
                side=1,
                height=-5,
            ),
            carry=151,
            offline=-4,
        ),
    )


class ControlTests(unittest.TestCase):
    def test_only_known_club_and_tee_accepted(self):
        model = dict(
            clubs=["PW", "Driver"],
            baseline=np.array([[12], [42]]),
            centers=np.array([4, 18]),
        )
        settings = {"a": dict(club="Driver", teeMM=17), "b": dict(club="PW", teeMM=17)}
        x, base = control.design(settings, ["b", "a"], model)
        np.testing.assert_array_equal(x, [[17, 13], [17, -1]])
        np.testing.assert_array_equal(base, [[12], [42]])
        for extra in (
            dict(teeMM=103),
            dict(club="3W"),
            dict(kind="strike"),
            dict(frame=18),
        ):
            with self.assertRaises(ValueError):
                control.design({"a": {**settings["a"], **extra}}, ["a"], model)

    def test_training_labels_are_strike_only_and_inference_is_blind(self):
        train = {f"{i}-{j}": strike(str(i), j) for i in range(39) for j in range(20)}
        train["extra"] = dict(strike("0", 7), kind="whiff", event=None)
        params = {k: dict(club=v["club"], teeMM=v["teeMM"]) for k, v in train.items()}

        def dummy_forest(x, y):
            self.assertEqual(x.shape, (780, 2))
            self.assertEqual(y.shape, (780, len(metrics.FIELDS)))
            self.assertEqual(y[0, 0], -9.5)
            return dict(
                roots=np.zeros((len(metrics.FIELDS), 1), dtype=int),
                depth=1,
                feature=[0],
                cut=[0.0],
                left=[0],
                right=[0],
                value=[0.0],
            )

        with (
            tempfile.TemporaryDirectory() as folder,
            patch.object(data, "clips", side_effect=AssertionError("Read video")),
        ):
            root = Path(folder)
            with (
                patch.object(data, "labels", return_value=train) as labels,
                patch.object(data, "settings", return_value=params) as settings,
                patch.object(metrics, "fit", side_effect=dummy_forest),
            ):
                control._train_archived(root)
                labels.assert_called_once_with(root, "train")
                settings.assert_called_once_with(root, "train")
            with (
                patch.object(
                    data, "labels", side_effect=AssertionError("Read answer key")
                ),
                patch.object(
                    data,
                    "settings",
                    return_value={"p": params["0-0"], "q": params["0-0"]},
                ),
            ):
                control.predict(root)
            output = read(root / "control/predictions.json")
            self.assertEqual(output["p"], output["q"])
            self.assertEqual(output["p"]["values"]["ball_mph"], 109.5)
            with (root / "control" / control.NAME).open("ab") as f:
                f.write(b"changed")
            with self.assertRaisesRegex(ValueError, "changed"):
                control.verify(root / "control")

    def test_control_is_shared_and_compared_on_common_strikes(self):
        truth = {"a": strike("PW", 2), "b": strike("PW", 6)}
        estimates = metrics.values(metrics.targets(truth["a"]))
        metadata = {
            k: dict(club="PW", teeMM=r["teeMM"], values=estimates)
            for k, r in truth.items()
        }
        cameras = ("behind", "lead")
        rgb = [
            dict(
                event_id=k,
                view=v,
                club="PW",
                values=None
                if v == "lead" and k == "b"
                else dict(estimates, ball_mph=103),
                baseline={},
            )
            for k in truth
            for v in cameras
        ]
        report = control.compare(truth, metadata, rgb, cameras)
        self.assertEqual(report["measurement"]["baseline"], "club-tee-forest")
        behind = report["by_view"]["behind"]["metrics"]["ball_mph"]
        lead = report["by_view"]["lead"]["metrics"]["ball_mph"]
        self.assertEqual(
            (behind["n"], behind["mae"], behind["baseline_mae"]), (2, 2, 2)
        )
        self.assertEqual((lead["n"], lead["mae"], lead["baseline_mae"]), (1, 1, 0))
        metadata["a"]["teeMM"] = 100
        with self.assertRaises(ValueError):
            control.compare(truth, metadata, rgb, cameras)
