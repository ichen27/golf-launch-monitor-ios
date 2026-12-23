"""The prediction path must never consume the recorded flight outcome."""

import csv
import json
import os
import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import numpy as np

from vision.trackman_kit import ticks
from vision.trackman_replay import bake, forward
from vision.trackman_stage import motion, verify_stage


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


class ReplayTests(unittest.TestCase):
    def test_only_the_start_state_reaches_the_solver(self):
        r = example()
        with patch("vision.trackman_replay.subprocess.run") as run:
            run.return_value.stdout = json.dumps(
                dict(revision="abc", simulations=[dict(fps=240), None])
            )
            self.assertEqual(forward("test", [r], {})[1], [({"fps": 240}, None)])
            self.assertEqual(
                json.loads(run.call_args.kwargs["input"]),
                {"requests": [{"launch": r["launch"]}, {"delivery": r["delivery"]}]},
            )

    def test_fractional_touchdown_keeps_its_time_and_sign(self):
        result = dict(
            positions_m=[[0, 0, 0], [1, 0.1, 1], [2, 0.2, 0.1], [2.1, 0.3, 0]],
            events=[dict(time=1.6 / 240, position=[1.6, 0.17, 0])],
            summary=dict(restS=2.5 / 240),
        )
        t, p = motion(result, np.array([2, -1, 0.021335]))
        np.testing.assert_allclose(t, [0, 1, 1.6, 2, 2.5])
        np.testing.assert_allclose(p[2], [3.6, -1.17, 0.021335])

    def test_invalid_destination_fails_closed(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            with self.assertRaisesRegex(ValueError, "outside"):
                bake(root, "missing", root / "nested", [example()])
            self.assertFalse((root / "nested").exists())
            with self.assertRaisesRegex(ValueError, "eligible"):
                bake(root, "missing", root / "nested", [dict(reason="duplicate")])

    @unittest.skipUnless(
        os.environ.get("ARC_MATERIAL_CHECKOUT"), "Requires pinned engine"
    )
    def test_no_clipping_or_posthoc_changes_to_prediction(self):
        arc = os.environ["ARC_MATERIAL_CHECKOUT"]
        base = example()
        edit = {
            **base,
            "target": {},
            "total": None,
            "launch": dict(base["launch"], speed=120),
        }
        outside = {**base, "delivery": dict(base["delivery"], side=45)}
        _, [(launch, club), (different, same), (repeat, rejected)] = forward(
            arc, [base, edit, outside], {}
        )
        self.assertEqual(launch, repeat)
        self.assertNotEqual(launch, different)
        self.assertTrue(club)
        self.assertEqual(club, same)
        self.assertIsNone(rejected)
        self.assertEqual(club["events"][0]["kind"], "club")
        self.assertEqual(launch["events"][0]["kind"], "ground")

    @unittest.skipUnless(
        find_spec("pxr")
        and os.environ.get("ARC_MATERIAL_CHECKOUT")
        and os.environ.get("COUPLED_SCENES"),
        "Requires pinned engine, USD and release",
    )
    def test_portable_playback_has_correct_landing_and_clock(self):
        from pxr import Usd, UsdGeom

        with TemporaryDirectory() as folder:
            dest = Path(folder) / "out"
            r = example()
            report = bake(
                os.environ["COUPLED_SCENES"],
                os.environ["ARC_MATERIAL_CHECKOUT"],
                dest,
                [r],
            )
            self.assertTrue(report["review_only"])
            with (dest / "Replay.csv").open() as f:
                row = next(csv.DictReader(f))
            self.assertEqual(row["club_status"], "available")
            self.assertNotEqual(row["tm_forward_m"], row["launch_forward_m"])
            overview = Usd.Stage.Open(str(dest / "Compare/0009.usdc"))
            marker = overview.GetPrimAtPath("/World/Matched").GetAttribute(
                "xformOp:translate"
            )
            for probe in (True, False):
                keys = ticks(marker, probe, overview.GetEndTimeCode())
                self.assertGreater(keys[-1], marker.GetTimeSamples()[-1])
                self.assertEqual(keys[-1], overview.GetEndTimeCode())
            self.assertEqual(float(row["delivery_speed_mph"]), 80.0)
            self.assertEqual(float(row["delivery_offset_mm"]), 0.0)
            for mode in ("Matched", "Launch", "Club"):
                path = dest / mode / "0009.usdc"
                stage = Usd.Stage.Open(str(path))
                attr = stage.GetPrimAtPath("/World/ShotBall").GetAttribute(
                    "xformOp:translate"
                )
                times = ticks(attr, False)
                self.assertEqual(times[0], 0)
                self.assertEqual(times[-1], stage.GetEndTimeCode())
                np.testing.assert_allclose(np.diff(times[:-1]), 8)
                self.assertLessEqual(times[-1] - times[-2], 8)
                for t in ticks(attr, True):
                    camera = UsdGeom.Camera.Get(stage, "/World/Follow").GetCamera(t)
                    self.assertTrue(camera.frustum.Intersects(attr.Get(t)))
                if mode == "Matched":
                    self.assertAlmostEqual(times[-1] / 240, 5.4)
                    np.testing.assert_allclose(
                        np.array(attr.Get(times[-1])) - attr.Get(0), [131, -7, 0]
                    )
                    self.assertAlmostEqual(
                        max(attr.Get(t)[2] for t in attr.GetTimeSamples())
                        - attr.Get(0)[2],
                        22,
                    )
                    with self.assertRaisesRegex(ValueError, "position"):
                        verify_stage(
                            path,
                            attr.GetTimeSamples(),
                            np.zeros((len(attr.GetTimeSamples()), 3)),
                        )
                else:
                    self.assertGreater(
                        stage.GetEndTimeCode() / 240,
                        float(row[mode.lower() + "_hang_s"]),
                    )
