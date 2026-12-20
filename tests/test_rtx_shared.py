import unittest
from contextlib import redirect_stdout
from io import StringIO
from unittest.mock import patch

import numpy as np

from vision import rtx_metrics as metrics
from vision import rtx_shared as shared


def strike(club, family, mm=1):
    return dict(
        family=family,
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


def dummy_network(x, y, epochs, seed):
    sizes = [x.shape[1], 64, 48, y.shape[1]]
    return [
        dict(weights=np.zeros((b, a)).tolist(), bias=np.zeros(b).tolist())
        for a, b in zip(sizes, sizes[1:])
    ]


def rgb(truth):
    return [
        dict(
            event_id=k,
            view=v,
            club=r["club"],
            values=metrics.values(metrics.targets(r)),
        )
        for k, r in truth.items()
        for v in shared.data.VIEWS
    ]


class SharedTests(unittest.TestCase):
    def test_grouped_rgb_validation_excludes_correction_families(self):
        clubs = [*shared.CLUBS, *(f"extra-{i}" for i in range(26))]
        truth = {
            f"{c}/{j}": strike(c, f"{c}/{j // 2}", j // 2)
            for c in clubs
            for j in range(30)
        }
        folds = shared.partition(truth)
        for c in clubs:
            self.assertEqual({folds[f"{c}/{j}"] for j in range(30)}, set(range(4)))
            for j in range(0, 30, 2):
                self.assertEqual(folds[f"{c}/{j}"], folds[f"{c}/{j + 1}"])
        params = {k: dict(club=r["club"], teeMM=r["teeMM"]) for k, r in truth.items()}
        pixels = {
            v: {k: np.array([folds[k]]) for k in truth} for v in shared.data.VIEWS
        }

        def check_fold(x, y):
            self.assertNotIn(shared.CORRECTION, x[:, 1])
            return set(x[:, 1])

        def held(training, x):
            self.assertFalse(training.intersection(x[:, 1]))
            return np.zeros((len(x), 14))

        with (
            patch.object(metrics, "fit", side_effect=check_fold),
            patch.object(metrics, "residuals", side_effect=held),
            redirect_stdout(StringIO()),
        ):
            out, report = shared.cross_fit(params, pixels, truth, folds)
        self.assertEqual(len(report), 4)
        self.assertEqual(len(out), len(truth) * 3)
        self.assertEqual(len(set((r["event_id"], r["view"]) for r in out)), len(out))

    def test_schema_inputs_no_predicted_spin_or_confidence(self):
        rows = rgb({"e": strike("7 iron", "f")})
        for r in rows:
            r["values"]["spin_rpm"] = None
            r["values"]["axis_deg"] = None
        args = shared.measurements(rows)
        np.testing.assert_array_equal(args[2][0], [101, 15, 0, 80, 1, -2, 0, 20, 1, -5])
        self.assertTrue(np.isnan(args[3]).all())
        self.assertTrue((args[4] == "estimated").all())
        self.assertEqual(shared.impact.inputs(*args)[0].shape, (3, 57))

    def test_two_disjoint_stages_and_unsupported_profiles(self):
        truth = {
            "d": strike("Driver", "f"),
            "c": strike("GW", "g"),
            "u": strike("GW 50°", "h"),
        }
        rows = rgb(truth)
        params = {k: dict(club=r["club"], teeMM=r["teeMM"]) for k, r in truth.items()}

        def contact(clubs, delivery):
            return np.tile([101, 15, 0, 4900, 0], (len(clubs), 1))

        with (
            patch.object(shared, "fit_network", side_effect=dummy_network),
            patch.object(shared.impact, "forward", side_effect=contact),
        ):
            model, report = shared.fit_shared(rows, truth, {"d": 0, "c": 3, "u": 3})
            self.assertEqual(report["delivery"]["by_club"], {"Driver": 3})
            self.assertEqual(report["correction"]["by_club"], {"GW": 3})
            rows[0]["values"] = None
            results = shared.infer(model, params, rows)
        self.assertEqual(sum(r["reason"] == "unsupported_club" for r in results), 3)
        scores = shared.summarize(truth, rows, results)
        view = scores["by_view"]["behind"]
        self.assertEqual(view["coverage"], 1 / 3)
        self.assertEqual(view["supported_coverage"], 0.5)
        self.assertEqual(view["missing"], {"missing_video": 1, "unsupported_club": 1})
        self.assertEqual(view["metrics"]["spin_rpm"]["mae"], 100)
        self.assertEqual(view["metrics"]["spin_rpm"]["baseline_mae"], 0)
        self.assertEqual(set(view["metrics"]), set(shared.OUTPUT))
        with self.assertRaises(ValueError):
            shared.summarize(truth, rows, results[:-1])
