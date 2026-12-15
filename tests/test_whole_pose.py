"""Pose coverage and distance checks with fixed-rate synthetic fixtures."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from vision.whole_pose import JOINTS, paired, score


def fixture():
    truth = dict(
        width=100,
        height=200,
        fps=240,
        impact=2,
        event="demo",
        frames=[dict(joints={j: [10.0, 20.0] for j in JOINTS}) for i in range(13)],
    )
    pose = dict(
        width=100,
        height=200,
        hz=60,
        decoded=13,
        frames=[
            dict(
                frame=i,
                t=i / 240,
                people=1,
                joints={j: [0.105, 0.1025, 0.5] for j in JOINTS},
            )
            for i in range(0, 13, 4)
        ],
    )
    return truth, pose


class PoseTests(unittest.TestCase):
    def test_frame_selection_and_no_reads(self):
        truth, pose = fixture()
        truth["frames"][8]["joints"]["nose"] = [100, 20]
        a, b, c, d = pose["frames"]
        a.update(people=0, joints={})
        b.update(people=2, joints={})
        c["joints"]["leftElbow"] = [0, 0, 0.49]
        d["joints"]["rightWrist"] = [0.135, 0.1225, 0.9]
        result = score(truth, pose)
        self.assertEqual(result["total"], 4)
        self.assertEqual(result["fullyInFrame"], 3)
        self.assertEqual(result["truncated"], 1)
        self.assertEqual(result["visibleJoints"], 51)
        self.assertEqual(result["readJoints"], 24)
        self.assertEqual(result["fullReads"], 1)
        self.assertEqual(result["lowConfidence"], 1)
        self.assertEqual(result["noReads"], 2)
        self.assertEqual(result["multiple"], 1)
        self.assertEqual(result["noPose"], 1)
        self.assertAlmostEqual(result["meanErrorPx"], 5 / 24)
        self.assertAlmostEqual(result["joints"]["rightWrist"]["meanErrorPx"], 2.5)
        self.assertIsNone(result["frames"][0]["meanErrorPx"])

    def test_same_opportunities(self):
        a, b = fixture(), fixture()
        a[0]["frames"][0]["joints"]["nose"] = [-1, 1]
        b[0]["frames"][4]["joints"]["nose"] = [10, 200]
        a[1]["frames"][2]["joints"].pop("rightHip")
        b[1]["frames"][2]["joints"]["leftKnee"] = [0.105, 0.1025, 0.1]
        b[1]["frames"][3]["joints"]["rightHip"] = [0.105, 0.1525, 0.9]
        result = paired(a, b)
        self.assertEqual(result["visibleBoth"], 50)
        self.assertEqual(result["readBoth"], 48)
        self.assertEqual(result["first"]["readJoints"], 49)
        self.assertEqual(result["second"]["readJoints"], 49)
        self.assertAlmostEqual(result["firstMatchedMeanErrorPx"], 0.0)
        self.assertAlmostEqual(result["secondMatchedMeanErrorPx"], 10 / 48)
        b[0]["event"] = "another"
        with self.assertRaises(ValueError):
            paired(a, b)

    def test_reject_partial_or_misaligned(self):
        for change in (
            lambda t, p: p.update(decoded=14),
            lambda t, p: p.update(width=200, height=100),
            lambda t, p: p["frames"].pop(),
            lambda t, p: p["frames"][1].update(t=0.2),
            lambda t, p: p["frames"][1].update(frame=0),
            lambda t, p: p["frames"][1].update(people=0),
            lambda t, p: p["frames"][0]["joints"].update(nose=[0.5, 0.5, 2]),
            lambda t, p: t["frames"][0]["joints"].pop("nose"),
        ):
            t, p = fixture()
            change(t, p)
            with self.assertRaises(ValueError):
                score(t, p)
        with self.assertRaises(ValueError):
            score(*fixture(), confidence=0)


@unittest.skipUnless(
    os.environ.get("WHOLE_POSE_BIN"), "Set WHOLE_POSE_BIN for the macOS Vision test"
)
class PoseMovieTests(unittest.TestCase):
    def test_portrait_metadata_and_cadence(self):
        with tempfile.TemporaryDirectory() as root:
            source = Path(root) / "landscape.mp4"
            rotated = Path(root) / "portrait.mov"

            def ffmpeg(*args):
                subprocess.run(["ffmpeg", "-v", "error", *args], check=True)

            ffmpeg(
                "-f",
                "lavfi",
                "-i",
                "color=c=black:size=640x360:rate=240",
                "-frames:v",
                "13",
                "-c:v",
                "libx264",
                source,
            )
            ffmpeg("-display_rotation:v:0", "-90", "-i", source, "-c", "copy", rotated)
            for path, dimensions in [(source, (640, 360)), (rotated, (360, 640))]:
                raw = subprocess.check_output([os.environ["WHOLE_POSE_BIN"], path])
                p = json.loads(raw)
                self.assertEqual((p["width"], p["height"]), dimensions)
                self.assertEqual(p["decoded"], 13)
                self.assertEqual([f["frame"] for f in p["frames"]], [0, 4, 8, 12])
                self.assertTrue(
                    all(f["people"] == 0 and not f["joints"] for f in p["frames"])
                )
