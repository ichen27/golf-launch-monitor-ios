"""Exercise the externally built Swift fitter without any study recordings."""

import json
import math
import os
import subprocess
import unittest
from pathlib import Path


def case(side, ticks=24):
    # A level camera looks downrange. Its right and up axes are camera X and Y.
    rows = []
    radius = 0.021335
    for tick in range(-6, ticks + 1):
        t = max(0, tick / 240)
        depth = 3 + 42 * t
        y = radius - 1 + 12 * t - 9.80665 * t * t / 2
        rows.append(
            [
                tick / 240,
                479.5 + 720 * side * t / depth,
                269.5 - 720 * y / depth,
                2 * radius * 720 / depth,
                1,
            ]
        )
    return dict(
        id=f"side-{side}-{ticks}",
        height=1,
        focal=720,
        up=[0, 1, 0],
        forward=[0, 0, 1],
        rest=[0, radius - 1, 3],
        observations=rows,
    )


@unittest.skipUnless(os.environ.get("FLIGHT_OBSERVATIONS"), "Requires the Swift bridge")
class FlightTests(unittest.TestCase):
    def run_fit(self, *cases):
        return subprocess.run(
            [str(Path(os.environ["FLIGHT_OBSERVATIONS"]).resolve())],
            input="".join(json.dumps(row) + "\n" for row in cases),
            capture_output=True,
            text=True,
            timeout=15,
        )

    def test_signed_axes_and_missing_observations(self):
        empty = dict(case(0), observations=[])
        proc = self.run_fit(empty, case(-2), case(2), case(2, 8))
        self.assertEqual(proc.returncode, 0, proc.stderr)
        none, left, right, short = map(json.loads, proc.stdout.splitlines())
        self.assertEqual(none, dict(id=empty["id"], result="noFit", points=[], count=0))
        self.assertEqual(short["result"], "tentative")
        for row, side in [(left, -2), (right, 2)]:
            self.assertEqual(row["result"], "resolved")
            self.assertEqual(row["count"], len(row["points"]))
            for a, b in zip(row["velocity"], [42, side, 12], strict=True):
                self.assertAlmostEqual(a, b, places=4)
            self.assertAlmostEqual(row["direction"], math.degrees(math.atan2(side, 42)))
            self.assertAlmostEqual(
                row["elevation"], math.degrees(math.atan2(12, math.hypot(side, 42)))
            )
            self.assertAlmostEqual(row["mph"], math.hypot(42, side, 12) / 0.44704)
            t, x, y, z = row["points"][-1]
            self.assertAlmostEqual(t, 0.1)
            self.assertAlmostEqual(x, 42 * t)
            self.assertAlmostEqual(y, side * t)
            self.assertAlmostEqual(z, 0.021335 + 12 * t - 9.80665 * t * t / 2)

    def test_reject_inconsistent_mount_or_samples(self):
        shot = case(1)
        duplicate = shot["observations"][:1] * 2
        for edit in [
            dict(up=[0, 0, 1]),
            dict(rest=[0, 0]),
            dict(height=2),
            dict(observations=duplicate),
            dict(observations=[[0, 1, 2, 3]]),
            dict(observations=[[0, 1, 2, 3, 4]]),
        ]:
            with self.subTest(edit=edit):
                proc = self.run_fit(dict(shot, **edit))
                self.assertEqual(proc.returncode, 2)
                self.assertIn("line 1", proc.stderr)
