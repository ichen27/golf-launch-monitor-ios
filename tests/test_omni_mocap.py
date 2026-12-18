"""Track preparation without private data, plus an opt-in end-to-end check."""

import os
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision.omni_mocap import _prepare, load_track, retarget


def channels():
    # Artificial clock, parent rotations and a pair of hands crossing just
    # after the annotation. The public test contains no source landmarks.
    seconds = np.arange(-2, 1.5, 0.010)
    p = np.zeros((len(seconds), 21, 3))
    p[:, 3, 0] = -0.20
    p[:, 6, 0] = 0.20
    for k, z in [(16, 0.51), (20, 0.43)]:
        p[:, k, 2] = z
        p[:, k, 0] = np.interp(seconds, [-1.1, -0.35, 0.03, 0.25], [0, -0.51, 0, 0.38])
        p[:, k, 1] = np.interp(
            seconds, [-1.1, -0.35, 0.03, 0.25], [0.74, 1.6, 0.78, 1.4]
        )
    q = np.zeros((len(seconds), 21, 4))
    q[:, :, 0] = 1
    # Rotate a parent of the head without touching the local head sample.
    theta = np.clip(seconds, 0, 1) * np.pi / 4
    q[:, 9, 0] = np.cos(theta)
    q[:, 9, 2] = np.sin(theta)
    return seconds, p, q


class TrackTests(unittest.TestCase):
    def test_relative_rotation_clock_and_stance(self):
        t, p, q = channels()
        track = _prepare(t, p, q)
        self.assertAlmostEqual(track.offset_s, 0.03)
        points, delta = track(1.1)
        np.testing.assert_allclose(points[6], [0.20, 0, 0], atol=1e-8)
        np.testing.assert_allclose(delta[0] @ [0, 1, 0], [1, 0, 0], atol=1e-6)
        np.testing.assert_allclose(delta[1:], np.stack([np.eye(3)] * 2), atol=1e-6)
        with self.assertRaisesRegex(ValueError, "Outside"):
            track(1.3)

    def test_bad_clock_and_wrong_side_rejected(self):
        t, p, q = channels()
        t[4] = t[3]
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            _prepare(t, p, q)
        t, p, q = channels()
        p[:, [16, 20], 0] *= -1
        with self.assertRaisesRegex(ValueError, "right-handed"):
            _prepare(t, p, q)
        with self.assertRaisesRegex(ValueError, "7 iron"):
            retarget(object(), None)

    @unittest.skipUnless(find_spec("pxr"), "requires OpenUSD")
    def test_room_uses_small_mat_and_independent_lights(self):
        from pxr import Usd

        from vision.omni_stage import build_stage

        stage = Usd.Stage.CreateInMemory()
        plan = dict(
            room=True,
            club="7i",
            tee=0.0,
            length=0.926,
            light="warm",
            camera=dict(
                eye=[-1.86, 0.15, 0.9],
                matrix=[[0, 1, 0], [0, 0, 1], [1, 0, 0]],
                width=960,
                height=540,
                focal=677,
            ),
            scene=dict(
                environment="simulator",
                ground="mat",
                ball="orange",
                finish="chrome",
                disturbance="none",
            ),
        )
        build_stage(stage, plan)
        for name in (
            "Desk",
            "Bottle",
            "Lid",
            "Towel",
            "SideFill",
            "PowerLead",
            "Floor",
            "Panel0",
            "Panel1",
            "Sky",
            "WindowSill",
        ):
            self.assertTrue(stage.GetPrimAtPath("/World/" + name))
        self.assertFalse(stage.GetPrimAtPath("/World/ImpactScreen"))
        towel = np.asarray(stage.GetAttributeAtPath("/World/Towel.points").Get())
        self.assertTrue(np.isfinite(towel).all())
        self.assertGreater(np.ptp(towel[:, 2]), 0.3)
        self.assertTrue(stage.GetAttributeAtPath("/World/Towel.doubleSided").Get())
        mat = np.asarray(stage.GetAttributeAtPath("/World/Mat.points").Get())
        np.testing.assert_allclose(mat[0], [0.433, 0.296, 0])
        np.testing.assert_allclose(mat[:, 2], 0)
        self.assertGreater(np.cross(mat[1] - mat[0], mat[2] - mat[1])[2], 0)
        np.testing.assert_allclose(
            np.asarray(stage.GetAttributeAtPath("/World/Floor.points").Get())[:, 2],
            -0.006,
        )
        for material, source in (
            ("Oak", "wood.jpg"),
            ("PracticeTurf", "Grass005_1K-JPG_Color.jpg"),
        ):
            path = stage.GetAttributeAtPath(
                "/World/Looks/" + material + "/Color.inputs:file"
            ).Get()
            self.assertEqual(Path(path.path).name, source)

    @unittest.skipUnless(
        find_spec("h5py")
        and all(
            os.getenv(k) for k in ("IMC_MANIFEST", "DIMPLE_OMNI_EVENTS", "ARC_LAB_ROOT")
        ),
        "requires local development selection, Arc Lab and event roster",
    )
    def test_private_transfer_grip_contact_and_control(self):
        from vision.engine_video import read_events
        from vision.omni_contact import make_interaction
        from vision.omni_equipment import equip
        from vision.omni_lie import fit_lie
        from vision.omni_motion import fit_reach, wrap_swing
        from vision.omni_scenes import assignments, setup

        events = read_events(Path(os.environ["DIMPLE_OMNI_EVENTS"]))
        lookup = {e["id"]: e for e in events}
        rows = assignments(events)
        track = load_track(Path(os.environ["IMC_MANIFEST"]))
        paths = []
        for index in (71, 72):
            row = rows[index]
            base, _ = setup(lookup[row["event"]], row, Path(os.environ["ARC_LAB_ROOT"]))
            equip(base, "7i")
            base, _, before = fit_lie(wrap_swing(base, "measured"), row)
            base = fit_reach(base)
            driven = retarget(base, track)
            self.assertEqual(before, make_interaction(driven, row))
            for t in np.linspace(-0.080, 0.080, 33):
                np.testing.assert_array_equal(driven.motion(t), base.motion(t))
            path = []
            for t in np.linspace(-1.8, 1.2, 181):
                j, axes = driven.body(t)
                np.testing.assert_allclose(np.linalg.det(axes), 1, atol=1e-8)
                m = driven.motion(t)
                shaft = m[9:12] / np.linalg.norm(m[9:12])
                np.testing.assert_allclose(j["club"], driven.pose(t)[2], atol=1e-10)
                np.testing.assert_allclose(
                    j["grip"],
                    m[6:9] + driven.lift + (driven.grip_length - 0.1) * m[9:12],
                    atol=1e-9,
                )
                for side, sign in (("left", 1), ("right", -1)):
                    np.testing.assert_allclose(
                        j[side + "Wrist"], j["grip"] + sign * 0.041 * shaft, atol=1e-10
                    )
                    for a, b, k in (
                        ("Hip", "Knee", 0.449),
                        ("Knee", "Ankle", 0.449),
                        ("Shoulder", "Elbow", 0.342),
                        ("Elbow", "Wrist", 0.342),
                    ):
                        self.assertAlmostEqual(
                            np.linalg.norm(j[side + a] - j[side + b]), k * driven.scale
                        )
                if row["control"]:
                    np.testing.assert_array_equal(driven.pose(t)[0], driven.origin)
                path.append(j["club"])
            paths.append(np.array(path))
        np.testing.assert_allclose(paths[1], paths[0] + [0, -0.16, 0], atol=1e-9)
