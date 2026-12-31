"""License-free synthetic exports and cross-component experiment checks."""

import csv
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision.hybrid import __main__ as cli
from vision.hybrid import air, data, experiment, ground, impact, local, metrics
from vision.impact_dataset import write_inventory


def example(i):
    raw = dict(
        id=f"test-{i}",
        reducedAccuracy=None,
        playerDexterity="Right",
        clubSpeed=36.0,
        attackAngle=-3,
        clubPath=0,
        faceAngle=0,
        dynamicLoft=24,
        impactOffset=0,
        impactHeight=0.002,
        ballSpeed=48.0,
        launchAngle=17,
        launchDirection=1,
        spinRate=4820,
        spinAxis=3,
    )
    norm = dict(
        raw,
        kind="Normalized",
        carry=139,
        carrySide=2,
        total=154,
        maxHeight=24,
        hangTime=5,
        landingAngle=39,
    )
    return {
        "kind": "SIMULATOR",
        "time": f"2025-11-{i:02d}T18:00:00Z",
        "strokes": [
            {"club": "7Iron", "measurement": raw, "normalizedMeasurement": norm}
        ],
    }


class HybridExperiment(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        self.files = []
        for i in range(1, 6):
            path = self.dir / f"{i}.json"
            path.write_text(json.dumps(example(i)))
            self.files.append(path)
        self.rows, self.info = data.load(self.files)

    def test_raw_hash_and_reference_frames(self):
        summary = write_inventory(self.files, self.dir / "inventory")
        self.assertEqual(summary["shots_sha256"], self.info["shots_sha256"])
        r = self.rows[0]
        self.assertEqual(
            set(data.inputs([r], "impact")[0]), {"delivery", "hand", "club"}
        )
        self.assertAlmostEqual(data.inputs([r], "air")[0, 0], 48 / 0.44704)
        self.assertAlmostEqual(data.targets([r], "air")[0, 2], 24 / 0.3048)
        self.assertAlmostEqual(data.targets([r], "ground")[0, 0], 15 / 0.9144)
        self.assertEqual(
            experiment.score_chain(
                [r | {"normalized": [99] + r["normalized"][1:]}], {}
            ),
            {"joint": 1, "same_launch": 0},
        )
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            data.load(self.files + self.files)

    def test_csv_and_json_reference_units_and_flags(self):
        csvfile = self.dir / "ref.csv"
        d = dict(zip(data._COLUMNS, self.rows[0]["normalized"], strict=True))
        row = {"normalized_" + k: v for k, v in d.items()}
        row.update(
            normalized_measurement_kind="Normalized", normalized_reduced_accuracy=""
        )
        with csvfile.open("w") as f:
            w = csv.DictWriter(f, fieldnames=row)
            w.writeheader()
            w.writerow(row)
        self.assertEqual(list(data._references([csvfile]))[0][2], list(d.values()))
        row["normalized_reduced_accuracy"] = '["Carry"]'
        self.assertIsNone(data._normalized(row, False)[0])
        item = example(1)
        item["strokes"][0]["normalizedMeasurement"]["total"] = None
        self.files[0].write_text(json.dumps(item))
        r = data.load(self.files[:1])[0][0]
        self.assertTrue(data.eligible(r, "air"))
        self.assertFalse(data.eligible(r, "ground"))
        self.assertTrue(data.eligible(r, "impact"))
        item["strokes"][0]["measurement"]["reducedAccuracy"] = ["SpinRate"]
        self.files[0].write_text(json.dumps(item))
        r = data.load(self.files[:1])[0][0]
        self.assertFalse(data.eligible(r, "air"))
        self.assertFalse(data.eligible(r, "impact"))
        self.assertTrue(data.eligible(r, "impact", partial=True))
        self.assertTrue(np.isnan(data.targets([r], "impact")[0, 3:]).all())
        summary = experiment.score(
            [r], experiment.controls() | {"last_date": "2025-10-01"}
        )
        self.assertEqual(summary["velocity_only"]["selected"]["overall"]["reads"], 1)

    def test_date_partition_and_no_validation_labels_at_fit(self):
        start = self.rows[-1]["date"]
        plan, digest = experiment.partition(self.rows, self.dir, start)
        self.assertEqual(data.digest(self.dir / "folds.json"), digest)
        self.assertEqual(plan[start], -1)
        with self.assertRaisesRegex(ValueError, "transfer"):
            experiment.compare("impact", self.rows, plan)
        with self.assertRaisesRegex(ValueError, "later dates"):
            experiment.score(self.rows, {"last_date": start})
        # Make every input speed identify the date. No test row can enter fit.
        dev = self.rows[:-1]
        for i, r in enumerate(dev):
            r["delivery"]["club_mph"] = 80 + i

        def fit(name, x, y, dates):
            self.assertEqual(len(set(dates)), 3)
            self.assertNotIn(start, dates)
            return {"speeds": {a["delivery"]["club_mph"] for a in x}}

        def predict(state, x):
            for a in x:
                self.assertNotIn(a["delivery"]["club_mph"], state["speeds"])
            return np.zeros((len(x), 5))

        with patch.object(impact, "fit", fit), patch.object(impact, "predict", predict):
            scores = experiment.compare("impact", dev, plan)
            self.assertEqual(scores["selected"]["overall"]["reads"], 4)

    def test_circular_error_and_shared_denominator(self):
        y = np.zeros((3, 5))
        p = y.copy()
        p[:, 4] = [358, 2, 1]
        control = y.copy()
        control[2] = np.nan
        m = metrics.paired("impact", control, p, y, self.rows[:3])
        self.assertEqual(m["candidate"]["axis_deg"]["mae"], 2)
        self.assertEqual(m["candidate"]["n"], 2)
        self.assertEqual(metrics.metrics("impact", control, y)["no_reads"], 1)
        self.assertAlmostEqual(
            metrics.misses(np.array([[5.0, 3]]), np.array([[3.0, 3]]))[0], 4
        )

    def test_training_speed_passes_to_rebound_without_reflying(self):
        model = experiment.controls()
        rows = experiment._landings(self.rows, model["models"]["air"])
        x = data.inputs(rows, "ground")
        self.assertEqual(x.shape, (5, 11))
        with patch("flight.simulate", side_effect=AssertionError("Reflew shot")):
            pred = ground.predict(model["models"]["ground"]["state"], x)
        self.assertTrue(np.isfinite(pred).all())
        self.assertTrue(
            np.isnan(
                air.predict(
                    {"name": "physics", "profile": [0.21, 0.18, 0.1, 1.6, 3, 0, 0]},
                    [[120, 22, 85, 6000, 60]],
                )
            ).all()
        )

    def test_capped_dictionary_and_frozen_fresh_score(self):
        with patch.object(local, "_MAX_CENTERS", 2):
            x = data.inputs(self.rows, "impact")
            for i, q in enumerate(x):
                q["delivery"]["toe_mm"] = i
            state = impact.fit(
                "contact_gear",
                x,
                data.targets(self.rows, "impact"),
                [r["date"] for r in self.rows],
            )
            self.assertEqual(len(state["heads"][0]["centers"]), 2)
            self.assertTrue(np.isfinite(impact.predict(state, x)).all())
        # Freeze a tiny fixture to check replay without running model selection.
        run = self.dir / "run"
        run.mkdir()
        experiment.dump(
            run / "candidate.json",
            experiment.controls() | {"last_date": self.rows[0]["date"]},
        )
        experiment.dump(run / "folds.json", {self.rows[0]["key"]: []})
        experiment.dump(
            run / "manifest.json",
            {
                "code": cli._code(),
                "outputs": {p.name: data.digest(p) for p in run.iterdir()},
            },
        )
        with self.assertRaisesRegex(ValueError, "Reused training shot"):
            cli.fresh_score(self.rows, self.dir, run, {})
        cli.fresh_score(self.rows[1:], self.dir, run, {})
        self.assertTrue((self.dir / "prospective.json").exists())
        (run / "candidate.json").write_text("{}")
        with self.assertRaisesRegex(ValueError, "changed"):
            cli.restore(run)
