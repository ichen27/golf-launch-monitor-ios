"""Camera and motion checks without a private recording or graphics hardware."""

import os
import unittest
from pathlib import Path

import numpy as np

from vision.engine_video import read_events
from vision.whole_motion import WholeSwing, clip_xy
from vision.whole_render import player
from vision.whole_swing import VIEWS, placement, projected_ball, projected_rig


class ProtocolTests(unittest.TestCase):
    def test_one_camera_two_sensor_windows(self):
        for view in VIEWS:
            p, landscape = [placement(view, flag) for flag in [True, False]]
            np.testing.assert_allclose(p.eye, landscape.eye)
            np.testing.assert_allclose(p.matrix, landscape.matrix)
            np.testing.assert_allclose(
                p.project(np.zeros(3)) - landscape.project(np.zeros(3)), [-420, 420, 0]
            )
            self.assertEqual((p.width, p.height), (1080, 1920))
            self.assertTrue(clip_xy(p, np.zeros(3)))
        np.testing.assert_allclose(
            placement("side", True).eye, [0, 2.5, 0.9], atol=1e-8
        )
        np.testing.assert_allclose(placement("hands", True).eye, [-2.5, -0.48, 0.9])
        np.testing.assert_allclose(placement("rear", True).eye, [0, -2.98, 0.9])

    def test_body_coverage_does_not_require_club_or_use_the_back_plane(self):
        cam = placement("hands", True)
        scene = {"head": np.array([0.0, -0.8, 1.65]), "club": cam.eye - [1.0, 0, 0]}
        result = projected_rig(cam, scene)
        self.assertTrue(result["bodyInFrame"])
        self.assertFalse(result["clubInFrame"])
        self.assertFalse(clip_xy(cam, cam.eye - [1.0, 0, 0]))
        with self.assertRaises(ValueError):
            placement("bad", True)
        with self.assertRaises(ValueError):
            placement("rear", False, distance=float("nan"))

    def test_native_readout_changes_axis_in_portrait(self):
        class Ball:
            def pose(self, t):
                return (np.array([20 * t, 0, 0.2]),)

        for portrait in [True, False]:
            cam = placement("hands", portrait, readout=0.004)
            xy = projected_ball(cam, Ball(), 0)
            delay = (
                0.5 - (xy[0] + 0.5) / cam.width
                if portrait
                else (xy[1] + 0.5) / cam.height - 0.5
            )
            np.testing.assert_allclose(
                xy, cam.project(Ball().pose(delay * 0.004)[0]), atol=1e-5
            )
            self.assertGreater(-delay if portrait else delay, 0)

    @unittest.skipUnless(os.getenv("ARC_LAB_ROOT"), "Requires a local Arc Lab checkout")
    def test_arc_club_contact_and_golfer(self):
        event = read_events(Path("examples/engine-video/event.jsonl"))[0]
        # Only the beginning of the flight is included in this fixture.
        event["path"].append([2.1, *event["path"][-1][1:]])
        swing = WholeSwing(event, Path(os.environ["ARC_LAB_ROOT"]))
        ball, _, face, _, _ = swing.pose(0)
        np.testing.assert_allclose(face, swing.contact, atol=1e-6)
        np.testing.assert_allclose(ball, swing.origin)
        velocity = (swing.pose(1e-5)[2] - swing.pose(-1e-5)[2]) / 2e-5
        np.testing.assert_allclose(velocity, swing.velocity, atol=0.05)
        for t in [-1.3, swing.events["top"], 0, 0.1, 0.7]:
            joints, axes = swing.body(t)
            v, _ = player(joints, axes, swing.scale, np.array([0.16, 0.38, 0.42]))
            self.assertTrue(np.isfinite(v).all())
            self.assertEqual(len(joints), 22)
            self.assertAlmostEqual(
                np.linalg.norm(joints["leftWrist"] - joints["rightWrist"]), 0.082
            )


if __name__ == "__main__":
    unittest.main()
