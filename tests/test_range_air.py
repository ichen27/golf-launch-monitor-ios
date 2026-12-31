"""The normalized range adjustment is label-free and never rewrites launch."""

import json
import os
import subprocess
import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory

from vision.trackman_replay import bake, forward


def study():
    return {
        "aero": {
            "dragBase": 0.21,
            "dragSpin": 0.18,
            "dragSlow": 0.1,
            "liftSpin": 1.6,
            "liftLimit": 3,
            "liftLow": 2,
            "liftScale": 0.02,
        }
    }


def air(x=0.001):
    return {
        "version": "normalized-range-air-v1",
        "coefficients": [[x, -x] for _ in range(90)],
    }


def example():
    return dict(
        shot=9,
        source=1,
        row=9,
        reason=None,
        club="7 Iron",
        launch=dict(speed=105, loft=18, direction=2, spin=4900, axis=4),
        delivery=dict(
            club="7 Iron",
            clubSpeed=80,
            attack=-3,
            path=1,
            face=2,
            dynamicLoft=22,
            side=0,
            height=0,
        ),
        target=dict(forward=131, right=7, peak=22, hang=5.4, descent=40),
        total=dict(forward=137, right=8),
    )


class RangeAirTests(unittest.TestCase):
    def test_validate_and_bound(self):
        run = subprocess.run(
            [
                "node",
                "--input-type=module",
                "-e",
                """
import assert from 'node:assert/strict'
import {checkRangeAir, multipliers} from './vision/range_air.mjs'
const near = (a,b) => assert(Math.abs(a-b)<1e-12)
const state={speed:104,spin:3100,axis:23,loft:22}
const profile={version:'normalized-range-air-v1',coefficients:Array.from({length:90},()=>[1,-1])}
const c=checkRangeAir(profile)
const m=multipliers(c,state)
near(m[0],Math.exp(.04))
near(m[1],Math.exp(-.04))
assert.deepEqual(m,multipliers(c,{...state,axis:-23,direction:-40}))
for (const value of [{},null,{...profile,carry:23},{...profile,version:'other'},
   {...profile,coefficients:c.slice(1)},{...profile,coefficients:[['1',0],...c.slice(1)]},
   {...profile,coefficients:[[0,1.1],...c.slice(1)]}])
  assert.throws(()=>checkRangeAir(value))
assert.throws(()=>multipliers(c,{...state,speed:0}))
""",
            ],
            cwd=Path(__file__).resolve().parents[1],
            capture_output=True,
            text=True,
        )
        self.assertEqual(run.returncode, 0, run.stderr)

    @unittest.skipUnless(
        os.environ.get("ARC_MATERIAL_CHECKOUT"), "Requires pinned Arc Lab"
    )
    def test_preserve_contact_and_isolate_result(self):
        arc = os.environ["ARC_MATERIAL_CHECKOUT"]
        row = example()
        control = {"golfStudy": study()}
        _, ref = forward(arc, [row], control)
        _, zero = forward(arc, [row], dict(control, rangeAir=air(0)))
        self.assertEqual(ref, zero)
        altered = dict(
            row, launch=dict(row["launch"], speed=120, axis=42), target={}, total=None
        )
        _, [(launch, club), (changed, repeat)] = forward(
            arc, [row, altered], dict(control, rangeAir=air())
        )
        self.assertEqual(club, repeat)
        self.assertNotEqual(launch, changed)
        for source, test in zip(ref[0], (launch, club), strict=True):
            self.assertEqual(test["launch"], source["launch"])
            self.assertEqual(test["velocity"], source["velocity"])
            self.assertNotEqual(test["summary"]["carryM"], source["summary"]["carryM"])
        self.assertEqual(ref[0][1]["events"][0], club["events"][0])
        self.assertNotEqual(
            launch["properties"]["ball"]["aero"], club["properties"]["ball"]["aero"]
        )
        bad = dict(row, delivery=dict(row["delivery"], side=50))
        _, [(_, skipped)] = forward(arc, [bad], dict(control, rangeAir=air()))
        self.assertIsNone(skipped)

    def test_requires_named_study(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            with self.assertRaisesRegex(ValueError, "explicit golf study"):
                bake(
                    root / "scenes",
                    "unused",
                    root / "out",
                    [example()],
                    range_air=root / "missing",
                )

    @unittest.skipUnless(
        find_spec("pxr")
        and os.environ.get("COUPLED_SCENES")
        and os.environ.get("ARC_MATERIAL_CHECKOUT"),
        "Requires release, Arc Lab and OpenUSD",
    )
    def test_auditable_air(self):
        from hashlib import sha256

        with TemporaryDirectory() as folder:
            root = Path(folder)
            path = root / "air.json"
            path.write_text(json.dumps(air()))
            study_file = root / "study.json"
            study_file.write_text(json.dumps(study()))
            report = bake(
                os.environ["COUPLED_SCENES"],
                os.environ["ARC_MATERIAL_CHECKOUT"],
                root / "out",
                [example()],
                study_file,
                range_air=path,
            )
            self.assertEqual(
                report["profile"]["range_air_sha256"],
                sha256(path.read_bytes()).hexdigest(),
            )
            self.assertEqual(report["profile"]["range_air_version"], air()["version"])
            self.assertEqual(report["counts"]["Club"], 1)
