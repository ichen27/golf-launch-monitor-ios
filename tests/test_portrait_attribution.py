"""Public fixtures for the frozen portrait flight decomposition."""

import json
import math
import tempfile
import unittest
from datetime import date
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision.portrait_attribution import alternate_profiles, pairs, score


class AttributionTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        self.keys = root / "pairs.json"
        self.predictions = root / "frozen.jsonl"
        self.profile = root / "Flight.json"
        self.profile.write_text('{"drag":110,"lift":120}')
        self.camera = [85, 23, 4, 62, 29, 3, 0, -1, 10, 5, 3000, 179]
        self.shadow = self.camera[:10] + [3600, -177]

    def shot(self, n, status="Paired", **extra):
        measurement = dict(
            id=f"ref-{n}",
            kind="Measurement",
            time="2026-06-22T01:15:00+00:00",
            ballSpeed=100 * 0.44704,
            launchAngle=18,
            launchDirection=-3,
            spinRate=4000,
            spinAxisActual=-179,
            carryActual=130 * 0.9144,
            carrySideActual=-50 * 0.9144,
        )
        return dict(
            shot=n,
            status=status,
            dimple=None if status == "No clip" else dict(clip=n, trackman_shot=n),
            trackman=dict(
                measurement=measurement | extra, normalizedMeasurement=dict(spinRate=1)
            ),
        )

    def save(self, shots, rows):
        self.keys.write_text(json.dumps(dict(date="2026-06-21", shots=shots)))
        self.predictions.write_text("".join(json.dumps(row) + "\n" for row in rows))

    def test_common_rows_actual_measurements_and_missing_predictions(self):
        self.save(
            [
                self.shot(1),
                self.shot(2, "No clip"),
                self.shot(3, spinRate=None),
                self.shot(4),
                self.shot(5, reducedAccuracy=["BallSpeed"]),
                self.shot(6, "Clip estimate"),
                dict(status="After session"),
            ],
            [
                dict(
                    id=f"{i:02}-0",
                    values=None if i == 4 else self.camera,
                    shadow=self.shadow if i == 1 else None,
                )
                for i in (6, 1, 3, 5, 4)
            ],
        )
        data = score(self.keys, self.predictions, self.profile)
        self.assertEqual(
            data["coverage"],
            dict(
                attempts=6,
                noClip=1,
                incompleteReference=1,
                noReadWithReference=1,
                matched=3,
                flaggedMatched=2,
                historyAvailable=1,
            ),
        )
        self.assertEqual(data["unflagged"]["n"], 1)
        e = data["matched"]["errors"]
        self.assertEqual(e["phone"]["axisDeg"], 2)
        self.assertEqual(e["historyBoth"]["spinRPM"], 800)
        self.assertEqual(e["rate"]["spinRPM"], 0)
        self.assertEqual(e["axis"]["axisDeg"], 0)
        self.assertEqual(data["unflagged"]["errors"]["historyRate"]["spinRPM"], 400)
        self.assertNotIn("ref-1", json.dumps(data))
        for key in ("carryYd", "lateralYd", "landingYd"):
            self.assertAlmostEqual(
                sum(p[key] for p in data["matched"]["reductions"].values()),
                e["phone"][key] - e["launch+rate+axis"][key],
            )

    def test_substitutions_use_only_the_named_inputs_and_forward_geometry(self):
        self.save(
            [self.shot(1)], [dict(id="1-0", values=self.camera, shadow=self.shadow)]
        )
        # Forward = 120 yd, side = -50 yd. A predicted side of -46 and
        # forward distance of 117 miss by 5 yards in the horizontal plane.
        fake = np.tile([math.hypot(117, 46), 117, -46], (11, 1))
        with patch("vision.portrait_attribution.engine", return_value=fake) as engine:
            data = score(self.keys, self.predictions, self.profile)
        launches, scales = engine.call_args.args
        np.testing.assert_array_equal(scales, np.tile([110, 120], (11, 1)))
        np.testing.assert_allclose(launches[7], [100, 18, -3, 4000, -179])
        np.testing.assert_allclose(launches[6], [85, 23, 4, 4000, -179])
        np.testing.assert_allclose(launches[8], [85, 23, 4, 3600, 179])
        np.testing.assert_allclose(launches[9], [85, 23, 4, 3000, -177])
        self.assertAlmostEqual(data["matched"]["errors"]["phone"]["landingYd"], 5)
        self.assertAlmostEqual(data["matched"]["errors"]["phone"]["lateralYd"], 4)

    def test_malformed_or_duplicated_records_fail_closed(self):
        s = self.shot(1)
        r = dict(id="01-0", values=self.camera)
        for shots, rows in [
            ([s, s], [r]),
            ([s], []),
            ([s], [r, r]),
            ([s], [r | dict(id="1-1")]),
            ([s], [r | dict(id="9-0")]),
            ([s], [r | dict(values=[math.nan] * 12)]),
            ([s], [r | dict(shadow=[0] * 12)]),
            ([self.shot(1, kind="Normalized")], [r]),
            ([self.shot(1, time="2026-06-22T10:15:00+00:00")], [r]),
            ([self.shot(1, carryActual=1)], [r]),
        ]:
            with self.subTest(rows=rows), self.assertRaises(ValueError):
                self.save(shots, rows)
                pairs(self.keys, self.predictions)
        self.save([s], [dict(id="1-0", values=None)])
        self.assertNotIn("matched", score(self.keys, self.predictions, self.profile))

    def test_alternate_profiles_require_date_separation_and_same_solver(self):
        study = self.keys.with_name("study.json")
        opts = dict(
            session_day="2026-06-20",
            folds={"2026-01-01": {}},
            session=dict(
                settings=dict(
                    older_landing=[0.2, 0.2, 0.1, 2, 2],
                    older_refit=[0.22, 0.2, 0.12, 1.8, 2.9],
                )
            ),
        )
        study.write_text(json.dumps(opts))
        args = (study, self.keys.parent, self.profile, np.ones((1, 1, 3)))
        shot = np.array([[[100, 18, 0, 2000, 0]]])
        with self.assertRaisesRegex(ValueError, "predate"):
            alternate_profiles(shot, date(2026, 6, 20), *args)
        with patch("vision.portrait_attribution.subprocess.run") as run:
            run.return_value.stdout = json.dumps([[1, 1, 1], [2, 2, 2], [3, 3, 3]])
            result = alternate_profiles(shot, date(2026, 6, 21), *args)
            self.assertEqual(result["earlierFiveTargets"][0, 0, 2], 3)
            run.return_value.stdout = json.dumps([[2, 1, 1], [2, 2, 2], [3, 3, 3]])
            with self.assertRaisesRegex(ValueError, "matching"):
                alternate_profiles(shot, date(2026, 6, 21), *args)
