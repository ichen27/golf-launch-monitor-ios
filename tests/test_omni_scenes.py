"""Check planned coverage and isolation independently of any field observations."""

import json
import os
import unittest
from collections import Counter
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision.engine_video import digest
from vision.omni_scenes import (
    ENVIRONMENTS,
    SPLITS,
    SceneSwing,
    assignments,
    design,
    prepare_scene,
    setup,
)
from vision.whole_motion import WholeSwing

FIXTURE = Path(__file__).resolve().parents[1] / "examples/engine-video/event.jsonl"


def mock_events():
    clubs = ["Driver", "7 Iron", "Sand wedge"]
    return [
        dict(
            id=f"{split}-{i}",
            index=i,
            split=split,
            club=clubs[i % 3],
            shape="Heavy",
            delivery={"attack": -4.0},
        )
        for split, count in SPLITS.items()
        for i in range(count)
    ]


class SceneSchedule(unittest.TestCase):
    def test_balanced_environments_and_paired_controls(self):
        events = mock_events()
        rows = assignments(events)
        self.assertEqual(rows, assignments(list(reversed(events))))
        self.assertEqual(len(rows), 252)
        for split, count in SPLITS.items():
            for env in ENVIRONMENTS:
                chosen = [
                    r
                    for r in rows
                    if r["split"] == split and r["scene"]["environment"] == env
                ]
                self.assertEqual(
                    Counter(r["control"] for r in chosen),
                    {False: count // 3, True: count // 18},
                )
                pairs = {r["event"]: r for r in chosen if not r["control"]}
                for row in chosen:
                    if row["control"]:
                        original = pairs[row["event"]]
                        self.assertEqual(
                            row["scene"], dict(original["scene"], disturbance="none")
                        )

    def test_no_cross_split_relatives(self):
        events = mock_events()
        events[0]["family"] = events[-1]["family"] = "shared"
        with self.assertRaisesRegex(ValueError, "family_id"):
            assignments(events)
        with self.assertRaisesRegex(ValueError, "complete"):
            assignments(events[1:])

    def test_ground_response_is_conditional(self):
        events = mock_events()[:3]
        self.assertEqual(design(events[0], "course", 1)["ground"], "tee-grass")
        self.assertEqual(design(events[1], "course", 1)["disturbance"], "divot")
        self.assertEqual(design(events[1], "simulator", 1)["disturbance"], "none")
        self.assertEqual(design(events[2], "course", 1)["disturbance"], "sand-splash")
        for event in events:
            event["delivery"]["attack"] = 1
            for seed in range(12):
                self.assertEqual(design(event, "course", seed)["disturbance"], "none")

    def test_scene_mismatch_rejected(self):
        e = mock_events()[0]
        row = assignments(mock_events())[0]
        with self.assertRaisesRegex(ValueError, "mismatch"):
            setup(e, dict(row, split="test"), None)

    @unittest.skipUnless(os.getenv("ARC_LAB_ROOT"), "Requires a local Arc Lab checkout")
    def test_whiff_keeps_ball_stationary_and_person_in_frame(self):
        event = json.loads(FIXTURE.read_text())
        # Extend only the unused ball route for this no-contact control.
        event["path"].append([3, 0, 0, 0, 0])
        row = dict(
            event=event["id"],
            family=event["id"],
            club="Driver",
            split="train",
            control=True,
            scene=design(event, "range", 44),
        )
        plan, answers, swing = prepare_scene(
            event, row, Path(os.environ["ARC_LAB_ROOT"]), 8
        )
        self.assertEqual(answers["planHash"], digest(plan))
        self.assertIsNone(answers["delivery"])
        self.assertIsNone(answers["launch"])
        self.assertNotIn("control", plan)
        self.assertNotIn("split", plan)
        frames = [f for group in plan["frames"] for f in group]
        self.assertEqual(len(frames), 16 * 8)
        self.assertTrue(all(f["ball"] == frames[0]["ball"] for f in frames))
        self.assertGreater(
            min(np.linalg.norm(np.subtract(f["head"], f["ball"])) for f in frames), 0.09
        )
        self.assertNotEqual(frames[0]["golfer"], frames[-1]["golfer"])
        _, cam = setup(event, row, Path(os.environ["ARC_LAB_ROOT"]))
        for point in [swing.origin, *swing.body(0)[0].values()]:
            u, v, _ = cam.project(point)
            self.assertTrue(0 < u < cam.width and 0 < v < cam.height)

    def test_experimental_clock_never_stops_or_changes_contact(self):
        swing = SceneSwing.__new__(SceneSwing)
        for delay in (0.0, 0.01, 0.08, 0.22):
            swing.delay = delay
            times = np.linspace(-1.8, 1.2, 7201)
            source = np.array([swing.source_time(t) for t in times])
            self.assertTrue(np.all(np.diff(source) > 0))
            keep = times >= -0.045
            np.testing.assert_array_equal(source[keep], times[keep])
            self.assertAlmostEqual(source[0], times[0] + delay)

    @unittest.skipUnless(os.getenv("ARC_LAB_ROOT"), "Requires a local Arc Lab checkout")
    def test_7_iron_preserves_delivery_and_rigid_club(self):
        import subprocess

        # Use the same event generator as the scene roster.
        root = FIXTURE.parents[2]
        event = json.loads(
            subprocess.check_output(
                [
                    "node",
                    "--input-type=module",
                    "-e",
                    "import {event} from './course/engine/generate.js'; console.log(JSON.stringify(event('train',713862)))",
                ],
                cwd=root,
                text=True,
            )
        )
        spec = design(event, "course", 14000058)
        row = dict(
            event=event["id"],
            family=event["id"],
            club="7i",
            split="train",
            control=False,
            scene=spec,
        )
        swing, _ = setup(event, row, Path(os.environ["ARC_LAB_ROOT"]))
        self.assertGreater(swing.delay, 0)
        changes = []
        for t in np.arange(-1.3, -0.045, 0.01):
            base = WholeSwing.motion(swing, swing.source_time(t))
            original = base[:9].reshape(3, 3)
            moved = swing.motion(t)[:9].reshape(3, 3)
            np.testing.assert_allclose(
                np.diff(moved, axis=0), np.diff(original, axis=0), atol=1e-12
            )
            changes.append(original[0, 2] - moved[0, 2])
        self.assertGreater(max(changes), 0.01)
        self.assertLessEqual(max(changes), swing.drop + 1e-9)
        for t in np.linspace(-0.045, 0.1, 100):
            np.testing.assert_array_equal(swing.motion(t), WholeSwing.motion(swing, t))


class PublishedScenes(unittest.TestCase):
    root = FIXTURE.parents[1] / "omniverse/scenes"

    def test_sample_plans_match_their_training_rows(self):
        import zipfile

        from vision.omni_scenes import inventory

        rows = [
            json.loads(line)
            for line in (self.root / "schedule.jsonl").read_text().splitlines()
        ]
        planned = [
            json.loads(line)
            for line in (self.root / "planned.jsonl").read_text().splitlines()
        ]
        self.assertEqual(planned, [inventory(r) for r in rows])
        self.assertEqual(
            Counter(r["scene"]["environment"] for r in rows),
            {v: 84 for v in ENVIRONMENTS},
        )
        self.assertEqual(len({r["club"] for r in rows}), 13)
        self.assertEqual(len({r["shape"] for r in rows}), 12)
        with zipfile.ZipFile(self.root / "six-plans.zip") as files:
            self.assertEqual(len(files.namelist()), 6)
            for n in (0, 7, 10, 25, 34, 71):
                row = rows[n]
                self.assertEqual(row["split"], "train")
                plan = json.loads(files.read(f"row-{n:03}.json"))
                self.assertEqual(plan["scene"], row["scene"])
                self.assertEqual(plan["club"], row["club"])
                self.assertFalse(
                    {"event", "family", "split", "control", "delivery", "launch"}
                    & plan.keys()
                )
                self.assertEqual(len(plan["frames"]), 16)
                angles = [f for group in plan["frames"] for f in group]
                self.assertEqual(len(angles), 128)
                self.assertNotEqual(angles[0]["golfer"], angles[-1]["golfer"])
                self.assertEqual(
                    angles[0]["ball"] == angles[-1]["ball"], row["control"]
                )

    @unittest.skipUnless(find_spec("pxr"), "OpenUSD optional")
    def test_course_animation(self):
        from pxr import Usd

        stage = Usd.Stage.Open(str(self.root / "course-swing.usdc"))
        self.assertEqual(
            (
                stage.GetStartTimeCode(),
                stage.GetEndTimeCode(),
                stage.GetTimeCodesPerSecond(),
            ),
            (0, 720, 240),
        )
        player = stage.GetAttributeAtPath("/World/Golfer.points")
        self.assertGreaterEqual(player.GetNumTimeSamples(), 181)
        self.assertFalse(np.allclose(player.Get(0), player.Get(342)))
        ball = stage.GetAttributeAtPath("/World/Ball.xformOp:transform")
        np.testing.assert_allclose(ball.Get(0), ball.Get(432))
        self.assertGreater(ball.Get(444).ExtractTranslation()[0], 1.0)
        spray = stage.GetAttributeAtPath("/World/Spray.visibility")
        self.assertEqual(spray.Get(432), "invisible")
        self.assertEqual(spray.Get(433), "inherited")
        self.assertEqual(spray.Get(720), "invisible")
