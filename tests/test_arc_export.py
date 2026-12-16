"""Synthetic exercises for the private export. No player or fitted data."""

import csv
import json
import math
import subprocess
import sys
import tempfile
import unittest
from argparse import Namespace
from pathlib import Path

import numpy as np

import arc_export as arc
import flight
from flight_calibration import engine


def fixture(root):
    args = Namespace(
        trackman=root / "strokes.json",
        crosswalk=root / "matches.csv",
        profile=root / "profile.json",
        archive=root / "archive.npz",
        replay=root / "replay.npy",
    )
    # Source order differs from reference order and clip order. The gap and
    # no-read must survive scoring. A normalized value must never be used.
    rows = [
        (1, "", "Before recording", "", "", "", "", "before"),
        (4, 2, "Matched", "7-iron", "No read", "", "", "hidden-a"),
        (2, 9, "Matched", "hidden-name", "Estimate", 93, 5900, "hidden-b"),
        (3, "", "Unmatched", "", "", "", "", "hidden-c"),
        ("", 10, "Dimple only", "", "No read", "", "", ""),
    ]
    with args.crosswalk.open("w", newline="") as f:
        out = csv.writer(f)
        out.writerow(
            "trackman_no dimple_no match_status club dimple_result dimple_ball_mph dimple_spin_rpm tm_measurement_id".split()
        )
        out.writerows(rows)
    strokes = [
        dict(
            id="hidden-b",
            ballSpeed=41,
            launchAngle=19,
            launchDirection=4,
            spinRate=6300,
            spinAxis=2,
            carry=120,
            carrySide=5,
        ),
        dict(id="hidden-c"),
        dict(
            id="hidden-a",
            ballSpeed=44,
            launchAngle=17,
            launchDirection=-3,
            spinRate=5600,
            spinAxis=-59,
            carry=131,
            carrySide=-9,
        ),
    ]
    args.trackman.write_text(
        json.dumps(
            dict(
                strokes=[
                    dict(measurement=m, normalizedMeasurement=dict(spinRate=9999))
                    for m in strokes
                ]
            )
        )
    )
    x = np.array([[44 / 0.44704, 17, -3, 5600, -59], [41 / 0.44704, 19, 4, 6300, 2]])
    y = np.array([[131, -9], [120, 5]]) / 0.9144
    z = np.array([[97, 18, -3, 5000, 63], [93, 21, 5, 5900, 7]])
    np.save(args.replay, z)
    np.savez(args.archive, x=np.vstack([x, z]), y=np.vstack([y, y]))
    args.profile.write_text(json.dumps(flight.INITIAL.tolist()))
    return args


class ArcExportTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.args = fixture(self.root)
        self.attempts, self.rows = arc.roster(self.args.crosswalk, 2, 4)

    def test_coverage_pairing_and_spin_isolation(self):
        tests = arc.pairs(self.args, self.attempts, self.rows)
        self.assertEqual([t["name"] for t in tests], ["7-iron · #2", "Shot · #9"])
        self.assertNotIn("hidden", json.dumps(tests))
        self.assertNotIn("aero", json.dumps(tests))
        test = tests[0]
        self.assertEqual(test["schema"], "arc-lab/test-v1")
        self.assertEqual(test["reference"]["offline"], -9 / 0.9144)
        self.assertEqual(test["pinned"]["input"]["axis"], 63)
        self.assertEqual(
            test["current"]["input"], dict(test["pinned"]["input"], spin=5600, axis=-59)
        )
        self.assertEqual(
            test["trackman"]["input"],
            dict(test["current"]["input"], speed=44 / 0.44704, loft=17, direction=-3),
        )
        self.assertEqual(test["trackman"]["profile"], "Dimple calibrated")
        self.assertNotEqual(test["trackman"]["path"], test["current"]["path"])
        for arm in ("current", "pinned"):
            shot = test[arm]
            samples = np.array(shot["path"])
            self.assertTrue(np.all(np.diff(samples[:, 0]) > 0))
            self.assertAlmostEqual(samples[0, 4], 97 * 0.44704)
            self.assertEqual(samples[-1, 4], 0)
            self.assertEqual(shot["apex"], np.argmax(samples[: shot["first"] + 1, 3]))
            self.assertTrue(np.all(samples[[0, shot["first"], -1], 3] == 0))
            _, x, y, _, _ = samples[shot["first"]]
            # Run the lab entry point directly with equivalent public weather.
            # The exported game trace used the five-coefficient profile.
            pred = engine(
                np.array([[97, 18, -3, shot["input"]["spin"], shot["input"]["axis"]]]),
                np.array([[100, 100]]),
            )[0]
            np.testing.assert_allclose(
                [math.hypot(x, y) / 0.9144, x / 0.9144, y / 0.9144], pred, atol=1e-6
            )
        ledger = arc.diagnose(self.attempts, tests)
        s = ledger["summary"]
        self.assertEqual((s["attempts"], s["matched"], s["unmatched"]), (3, 2, 1))
        self.assertEqual(
            (s["original_launch"], s["original_spin"], s["original_no_read"]), (1, 1, 1)
        )
        self.assertNotIn("pinned", ledger["attempts"][1])
        self.assertEqual(
            ledger["attempts"][2]["pinned"],
            arc.errors(test["pinned"], test["reference"]),
        )

    def test_report_scores_first_landing_in_two_dimensions(self):
        shot = dict(
            path=[[0] * 5, [1, 4 * 0.9144, -3 * 0.9144, 0, 9], [2, 20, 4, 0, 0]],
            first=1,
        )
        e = arc.errors(shot, dict(carry=5, offline=3))
        self.assertAlmostEqual(e["landing_miss_yd"], 6)
        self.assertAlmostEqual(e["offline_error_yd"], -6)
        self.assertAlmostEqual(e["carry_error_yd"], 0)

    def test_incomplete_or_misordered_data_fails(self):
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            arc.roster(self.args.crosswalk, 2, 5)
        self.rows[4]["tm_measurement_id"] = "missing"
        with self.assertRaisesRegex(ValueError, "source measurement"):
            arc.pairs(self.args, self.attempts, self.rows)
        self.rows[4]["tm_measurement_id"] = "hidden-a"
        np.save(self.args.replay, np.load(self.args.replay)[::-1])
        with self.assertRaisesRegex(ValueError, "frozen comparison"):
            arc.pairs(self.args, self.attempts, self.rows)

    def test_saved_range_rejects_course_and_filters_metadata(self):
        path = self.root / "shot.json"
        shot = arc.read(arc.ROOT / "examples/arc-lab/range-shot.json")
        shot["game"]["club"] = "hidden"
        shot["game"]["launch"]["aero"] = "hidden"
        shot["reference"] = "hidden"
        path.write_text(json.dumps(shot))
        self.assertNotIn("hidden", json.dumps(arc.saved_game(path)))
        shot["mapID"] = "pebble"
        path.write_text(json.dumps(shot))
        with self.assertRaisesRegex(ValueError, "still-air range"):
            arc.saved_game(path)

    def test_saved_range_cli_uses_recorded_samples(self):
        saved = arc.ROOT / "examples/arc-lab/range-shot.json"
        out = self.root / "tests.json"
        subprocess.run(
            [sys.executable, arc.ROOT / "arc_export.py", "saved", saved, "--out", out],
            check=True,
        )
        test = arc.read(out)[0]
        self.assertEqual(test["source"], "Dimple preset")
        self.assertNotIn("reference", test)
        self.assertNotIn("pinned", test)
        shot = test["current"]
        self.assertEqual(len(shot["path"]), len(arc.read(saved)["game"]["trace"]))
        self.assertAlmostEqual(shot["path"][shot["first"]][2], 0)
        self.assertEqual(
            shot["path"][shot["first"]][0], round(arc.read(saved)["game"]["hang"], 7)
        )
        self.assertEqual(out.stat().st_mode & 0o077, 0)
        with self.assertRaises(FileExistsError):
            arc.write_private(out, [])
        with self.assertRaises(ValueError):
            arc.write_private(arc.ROOT / "output.json", [])
