"""Synthetic isolation checks for club-specific counterfactuals."""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from tests.test_hybrid_experiment import example
from vision.clubheads import study
from vision.hybrid import data, experiment, impact


class HeadStudy(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        files = []
        for i in range(1, 8):
            p = self.root / f"{i}.json"
            shot = example(i)
            shot["strokes"][0]["measurement"]["clubSpeed"] += i
            if i % 2 == 0:
                shot["strokes"][0]["club"] = "Driver"
            p.write_text(json.dumps(shot))
            files.append(p)
        self.paths = self.root / "paths.txt"
        self.paths.write_text("\n".join(p.name for p in files))
        self.rows, self.info = data.load(files)
        self.start = self.rows[-1]["date"]
        self.plan = data.folds(self.rows, self.start)

    def test_training_uses_all_clubs_and_excludes_entire_validation_date(self):
        with self.assertRaisesRegex(ValueError, "transfer"):
            study.development(self.rows, self.plan)
        dev = self.rows[:-1]
        dev[0]["hand"] = None
        dev[0]["date"] = dev[1]["date"]
        training = {r["delivery"]["club_mph"]: r["date"] for r in dev}

        def fit(key, variant, inputs, y):
            self.assertEqual({r["club"] for r in inputs}, {"7Iron", "Driver"})
            self.assertTrue(all(set(r) == {"club", "hand", "delivery"} for r in inputs))
            return key, {r["delivery"]["club_mph"] for r in inputs}

        def predict(state, inputs):
            key, speeds = state
            for r in inputs:
                self.assertEqual(r["club"], study.model.PROFILES[key].club)
                day = training[r["delivery"]["club_mph"]]
                self.assertEqual(speeds, {s for s, d in training.items() if d != day})
            return np.ones((len(inputs), 5))

        with (
            patch.object(study.model, "fit", fit),
            patch.object(study.model, "predict", predict),
        ):
            report = study.development(dev, self.plan)
        self.assertEqual(report["control"]["no_reads"], 1)
        for head in report["heads"].values():
            self.assertEqual(head["attempts"], 3)
            for variant in study.model.VARIANTS:
                score = head["impact"][variant]
                self.assertEqual(score["overall"]["n"], 3)
                self.assertEqual(
                    score["paired"]["candidate"]["n"],
                    2 if head["club"] == "7Iron" else 3,
                )

    def test_transfer_shared_drivers_and_untouched_control(self):
        raw = self.rows[-1]
        test = [
            raw,
            self.rows[-2],
            raw | {"hand": "Left"},
            raw | {"normalized": [90] + raw["normalized"][1:]},
        ]
        law = experiment.controls()["models"]["air"]["state"]
        control = {"name": "unfit"}
        states = {key: {"test": control} for key in study.model.PROFILES}

        with (
            patch.object(
                study.model,
                "fit",
                side_effect=AssertionError("training during transfer"),
            ),
            patch.object(study.model, "swap", lambda key, c, x: impact.predict(c, x)),
            patch.object(study.model, "predict", impact.predict),
        ):
            report = study.transfer(test, states, control, law)
        for key in ("tsi3", "stealth_plus"):
            self.assertEqual(report["heads"][key]["attempts"], 1)
            self.assertEqual(
                report["heads"][key]["air"]["swap"]["landing_delta"]["ties"], 1
            )
        iron = report["heads"]["pro241"]
        self.assertEqual(iron["same_launch"], 2)
        self.assertEqual(iron["impact"]["test"]["overall"]["n"], 3)
        self.assertEqual(iron["air"]["swap"]["overall"]["no_reads"], 1)
        self.assertEqual(iron["air"]["test"]["landing_delta"]["n"], 1)

    def test_paired_delta_keeps_sign_and_no_reads(self):
        y = np.array([[100.0, 0.0, 2.0, 1.0, 40.0]] * 5)
        control = y.copy()
        control[:, 0] += 5
        trial = y.copy()
        trial[:, 0] += [1, 3, 6, 5, 0]
        trial[4] = np.nan
        result = study._delta(control, trial, y, self.rows[:5])
        self.assertEqual((result["wins"], result["losses"], result["ties"]), (2, 1, 1))
        self.assertAlmostEqual(result["mean_yd"], -1.25)
        self.assertEqual(len(result["dates"]), 4)
        self.assertIsNone(
            study._delta(trial * float("nan"), trial, y, self.rows[:5])["mean_yd"]
        )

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
