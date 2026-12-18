"""Rest-space math and timing for private, render-only camera comparisons."""

import json
import os
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision.omni_comparison import TICKS
from vision.omni_hands import _frame, forearm_offsets, wrist_targets
from vision.omni_scan import Rig, _segment, normals


class ScanTests(unittest.TestCase):
    def test_comparison_cannot_generate_training_captures(self):
        from vision.omni_render import capture

        for plan in (dict(review_only=True), dict(scan=True)):
            with self.assertRaisesRegex(ValueError, "training captures"):
                capture(plan, None, None)

    @unittest.skipUnless(find_spec("cv2"), "requires OpenCV")
    def test_visual_phone_burst_cannot_attach_labels(self):
        from vision.omni_phone import process_folder

        with tempfile.TemporaryDirectory() as folder:
            source = Path(folder)
            (source / "plan.json").write_text('{"review_only":true}')
            with self.assertRaisesRegex(ValueError, "training labels"):
                process_folder(source, source / "out", answers=source / "answers.json")

    def test_bone_rotation_preserves_cross_section(self):
        a = np.array([0, 0, 0.31])
        for b in ([0.0, 0.0, 0.32], [0.0, 0.0, -0.35], [0.1, -0.19, 0.21]):
            b = np.array(b)
            mat = _segment(a, b)
            np.testing.assert_allclose(mat @ a, b, atol=1e-12)
            np.testing.assert_allclose(mat[:, :2].T @ mat[:, :2], np.eye(2), atol=1e-12)
            self.assertGreater(np.linalg.det(mat), 0)
        with self.assertRaisesRegex(ValueError, "Collapsed"):
            _segment(a, np.zeros(3))

    def test_vertex_normals_follow_winding(self):
        points = np.array(
            [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0, 0, 0]], float
        )
        triangles = np.array([[0, 1, 2], [0, 2, 3], [0, 0, 4]])
        n = normals(points, triangles)
        np.testing.assert_allclose(n, [[0, 0, 1]] * 4 + [[0, 0, 0]])
        np.testing.assert_allclose(normals(points, triangles[:, ::-1]), -n)

    def test_forearm_follows_the_cuff_around_a_crossing_handle(self):
        pose = dict(
            socket=[0, 0, 0],
            shaft=[0, 0, 1],
            face=np.eye(3),
            elbows=[[0.14, 0.05, 1.13], [0.035, -0.025, 1.106]],
        )
        center, axes = _frame(pose, 0.9)
        wrist = wrist_targets(pose, 0.9)[1]
        elbow = np.array(pose["elbows"][1])
        fraction = np.array([0, 0.25, 1])
        before = (wrist + fraction[:, None] * (elbow - wrist)) * [1, -1, 1]
        correction = forearm_offsets(pose, 0.9, 1, fraction)
        np.testing.assert_allclose(correction[[0, 2]], 0, atol=1e-12)
        after = (before + correction - center) @ axes.T
        self.assertLess(np.linalg.norm(before[1, :2]), 0.045)
        self.assertGreater(np.linalg.norm(after[1, :2]), 0.07)

    def test_sampling_has_no_room_flight_beyond_impact_window(self):
        self.assertEqual(len(TICKS), 205)
        self.assertEqual(TICKS[:172], list(range(72, 416, 2)))
        self.assertEqual(TICKS[172:], list(range(416, 449)))

    @unittest.skipUnless(
        os.getenv("DIMPLE_PRIVATE_RIG"), "requires local licensed package"
    )
    def test_all_rendered_poses_clear_the_butt_and_seat_the_shoes(self):
        path = Path(os.environ["DIMPLE_PRIVATE_RIG"])
        with np.load(path / "rig.npz", allow_pickle=False) as archive:
            rig = Rig(archive)
        action = json.loads((path / "swing.json").read_text())
        plan = json.loads((path / "shot.json").read_text())
        self.assertTrue(plan["review_only"])
        self.assertTrue(plan["scan"])
        self.assertEqual(action["ticks"], TICKS)
        self.assertEqual(action["camera"], plan["camera"])
        for pose in action["poses"] + [p for group in plan["frames"] for p in group]:
            center, axes = _frame(pose, plan["length"])
            xyz = rig.deform(pose, plan["length"])
            self.assertTrue(np.isfinite(xyz).all())
            self.assertAlmostEqual(xyz[:, 2].min(), -0.006, delta=0.0005)
            local = (xyz - center) @ axes.T
            handle = local[(local[:, 2] < 0.10) & (local[:, 2] > -0.14)]
            self.assertGreater(np.linalg.norm(handle[:, :2], axis=1).min(), 0.0145)


if __name__ == "__main__":
    unittest.main()
