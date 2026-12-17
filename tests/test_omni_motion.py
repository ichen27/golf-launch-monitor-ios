"""Check motion retargeting with synthetic landmarks and an optional Arc Lab rig."""

import os
import unittest
from pathlib import Path

import numpy as np

from vision.engine_video import read_events
from vision.omni_motion import _clock, _track, fit_reach, load_profiles, wrap_swing
from vision.omni_pilot import pose_at
from vision.omni_scenes import SceneSwing


def fixture():
    times = np.arange(-110, 11) * 0.01
    xyz = np.zeros((len(times), 21, 3))
    xyz[:, 3, 0], xyz[:, 6, 0] = -17, 17
    xyz[:, 0, 0] = times * 8
    xyz[:, 12, 0] = times * 14
    xyz[:, 12, 1] = 53
    xyz[:, 16, 0], xyz[:, 20, 0] = -5, 5
    xyz[:, [16, 20], 1] = (60 - 120 * (times + 0.35) ** 2)[:, None]
    return times, xyz


class SyntheticRig:
    """Use the existing body solver and an analytic mock swing."""

    body = SceneSwing.body
    scale, wood, chip = 1, False, False
    events = {"takeaway": -0.85, "top": -0.285, "finish": 0.7}
    lift = np.zeros(3)

    def motion(self, t):
        m = np.zeros(22)
        m[:3] = [-0.1, -0.55, 0.8 + 0.86 * np.exp(-(((t + 0.23) / 0.15) ** 2))]
        m[9:12] = [0, -0.6, 0.8]
        m[3:6] = m[:3] - m[9:12]
        m[6:9] = m[3:6] + [0.01, 0, 0]
        return m


class RetargetTests(unittest.TestCase):
    def test_stance_alignment_and_quality_screens(self):
        t, xyz = fixture()
        lead, curves = _track(t, xyz.reshape(len(t), 63), 0)
        self.assertAlmostEqual(lead, 0.35)
        np.testing.assert_allclose(curves[:, 8], [60, -2.8, 0, -2.1])
        xyz[:, :, 0] *= -1
        np.testing.assert_allclose(_track(t, xyz.reshape(len(t), 63), 0)[1], curves)
        xyz[:, 3] = xyz[:, 6]
        self.assertEqual(_track(t, xyz.reshape(len(t), 63), 0), "stance")
        self.assertEqual(_track(t, xyz.reshape(len(t), 63), 2), "short_window")

    def test_monotone_clock_and_unmodified_delivery(self):
        rig = SyntheticRig()
        self.assertIs(wrap_swing(rig, None), rig)
        times = np.linspace(-1.5, 0.2, 360)
        for name, profile in load_profiles().items():
            lead = profile["lead_ms"] / 1000
            clock = [_clock(t, lead, 0.21) for t in times]
            self.assertTrue(np.all(np.diff(clock) > 0))
            self.assertAlmostEqual(_clock(-lead, lead, 0.21), -0.21)
            driven = wrap_swing(rig, name)
            self.assertAlmostEqual(
                driven.source_time(driven.events["top"]), rig.events["top"]
            )
            for t in (-0.045, -0.001, 0, 0.03, 0.72):
                np.testing.assert_array_equal(rig.motion(t), driven.motion(t))
                before, after = rig.body(t)[0], driven.body(t)[0]
                for key in before:
                    np.testing.assert_array_equal(before[key], after[key])
            m = driven.motion(-lead)
            np.testing.assert_allclose(m[:3] - m[3:6], m[9:12])
            np.testing.assert_allclose(m[6:9] - m[3:6], [0.01, 0, 0])
            joints, _ = driven.body(-lead)
            np.testing.assert_allclose(
                (joints["leftWrist"] + joints["rightWrist"]) / 2, m[:3]
            )
            self.assertFalse(np.allclose(joints["head"], rig.body(-lead)[0]["head"]))

    def test_profiles_are_isolated_and_only_accept_aggregate_values(self):
        profile = load_profiles()["quick"]
        profile["hands"][0] += 100
        self.assertNotEqual(profile, load_profiles()["quick"])
        with self.assertRaises(ValueError):
            wrap_swing(SyntheticRig(), profile)
        with self.assertRaises(ValueError):
            wrap_swing(SyntheticRig(), "unknown")

    @unittest.skipUnless(os.getenv("ARC_LAB_ROOT"), "Requires Arc Lab replay")
    def test_exact_impact_pose_for_practice_and_contact(self):
        event = read_events(Path("examples/engine-video/event.jsonl"))[0]
        event["path"].append([2.1, *event["path"][-1][1:]])
        rig = SceneSwing(event, Path(os.environ["ARC_LAB_ROOT"]))
        rig.address_z = rig.motion(-1.8)[2]
        rig.delay, rig.drop = 0.2, 0.2
        for miss in (True, False):
            rig.miss = miss
            for profile in load_profiles().values():
                subject = wrap_swing(rig, profile)
                for t in (-0.045, -0.002, 0, 0.01, 0.42):
                    self.assertEqual(pose_at(subject, t), pose_at(rig, t))
                for t in (-0.7, -0.4, -0.1):
                    points, _ = subject.body(t)
                    np.testing.assert_allclose(points["club"], subject.pose(t)[2])
                    np.testing.assert_allclose(
                        points["leftWrist"] - points["rightWrist"],
                        0.082 * subject.pose(t)[4],
                    )
            self.assertEqual((rig.delay, rig.drop), (0.2, 0.2))

    def test_reach_fit_is_continuous_and_does_not_move_the_grip(self):
        class Reaching(SyntheticRig):
            def motion(self, t):
                m = super().motion(t)
                m[:3] = [-0.08, -0.39 + t, 0.814]
                return m

        base = Reaching()
        fit = fit_reach(base)
        with self.assertRaisesRegex(ValueError, "outside bounded arm reach"):
            fit.body(2.0)
        elbows = []
        for t in np.linspace(-0.08, 0.08, 161):
            before, axes = base.body(t)
            after, fitted = fit.body(t)
            for key in ("pelvis", "club", "head", "leftWrist", "rightWrist"):
                np.testing.assert_array_equal(after[key], before[key])
            elbows.append(after["leftElbow"])
            angle = np.arccos(np.clip((np.trace(axes[1] @ fitted[1].T) - 1) / 2, -1, 1))
            self.assertLessEqual(angle, 0.15500001)
            for side, sign in (("left", 1), ("right", -1)):
                anchor = (
                    after["chest"] + 0.026 * fitted[1][1] + sign * 0.181 * fitted[1][0]
                )
                self.assertLessEqual(
                    np.linalg.norm(after[side + "Shoulder"] - anchor), 0.04500001
                )
        self.assertLess(np.linalg.norm(np.diff(elbows, axis=0), axis=1).max(), 0.006)

    @unittest.skipUnless(
        os.getenv("OMNI_MOTION_EVENTS") and os.getenv("ARC_LAB_ROOT"),
        "Requires the complete synthetic roster and Arc Lab",
    )
    def test_equipped_7i_full_swing_reach(self):
        from vision.omni_equipment import equip
        from vision.omni_scenes import assignments, setup

        events = read_events(Path(os.environ["OMNI_MOTION_EVENTS"]))
        by_id = {event["id"]: event for event in events}
        roster = [
            row
            for row in assignments(events)
            if row["split"] == "train" and row["club"] == "7i" and not row["control"]
        ]
        self.assertEqual(len(roster), 10)
        for row in roster:
            base, _ = setup(by_id[row["event"]], row, Path(os.environ["ARC_LAB_ROOT"]))
            equip(base, "7i")
            for name in [None, *load_profiles()]:
                swing = wrap_swing(base, name)
                fit = fit_reach(swing)
                for tick in range(-108, 73):
                    t = tick / 60
                    before, _ = swing.body(t)
                    joints, _ = fit.body(t)
                    for joint in ("pelvis", "club", "head", "leftWrist", "rightWrist"):
                        self.assertTrue(np.array_equal(before[joint], joints[joint]))
                    for side in ("left", "right"):
                        elbow = joints[side + "Elbow"]
                        for end in ("Shoulder", "Wrist"):
                            length = np.linalg.norm(elbow - joints[side + end])
                            self.assertAlmostEqual(length, base.scale * 0.342, places=7)
