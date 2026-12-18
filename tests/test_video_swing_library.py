"""Source clocks, anonymous body fits and group boundaries without recordings."""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np
from scipy.spatial.transform import Rotation

from vision.video_swing_library import clip, fit, roster
from vision.video_swing_pose import frames, item


def sample(n):
    a = np.zeros((n, 33, 7), float)
    a[:, :, 5:] = 1
    for j, side in enumerate((1, -1)):
        a[:, 11 + j, :3] = [side * 0.19, 0.5, 0.08]
        a[:, 23 + j, 0] = side * 0.095
        a[:, 27 + j, :3] = [side * 0.19, -0.80, 0]
        a[:, 15 + j, 0] = side * 0.18
        a[:, 15 + j, 1] = np.linspace(0.1, 0.8, n)
        a[:, 15 + j, 2] = 0.43
    return a


def source(**changes):
    row = dict(
        golfer="Player",
        file="one.mp4",
        fps="30000/1001",
        speed="Mixed",
        view="Oblique",
        frames="400",
        source="film",
        club="Iron",
    )
    params = dict(start=42, top=97, impact=147, end=302)
    params.update(changes)
    return item(Path("study"), row, "C001", params)


class VideoTracks(unittest.TestCase):
    def test_events_keep_nearby_source_frames_and_endpoints(self):
        ids = frames(source())
        self.assertEqual((ids[0], ids[-1]), (42, 302))
        self.assertEqual(ids, sorted(set(ids)))
        self.assertTrue(set(range(143, 152)).issubset(ids))
        self.assertLess(len(ids), 100)

    def test_reject_invalid_footage_and_edit_orders(self):
        for params in (
            dict(bottom=180),
            dict(frame_map="42 97 92 147 302"),
            dict(frame_map="42 147 302"),
            dict(top=41),
            dict(estimator="other"),
        ):
            with self.subTest(params=params), self.assertRaises(ValueError):
                source(**params)
        with self.assertRaises(ValueError):
            item(Path("study"), dict(file="../escape.mp4"), "H001", {})

    def test_stance_preserves_laterality_and_wrist_constraint(self):
        a = sample(12)
        p, _ = fit(a, np.arange(12), 12)
        a[:, :, :3] = a[:, :, :3] @ Rotation.from_euler("y", 1.4).as_matrix() + [
            0.3,
            0.4,
            0.5,
        ]
        rotated, _ = fit(a, np.arange(12), 12)
        np.testing.assert_allclose(p, rotated, atol=1e-6)
        self.assertGreater(p[0, 27, 0], p[0, 28, 0])
        self.assertGreater(p[0, 15, 2], p[0, 23, 2])
        np.testing.assert_allclose(np.linalg.norm(p[:, 15] - p[:, 16], axis=1), 0.105)

    def test_pitch_bias_is_removed_and_toe_pivot_touches_floor(self):
        a = sample(40)
        a[:, 31:33, :3] = [0, -0.09, 0.20]
        a[16:, 31, 1] = -0.28
        p, _ = fit(a, np.arange(40), 40)
        from vision.video_swing_rig import _foot_pitch

        pitch = _foot_pitch(p[:, 31:33] - p[:, 29:31])
        toe_y = p[:, 27:29, 1] - 0.07 * np.cos(pitch) - 0.198 * np.sin(pitch)
        np.testing.assert_allclose(toe_y, 0, atol=1e-7)
        np.testing.assert_allclose(p[0, 27:29, 1], 0.07, atol=1e-6)
        self.assertGreater(p[-1, 27, 1], 0.12)
        self.assertAlmostEqual(p[-1, 28, 1], 0.07)

    def test_body_clearance_shift_is_reported_and_preserves_span(self):
        a = sample(20)
        a[:, 15:17, 2] = -0.14
        p, stats = fit(a, np.arange(20), 20)
        self.assertGreater(stats["max_clearance_shift_m"], 0.25)
        self.assertGreater(p[5, 15, 2], 0.15)
        np.testing.assert_allclose(np.linalg.norm(p[:, 15] - p[:, 16], axis=1), 0.105)

    def test_tracking_gaps_are_counted_without_time_compression(self):
        a = sample(8)
        a[[0, 3, 4]] = np.nan
        p, stats = fit(a, np.arange(8) * 3, 22)
        self.assertEqual(len(p), 22)
        self.assertTrue(np.isfinite(p).all())
        self.assertEqual(stats["observed"], 5)
        self.assertEqual(stats["longest_missed_run"], 2)
        with self.assertRaises(ValueError):
            fit(a[:5], np.arange(5), 5)
        with self.assertRaises(ValueError):
            fit(a, [0, 1, 2, 3, 3, 5, 6, 7], 8)

    def test_reconstructed_sequence_uses_explicit_event_indices(self):
        row = source(frame_map="42 45 97 147 302", estimator="heavy")
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)

            def save(fps):
                np.savez(
                    folder / "C001.npz",
                    frame=frames(row),
                    obs=sample(5),
                    crop=row["crop"],
                    fps=fps,
                    estimator="heavy",
                )

            save(row["fps"])
            with patch(
                "vision.video_swing_library.export_clip",
                return_value={"wrist_rmse_m": 0, "max_joint_step_deg": 8},
            ) as export:
                info = clip(row, folder, folder)
                self.assertEqual(export.call_args.args[1], 12)
            self.assertEqual((info["top_key"], info["impact_key"]), (2, 3))
            self.assertEqual(info["flags"], "reconstructed_sequence")
            self.assertEqual(info["clearance"], "private_review")
            self.assertEqual(info["timing"], "ordered_poses")
            save(23)
            with self.assertRaises(ValueError):
                clip(row, folder, folder)

    def test_connected_players_and_replays_stay_together(self):
        rows = []
        for n, (name, film) in enumerate(
            [("A", "f"), ("B", "f"), ("B", "g"), ("C", "g"), ("D", "h")]
        ):
            rows.append(
                dict(
                    id=f"H{n:03}",
                    golfer=name,
                    source_family=film,
                    view="Rear",
                    speed="Real-time",
                    club="Iron",
                    timing="encoded_playback",
                    impact_key=3,
                    top_key=2,
                    flags="none",
                    manual_review="late_start" if n == 1 else "",
                    coverage=1,
                    hand_visibility=0.9,
                    clearance="private_review",
                )
            )
        choices = roster(rows)
        self.assertEqual(len(choices), 4)
        self.assertEqual(choices[1]["first_clip"], "H002")
        self.assertEqual([r["split_group"] for r in rows], ["A", "A", "A", "A", "D"])
        self.assertEqual(sum(r["first_review"] for r in rows), 4)
