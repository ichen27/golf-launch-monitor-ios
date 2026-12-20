"""Independent forward kinematics on both exported formats. No footage needed."""

import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np
from scipy.spatial.transform import Rotation

from vision.video_swing_rig import _grip, _limb, _orientations, _positions, export_clip


def example(n=48):
    p = np.zeros((n, 33, 3))
    t = np.linspace(0, np.pi, n)
    for i, sign in enumerate([1, -1]):
        p[:, 7 + i] = (sign * 0.08, 1.62, 0.05)
        p[:, 11 + i] = (sign * 0.195, 1.405, 0.125)
        p[:, 13 + i] = (sign * 0.235, 1.215, 0.30)
        p[:, 15 + i] = np.column_stack(
            (
                0.16 * np.cos(t) + sign * 0.0525,
                1.04 + 0.17 * np.sin(t),
                0.41 + 0.05 * np.sin(t),
            )
        )
        p[:, 17 + i] = p[:, 15 + i] + [0, -0.05, 0.05]
        p[:, 19 + i] = p[:, 15 + i] + [0, -0.08, 0.06]
        p[:, 23 + i] = (sign * 0.098, 0.90, 0)
        p[:, 25 + i] = (sign * 0.175, 0.50, 0.10)
        p[:, 27 + i] = (sign * 0.198, 0.07, 0)
        p[:, 29 + i] = (sign * 0.198, 0, -0.05)
        p[:, 31 + i] = (sign * 0.245, 0, 0.16)
    p[:, 0] = [0, 1.62, 0.14]
    turn = Rotation.from_euler("Y", np.linspace(-2, 2, n)).as_matrix()
    return (
        p @ turn.transpose(0, 2, 1)
        + np.stack([0.03 * t, t * 0, t * 0.02], axis=1)[:, None]
    )


def read_bvh(path):
    """Read hierarchy, channel order and samples without exporter internals."""
    text, motion = path.read_text().split("MOTION\n")
    stack, names, parents, offsets, orders = [], [], [], [], []
    for row in text.splitlines():
        key, *args = row.split()
        if key in ("ROOT", "JOINT"):
            parents.append(stack[-1] if stack else -1)
            stack.append(len(names))
            names.append(args[0])
        elif key == "End":
            stack.append(None)
        elif key == "}":
            stack.pop()
        elif key == "OFFSET" and stack[-1] is not None:
            offsets.append(np.array(args, float) * 0.01)
        elif key == "CHANNELS":
            orders.append("".join(v[0] for v in args if v.endswith("rotation")))
    frames, step, *samples = motion.splitlines()
    n = int(frames.split()[-1])
    data = np.loadtxt(samples)
    rotations = data[:, 3:].reshape(n, len(names), 3)
    world = []
    positions = np.empty((n, len(names), 3))
    for j, parent in enumerate(parents):
        rot = Rotation.from_euler(orders[j], rotations[:, j], degrees=True).as_matrix()
        if parent < 0:
            world.append(rot)
            positions[:, j] = offsets[j] + data[:, :3] * 0.01
        else:
            world.append(world[parent] @ rot)
            positions[:, j] = positions[:, parent] + world[parent] @ offsets[j]
    return names, positions, float(step.split()[-1]), np.stack(world, axis=1)


class RigTests(unittest.TestCase):
    def test_grip_projects_onto_both_reach_limits(self):
        shoulders = np.array([[[0.195, 0, 0], [-0.195, 0, 0]]] * 3)
        wrists = np.array([[[0.0525, 0, 0], [-0.0525, 0, 0]]] * 3)
        wrists += np.array([[0, 0.4, 0], [0, 0.9, 0.1], [0.82, 0.32, 0]])[:, None]
        fitted = _grip(shoulders, wrists)
        np.testing.assert_allclose(fitted[0], wrists[0])
        np.testing.assert_allclose(
            fitted[:, 0] - fitted[:, 1], wrists[:, 0] - wrists[:, 1]
        )
        self.assertLessEqual(np.linalg.norm(fitted - shoulders, axis=-1).max(), 0.599)

    def test_wrist_pair_stays_together_at_inner_reach_limit(self):
        shoulders = np.array([[[0.195, 0, 0], [-0.195, 0, 0]]] * 3)
        wrists = np.array([[[0.0525, 0, 0], [-0.0525, 0, 0]]] * 3)
        wrists += np.array([[0.1425, 0, 0], [-0.1425, 0.01, 0], [0, 0.4, 0]])[:, None]
        fitted = _grip(shoulders, wrists)
        np.testing.assert_allclose(
            fitted[:, 0] - fitted[:, 1], wrists[:, 0] - wrists[:, 1]
        )
        self.assertGreaterEqual(
            np.linalg.norm(fitted - shoulders, axis=-1).min(), 0.053
        )
        np.testing.assert_allclose(fitted[2], wrists[2])

    def test_extension_keeps_endpoints_when_bend_hint_reverses(self):
        t = np.arange(-12, 13)
        shoulder = np.zeros((len(t), 3))
        hand = shoulder + [0, 0, 0.595]
        hint = hand / 2
        hint[:, 0] = 0.05 * np.sign(t)
        upper, lower, normal = _limb(
            shoulder, hint, hand, 0.326, 0.273, shoulder + [1, 0, 0]
        )
        np.testing.assert_allclose(upper + lower, hand, atol=1e-12)
        np.testing.assert_allclose(np.linalg.norm(normal, axis=1), 1)
        self.assertTrue((np.sum(normal[:-1] * normal[1:], axis=1) > 0).all())

    def test_near_vertical_foot_does_not_reverse_when_toe_crosses_heel(self):
        points = np.repeat(example()[[20]], 24, axis=0)
        points[:, 31] = points[:, 29] + [0, -0.1, 0.08]
        points[5:19, 31, 2] = points[5:19, 29, 2] + np.linspace(0.02, -0.02, 14)
        root, world = _orientations(points)
        xyz = _positions(root, world)
        direction = world[:, 15, :, 2]
        self.assertGreater(np.sum(direction[1:] * direction[:-1], axis=1).min(), 0.90)
        np.testing.assert_allclose(xyz[:, 15], points[:, 27], atol=1e-8)
        np.testing.assert_allclose(root, points[:, 23:25].mean(1), atol=1e-8)

    def test_nearly_straight_elbows_follow_wrist_pair_through_extension(self):
        points = example()
        # Begin and end within reach, deliberately extending beyond both arms in between.
        phase = np.sin(np.linspace(0, np.pi, len(points)))
        points[:, 15:17, 1] -= 0.4 * phase[:, None]
        points[:, 13:15] = (points[:, 11:13] + points[:, 15:17]) / 2
        root, world = _orientations(points)
        np.testing.assert_allclose(np.linalg.det(world), 1.0, atol=1e-8)
        for i in (8, 12):
            hand = world[:, i - 1].swapaxes(1, 2) @ world[:, i]
            steps = hand[1:] @ hand[:-1].swapaxes(1, 2)
            self.assertLess(
                np.rad2deg(Rotation.from_matrix(steps).magnitude()).max(), 35
            )
        positions = _positions(root, world)
        hands = positions[:, [8, 12]]
        np.testing.assert_allclose(
            hands[:, 0] - hands[:, 1], points[:, 15] - points[:, 16], atol=1e-8
        )
        self.assertGreater(
            np.max(np.linalg.norm(hands - points[:, 15:17], axis=2)), 0.03
        )
        for j, length in ((7, 0.326), (8, 0.273), (11, 0.326), (12, 0.273)):
            np.testing.assert_allclose(
                np.linalg.norm(positions[:, j] - positions[:, j - 1], axis=1), length
            )

    def test_rejects_invalid_or_degenerate_input(self):
        for points, fps in (
            (example(1), 30),
            (example()[:, :32], 30),
            (example(), 0),
            (np.zeros((3, 33, 3)), 30),
            (np.full((3, 33, 3), np.nan), 30),
        ):
            with self.assertRaises(ValueError):
                export_clip(points, fps, "unused")

    @unittest.skipUnless(find_spec("pxr"), "requires OpenUSD")
    def test_bvh_and_usd_reconstruct_same_motion(self):
        from pxr import Usd, UsdGeom, UsdSkel

        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "swing.v2"
            points = example()
            report = export_clip(points, 29.97, path)
            file = Path(str(path) + ".bvh")
            names, xyz, step, world = read_bvh(file)
            # Blender treats root position channels as absolute. A nonzero
            # bind offset creates incompatible root heights across readers.
            self.assertTrue(
                file.read_text()
                .splitlines()[3]
                .strip()
                .endswith("OFFSET 0.00000 0.00000 0.00000")
            )
            self.assertEqual(len(set(names)), 21)
            self.assertAlmostEqual(step, 1 / 29.97, places=10)
            self.assertGreater(report["wrist_travel_m"], 0.55)
            self.assertGreater(report["root_travel_m"], 0.1)
            self.assertLess(report["max_bone_error_m"], 1e-10)
            self.assertLess(report["max_joint_step_deg"], 25)
            self.assertLess(report["wrist_rmse_m"], 1e-6)
            self.assertLess(report["ankle_rmse_m"], 1e-6)
            np.testing.assert_allclose(xyz[:, 0], points[:, 23:25].mean(1), atol=1e-7)
            np.testing.assert_allclose(xyz[:, [8, 12]], points[:, 15:17], atol=1e-7)

            stage = Usd.Stage.Open(str(path) + ".usdc")
            self.assertEqual(UsdGeom.GetStageUpAxis(stage), "Y")
            self.assertEqual(UsdGeom.GetStageMetersPerUnit(stage), 1.0)
            self.assertAlmostEqual(stage.GetTimeCodesPerSecond(), 29.97)
            self.assertEqual(stage.GetEndTimeCode(), len(points) - 1)
            skel = UsdSkel.Skeleton.Get(stage, "/Swing/Skeleton")
            preview = UsdGeom.BasisCurves.Get(stage, "/Swing/Preview")
            cache = UsdSkel.Cache()
            q = cache.GetSkelQuery(skel)
            self.assertTrue(q.HasBindPose() and q.HasRestPose() and q.GetAnimQuery())
            self.assertEqual([p.split("/")[-1] for p in q.GetJointOrder()], names)
            self.assertEqual(list(skel.GetJointNamesAttr().Get()), names)
            np.testing.assert_allclose(
                np.asarray(skel.GetRestTransformsAttr().Get())[0], np.eye(4)
            )
            anim = UsdSkel.Animation.Get(stage, "/Swing/Animation")
            keys = np.stack(
                [np.array(anim.GetRotationsAttr().Get(t)) for t in range(len(points))]
            )
            self.assertTrue((np.sum(keys[1:] * keys[:-1], axis=-1) >= 0).all())
            sampled = np.array(
                [np.array(q.ComputeJointSkelTransforms(t)) for t in range(len(points))]
            )
            np.testing.assert_allclose(sampled[:, :, 3, :3], xyz, atol=1e-6)
            np.testing.assert_allclose(
                sampled[:, :, :3, :3], world.swapaxes(-1, -2), atol=1e-6
            )
            for t in (0, len(points) // 2, len(points) - 1):
                view = np.array(preview.GetPointsAttr().Get(t)).reshape(-1, 2, 3)
                np.testing.assert_allclose(view[:20, 1], xyz[t, 1:], atol=1e-6)
