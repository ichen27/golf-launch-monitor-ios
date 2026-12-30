"""Synthetic whole-date evaluation and the historical replay boundary."""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from tests.test_hybrid_experiment import example
from vision.equipment import study
from vision.hybrid import data, experiment


class EquipmentStudy(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        files = []
        for i in range(1, 7):
            p = self.root / f"{i}.json"
            shot = example(i)
            shot["strokes"][0]["measurement"]["clubSpeed"] += i
            p.write_text(json.dumps(shot))
            files.append(p)
        self.paths = self.root / "paths.txt"
        self.paths.write_text("\n".join(p.name for p in files))
        self.rows, self.info = data.load(files)
        self.start = self.rows[-1]["date"]
        self.plan = data.folds(self.rows, self.start)

    def test_date_exclusion_and_complete_denominator(self):
        with self.assertRaisesRegex(ValueError, "transfer"):
            study.development(self.rows, self.plan)
        dev = self.rows[:-1]
        dev[0]["hand"] = None
        speeds = [r["delivery"]["club_mph"] for r in self.rows]

        def fit(name, inputs, y):
            self.assertTrue(all(set(x) == {"delivery", "club", "hand"} for x in inputs))
            self.assertEqual(len(inputs), len(dev) - 1)
            return {x["delivery"]["club_mph"] for x in inputs}

        def predict(training, inputs):
            self.assertNotIn(speeds[-1], training)
            self.assertEqual(len(inputs), 1)
            self.assertNotIn(inputs[0]["delivery"]["club_mph"], training)
            return np.ones((1, 5))

        with (
            patch.object(study.model, "fit", fit),
            patch.object(study.model, "predict", predict),
        ):
            result = study.development(dev, self.plan)
        scores = result["impact"]
        self.assertEqual(scores[study.CONTROL]["overall"]["no_reads"], 1)
        for name in study.model.VARIANTS:
            self.assertEqual(scores[name]["overall"]["n"], len(dev))
            self.assertEqual(scores[name]["paired"]["candidate"]["n"], len(dev) - 1)

    def test_transfer_keeps_unsupported_and_excludes_changed_launch_from_air(self):
        raw = self.rows[-1]
        test = [
            raw,
            raw | {"hand": "Left"},
            raw | {"normalized": [90] + raw["normalized"][1:]},
        ]
        law = experiment.controls()["models"]["air"]["state"]
        report = study.transfer(test, {study.CONTROL: {"name": "unfit"}}, law)
        self.assertEqual(report["impact"][study.CONTROL]["overall"]["n"], 3)
        self.assertEqual(report["same_launch"], 2)
        flight = report["air"][study.CONTROL]["overall"]
        self.assertEqual(flight["no_reads"], 1)
        self.assertIn("landing_yd", flight)

    def test_reject_modified_frozen_reference_before_fit(self):
        ref = self.root / "reference"
        ref.mkdir()
        experiment.partition(self.rows, ref, self.start)
        experiment.dump(ref / "candidate.json", {})
        experiment.dump(ref / "frozen.json", {"test": 1})
        experiment.dump(ref / "split.json", {"transfer_from": self.start})
        experiment.dump(ref / "choices.json", study.BASE)
        experiment.dump(
            ref / "manifest.json",
            dict(
                **self.info,
                code=study.prior._code(),
                outputs={p.name: data.digest(p) for p in ref.iterdir()},
            ),
        )
        (ref / "frozen.json").write_text("{}")
        with self.assertRaisesRegex(ValueError, "Changed reference file frozen"):
            study.run(ref, self.paths, self.root / "output")
