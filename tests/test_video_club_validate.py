"""Independent motion and geometry checks with synthetic keys and triangles."""

import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np
from scipy.spatial.transform import Rotation

from vision.video_club_dynamics import compare, describe, save, stats
from vision.video_club_validate import fk, keys, manifest, overlaps, rigid


class Geometry(unittest.TestCase):
    def test_handle_and_exposed_crossings_in_moving_club_space(self):
        # One arm triangle. Its first crossing lies near a wrist anchor.
        # The other is on the exposed shaft. Frame 2 is beyond the hosel.
        local = np.tile([[-0.02, -0.02, 0], [0.02, -0.02, 0], [0, 0.02, 0]], (4, 1, 1))
        local[:, :, 2] = np.array([0.064, -0.31, -1.0, -0.12])[:, None]
        local[3, :, 0] += 0.1
        mats = np.tile(np.eye(4), (4, 1, 1))
        mats[:, :3, :3] = Rotation.from_euler(
            "y", [15, 40, 80, 90], degrees=True
        ).as_matrix()
        mats[:, 3, :3] = [1, 0.8, 2]
        world = local @ mats[:, :3, :3] + mats[:, None, 3, :3]

        def check(group):
            return overlaps(
                world, np.array([[0, 1, 2]]), np.array([group]), mats, -0.85, 0.10
            )

        arm = check(2)
        self.assertEqual(arm["handle_indices"], "0")
        self.assertEqual(arm["exposed_indices"], "1")
        self.assertEqual(arm["distal_indices"], "1")
        self.assertEqual(arm["crossing_keys"], 2)
        self.assertEqual(check(0)["distal_indices"], "0 1")

    def test_non_rigid_transform_rejected(self):
        for value in (-1, 1.01, np.nan):
            matrix = np.eye(4)
            matrix[1, 1] = value
            with self.assertRaises(ValueError):
                rigid(matrix)

    def test_missing_and_repeated_ids_rejected_before_loading_usd(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "animated").mkdir()
            (root / "animated/demo.usdc").touch()
            for rows in ("", "other\n", "demo\ndemo\n"):
                (root / "index.csv").write_text("id\n" + rows)
                with self.assertRaisesRegex(ValueError, "ID set"):
                    manifest(root)


class Motion(unittest.TestCase):
    def setUp(self):
        # Two identical takes. A step across the clip boundary is invalid.
        shaft = Rotation.from_euler("y", [0, 80, 0], degrees=True).as_matrix()
        roll = Rotation.from_euler("z", [0, 45, 20], degrees=True).as_matrix()
        axes = np.tile(shaft @ roll, (2, 1, 1))
        pos = np.zeros((6, 3, 3))
        pos[[1, 4], :, 0] = [0.03, 0.06, 0.14]
        self.data = dict(
            id=np.repeat(["A", "B"], 3),
            key=np.tile(np.arange(3), 2),
            top=np.ones(6, int),
            hit=np.full(6, 2),
            fps=np.full(6, 30),
            names=np.array(["Hand"]),
            club=axes,
            joints=axes[:, None],
            pos=pos,
        )

    def test_roll_is_independent_of_shaft_turn(self):
        s = stats(self.data)
        np.testing.assert_allclose(s["roll"], [0, 45, -25] * 2, atol=1e-8)
        np.testing.assert_allclose(s["values"]["shaft"], [0, 80, 80] * 2, atol=1e-8)
        for category in ["roll_flip", "shaft_flip", "wrist_flip", "face_flip"]:
            np.testing.assert_array_equal(
                s["flags"][category], [False, True, False] * 2
            )
        self.assertIn("4 adjacent steps", describe(self.data, s)[0])

    def test_saved_track_comparison_requires_matching_keys(self):
        with tempfile.TemporaryDirectory() as folder:
            out = Path(folder) / "prior"
            s = stats(self.data)
            save(out, self.data, s)
            archive = out.with_suffix(".npz")
            self.assertIn(
                "Compared with previous", "\n".join(compare(self.data, s, archive))
            )
            self.data["key"][1] = 7
            with self.assertRaisesRegex(ValueError, "comparison mismatch"):
                compare(self.data, s, archive)


@unittest.skipUnless(find_spec("pxr"), "requires OpenUSD")
class Skeleton(unittest.TestCase):
    def test_reconstruct_and_reject_missing_rotation_key(self):
        from pxr import Usd, UsdSkel

        from vision.video_swing_rig import _OFFSET, _positions, _usd

        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "test.usdc"
            local = np.tile(_OFFSET, (4, 1, 1))
            local[:, 0, 0] = [0, 0.02, 0.03, 0.04]
            q = np.tile([0.0, 0.0, 0.0, 1.0], (4, 21, 1))
            turns = Rotation.from_euler("y", [0, 10, 20, 40], degrees=True)
            q[:, 0] = turns.as_quat()
            world = np.repeat(turns.as_matrix()[:, None], 21, axis=1)
            xyz = _positions(local[:, 0], world)
            _usd(path, 30, local, q, xyz, world)
            stage = Usd.Stage.Open(str(path))
            times = keys(
                stage,
                dict(
                    frames=4,
                    fps=30,
                    source_start=10,
                    source_end=13,
                    top_key=1,
                    impact_key=2,
                ),
            )
            _, _, _, sampled, _, _ = fk(stage, "/Swing", "Animation", times)
            np.testing.assert_allclose(sampled[:, :, 3, :3], xyz, atol=1e-6)
            anim = UsdSkel.Animation.Get(stage, "/Swing/Animation")
            anim.GetRotationsAttr().ClearAtTime(2)
            with self.assertRaisesRegex(ValueError, "sparse skeleton channel"):
                fk(stage, "/Swing", "Animation", times)
