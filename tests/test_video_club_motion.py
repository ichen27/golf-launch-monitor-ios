"""Synthetic tests for paired wrist reach, camera constraints and USD round trips."""

import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision.video_club_assets import make_character, make_equipment, wrist_offsets
from vision.video_club_export import build, head_vertices, quaternions, write
from vision.video_club_motion import ray_error, reference, refine, solve
from vision.video_club_projection import measure
from vision.video_club_render import png, prepare, studio
from vision.video_swing_rig import _PARENT, _positions

CAMERA = dict(
    right=[1.0, 0.0, 0.0],
    up=[0.0, 1.0, 0.0],
    toward=[0.0, 0.0, 1.0],
    scale=200.0,
    center=[300.0, 480.0],
    crop_center=[300, 300],
    side_px=600,
)


def pose(lefty):
    from scipy.spatial.transform import Rotation

    n = 54
    world = np.tile(np.eye(3), (n, len(_PARENT), 1, 1))
    world[:, 0:3] = Rotation.from_euler("x", 17, degrees=True).as_matrix()
    t = np.linspace(0, 1, n)
    for index, sign in ((6, 1), (10, -1)):
        turn = sign * np.column_stack((t * 75, t * -33, (-70 + t * 65)))
        world[:, index : index + 2] = Rotation.from_euler(
            "XYZ", turn, degrees=True
        ).as_matrix()[:, None]
    p = _positions(np.tile([0.0, 0.86, 0.0], (n, 1)), world)
    target = np.column_stack(
        (
            np.sin(t * 2 * np.pi) * (-0.28 if not lefty else 0.28),
            0.8 + 0.6 * np.sin(t * 2 * np.pi) ** 2,
            np.full(n, 0.44),
        )
    )
    p[:, 8] = target + [0.05, 0.01, 0]
    p[:, 12] = target - [0.05, 0.01, 0]
    return p, world


def synthetic(lefty=False, head=None):
    if head is None:
        head = np.array([[0.0, 0.0, -0.83]])
    p, world = pose(lefty)
    return solve(
        p, world, 23, 32, 30.0, "7i", lefty, CAMERA, [], head, [10, 15, 28, 35]
    )


class Constraints(unittest.TestCase):
    def test_refine_direction_without_changing_line_of_sight_component(self):
        prior = np.tile([0.0, -0.8, 0.6], (11, 1))
        direction = [
            dict(key=4, dx=0.5, dy=np.sqrt(0.75), source="manual", confidence=0.95)
        ]
        refined, n, _ = refine(
            prior, CAMERA, direction, np.tile([1.0, 0.0, 0.0], (11, 1)), 9
        )
        self.assertEqual(n, 1)
        np.testing.assert_allclose(refined[:, 2], prior[:, 2])
        self.assertLess(abs(ray_error(refined, CAMERA, direction)[0]), 3)
        self.assertTrue(np.allclose(np.linalg.norm(refined, axis=1), 1))
        with self.assertRaises(ValueError):
            refine(prior, CAMERA, direction * 2, prior, 9)

    def test_rejects_repeated_labels_before_writing(self):
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder)
            with self.assertRaisesRegex(ValueError, "repeated"):
                build(target, [{"id": "G0000"}] * 2, {}, {}, target)
            self.assertFalse(list(target.iterdir()))

    def test_phase_order_and_laterality(self):
        p, _ = pose(False)
        t = np.arange(len(p))
        a = reference(t, 23, 32, 30, "Driver", False, [10, 15, 28, 35], p[:, 8])[0]
        b = reference(t, 23, 32, 30, "Driver", True, [10, 15, 28, 35], p[:, 8])[0]
        np.testing.assert_allclose(a * [-1, 1, 1], b)
        self.assertLess(a[10, 0], -0.94)
        self.assertGreater(a[23, 1], 0)
        self.assertLess(a[32, 1], -0.8)
        with self.assertRaises(ValueError):
            reference(t, 23, 32, 30, "7i", False, [12, 11, 26, 33], p[:, 8])

    def test_clearance_review_preserves_unmarked_keys_and_both_sockets(self):
        for lefty in [False, True]:
            body, world = pose(lefty)
            head = np.array([[0.0, 0.0, -0.83]])
            args = (
                body,
                world,
                23,
                32,
                30.0,
                "7i",
                lefty,
                CAMERA,
                [],
                head,
                [10, 15, 28, 35],
            )
            original = solve(*args)
            edited = solve(*args, review_keys=[0, 20, 21, 53], recheck_keys=[21])
            mask = np.ones(len(body), bool)
            mask[[0, 20, 21, 53]] = False
            for a, b in zip(original[:4], edited[:4], strict=True):
                np.testing.assert_allclose(a[mask], b[mask], atol=1e-9)
            xyz, rot, center, axes, report = edited
            np.testing.assert_allclose(np.linalg.det(rot), 1, atol=1e-7)
            expected = center[:, None] + wrist_offsets(lefty) @ axes.transpose(0, 2, 1)
            np.testing.assert_allclose(xyz[:, [8, 12]], expected, atol=1e-5)
            self.assertLess(report["max_grip_gap_mm"], 0.01)
            with self.assertRaises(ValueError):
                solve(*args, review_keys=[32])
            with self.assertRaises(ValueError):
                solve(*args, recheck_keys=[54])

    def test_address_clearance_pins_the_strike_and_both_wrist_anchors(self):
        for lefty in (False, True):
            args = pose(lefty) + (
                23,
                32,
                30.0,
                "7i",
                lefty,
                CAMERA,
                [],
                np.array([[0.0, 0.0, -0.83]]),
                [10, 15, 28, 35],
            )
            baseline = solve(*args, smooth=1, elbow_smooth=2)
            xyz, _, centers, axes, _ = solve(
                *args, smooth=1, elbow_smooth=2, address_backoff_mm=30
            )
            self.assertAlmostEqual(
                centers[0, 0] - baseline[2][0, 0], 0.030 if lefty else -0.030
            )
            np.testing.assert_allclose(centers[23:], baseline[2][23:], atol=1.0e-12)
            np.testing.assert_allclose(axes, baseline[3], atol=1.0e-12)
            wrists = centers[:, None] + wrist_offsets(lefty) @ axes.transpose(0, 2, 1)
            np.testing.assert_allclose(xyz[:, [8, 12]], wrists, atol=1.0e-5)
        for opts in (
            dict(smooth=4.1),
            dict(elbow_smooth=-1.0),
            dict(address_backoff_mm=61),
        ):
            with self.assertRaises(ValueError):
                solve(*args, **opts)

    def test_signed_frames_and_fixed_grip_for_both_sides(self):
        for lefty in [False, True]:
            xyz, world, centers, axes, stats = synthetic(lefty)
            pair = centers[:, None] + wrist_offsets(lefty) @ axes.transpose(0, 2, 1)
            np.testing.assert_allclose(xyz[:, [8, 12]], pair, atol=1e-5)
            np.testing.assert_allclose(np.linalg.det(axes), 1, atol=1e-8)
            np.testing.assert_allclose(np.linalg.det(world), 1, atol=1e-8)
            q = quaternions(axes)
            self.assertTrue(np.all((q[1:] * q[:-1]).sum(1) >= 0))
            self.assertIsNone(stats["fitted_ray_median_deg"])
            self.assertFalse(stats["impact_ray"])


@unittest.skipUnless(find_spec("pxr"), "OpenUSD required")
class PublishedMotion(unittest.TestCase):
    def test_relocated_animation_and_render_skin(self):
        from pxr import Usd, UsdGeom, UsdSkel

        with tempfile.TemporaryDirectory() as folder:
            d = Path(folder)
            src = d / "selection"
            (src / "assets").mkdir(parents=True)
            model = src / "assets/golfer.usdc"
            tool = src / "assets/club.usdc"
            make_character(model, "pine", False)
            part = np.array([[0.0, 0.0, 0.0], [0.01, 0.0, 0.0], [0.0, 0.01, 0.0]])
            data = {}
            for name in ["Lead", "Trail"]:
                data[name + "points"] = part
                data[name + "faces"] = np.array([[0, 1, 2]])
                data[name + "normals"] = np.tile([0.0, 0.0, 1.0], (3, 1))
            np.savez(d / "test.npz", **data)
            make_equipment(tool, "7i", False, d / "test.npz")
            xyz, world, center, axes, _ = synthetic(head=head_vertices(tool))
            write(src / "animated/X.usdc", model, tool, 30, xyz, world, center, axes)
            dest = src.rename(d / "portable")
            stage = Usd.Stage.Open(str(dest / "animated/X.usdc"))
            cache = UsdSkel.Cache()
            cache.Populate(UsdSkel.Root.Get(stage, "/Golfer"), Usd.PrimDefaultPredicate)
            q = cache.GetSkelQuery(UsdSkel.Skeleton.Get(stage, "/Golfer/Skeleton"))
            gear = UsdGeom.Xformable(stage.GetPrimAtPath("/Equipment"))
            for t in [0, 23, 32, 53]:
                matrix = np.asarray(gear.GetLocalTransformation(t))
                expected = matrix[3, :3] + wrist_offsets(False) @ matrix[:3, :3]
                np.testing.assert_allclose(
                    np.asarray(q.ComputeJointSkelTransforms(t))[[8, 12], 3, :3],
                    expected,
                    atol=1e-6,
                )
            mark = dict(
                key=23, dx=1.0, dy=0.0, hand_x=12.0, hand_y=15.0, confidence=0.6
            )
            result = list(
                measure(dest, "X", [mark], CAMERA, dict(CAMERA, distance_m=10.0))
            )
            self.assertEqual([r["projection"] for r in result], ["weak", "pinhole"])
            self.assertTrue(all(r["head_px"] is None for r in result))
            self.assertAlmostEqual(
                result[0]["shaft_deg"],
                ray_error(-axes[:, :, 2], CAMERA, [mark])[0],
                places=4,
            )
            preview = Usd.Stage.CreateInMemory()
            studio(preview)(CAMERA)
            with self.assertRaisesRegex(ValueError, "identifier"):
                prepare(preview, dest, "../X")
            _, update, n = prepare(preview, dest, "X")
            self.assertEqual(n, 54)
            self.assertGreater(update(32), 0)
            png(d / "test.png", np.zeros((2, 2, 3), dtype="uint8"))
            self.assertEqual((d / "test.png").read_bytes()[:8], b"\x89PNG\r\n\x1a\n")
