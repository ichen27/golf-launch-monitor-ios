import json
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision.app_shutter import plan, projected, sensor_pose
from vision.camera_movie import audit_movie, cameras, validate_render
from vision.matched_camera import camera, project


def recording(view):
    portrait = view == "behind"
    return dict(
        pts=[0, 250, 501, 1002, 1252, 1503],
        timescale=60000,
        fps=240,
        exposure_s=0.000999,
        iso=100,
        readout_s=None,
        rotation_deg=-90 if portrait else 0,
        tee_m=0,
        last_rest=2,
        view=view,
        camera=camera(
            [1920, 1080],
            [1200, 580],
            [-0.1, -0.27, -np.pi / 2 if portrait else 0],
            1350,
            2.1,
        ),
    )


class SensorTests(unittest.TestCase):
    def test_projection_before_display_rotation(self):
        for view in ("behind", "trail"):
            cam = recording(view)["camera"]
            ball = np.array([0.34, -0.78, 0.021335])
            m, mm = sensor_pose(cam, ball)
            self.assertAlmostEqual(np.linalg.det(m), 1.0)
            self.assertAlmostEqual(mm * 1920 / 36, 1350)
            for p in ([0, 0, 0.021335], [0.4, 0.05, 0.21]):
                stage = [p[0] + ball[0], ball[1] - p[1], p[2]]
                np.testing.assert_allclose(
                    projected(cam, stage, ball), project(cam, p), atol=1e-6
                )

    def test_gap_is_kept_in_both_movie_and_player_clock(self):
        p = recording("trail")
        a = plan(p, 2, 2)
        self.assertEqual([x["pts"] for x in a], [0, 251, 752, 1002])
        self.assertAlmostEqual((a[2]["mid"] - a[1]["mid"]) / 240, 501 / 60000)
        self.assertAlmostEqual((a[1]["mid"] + a[2]["mid"]) / 2, 324)
        self.assertEqual(len(a[0]["ticks"]), 9)
        p["readout_s"] = -0.002
        b = plan(p, 2, 2)
        self.assertGreater(np.ptp(b[0]["ticks"]), np.ptp(a[0]["ticks"]))
        self.assertAlmostEqual(np.mean(b[0]["ticks"]), a[0]["mid"])

    def test_reject_retimed_or_mismatched_renders(self):
        p = recording("trail")
        ball = [0.01, -0.8, 0.021335]
        rows = plan(p, 2, 2, scale=2)
        for i, r in enumerate(rows):
            pos = [ball[0] + max(0, i - 1) / 8, ball[1], ball[2]]
            r.update(
                index=i, ball_m=pos, uv={"trail": projected(p["camera"], pos, ball)}
            )
        result = dict(
            sensor_wh=[1920, 1080], contact_tick=324, views=["trail"], records=rows
        )
        self.assertEqual(validate_render(result, p, "trail"), 2)
        with self.assertRaises(ValueError):
            validate_render(result, dict(p, exposure_s=0.0005), "trail")
        rows[2]["uv"]["trail"][1] += 5
        with self.assertRaises(ValueError):
            validate_render(result, p, "trail")
        rows[2]["uv"]["trail"][1] -= 5
        rows[0]["ticks"][1] += 0.05
        with self.assertRaises(ValueError):
            validate_render(result, p, "trail")

    def test_hidden_ball_can_cross_behind_the_camera_after_the_screen(self):
        p = recording("trail")
        ball = [0.01, -0.8, 0.021335]
        matrix, _ = sensor_pose(p["camera"], ball)
        past_camera = matrix[3, :3] + matrix[2, :3]
        rows = plan(p, 2, 2)
        for i, r in enumerate(rows):
            r.update(
                index=i,
                ball_m=ball,
                ball_enabled=True,
                uv={"trail": projected(p["camera"], ball, ball)},
            )
        rows[-1].update(
            ball_m=past_camera.tolist(), ball_enabled=False, uv={"trail": None}
        )
        render = dict(
            sensor_wh=[1920, 1080], contact_tick=324, views=["trail"], records=rows
        )
        self.assertEqual(validate_render(render, p, "trail"), 2)
        rows[-1]["uv"]["trail"] = [0.0, 0.0]
        with self.assertRaises(ValueError):
            validate_render(render, p, "trail")
        rows[-1]["ball_enabled"] = True
        with self.assertRaisesRegex(ValueError, "behind camera"):
            validate_render(render, p, "trail")
        rows[-1]["uv"]["trail"] = None
        self.assertEqual(validate_render(render, p, "trail"), 2)

    def test_invalid_inputs(self):
        for key, val in [
            ("pts", [0, 250, 250, 501]),
            ("exposure_s", 0),
            ("readout_s", float("nan")),
            ("last_rest", -1),
            ("timescale", 0),
        ]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                plan(dict(recording("behind"), **{key: val}), 1, 1)
        with self.assertRaises(ValueError):
            plan(recording("trail"), 4, 3)
        with self.assertRaises(ValueError):
            sensor_pose(
                dict(recording("trail")["camera"], matrix=-np.eye(3)), [0, 0, 0]
            )

    def test_export_does_not_send_records(self):
        a, b = recording("behind"), recording("trail")
        b["private"] = "recording"
        lead = dict(b["camera"], width=960, height=540, focal=736)
        scenes = {"cameras": {"lead": lead}}
        p = cameras(a, b, scenes, 2, 2)
        self.assertNotIn("private", p["trail"])
        self.assertFalse(p["lead"]["observed"])
        self.assertEqual(p["lead"]["camera"]["focal"], 1472)
        self.assertEqual(lead["width"], 960)
        self.assertTrue(p["behind"]["observed"])
        with self.assertRaises(ValueError):
            cameras(a, dict(b, tee_m=0.025), scenes, 2, 2)

    @patch("vision.camera_movie.digest", return_value="test")
    @patch("vision.camera_movie.subprocess.check_output")
    def test_encoded_timing_and_layout(self, probe, _digest):
        pts = [0, 250, 751]
        stream = dict(
            codec_name="h264",
            width=1920,
            height=1080,
            has_b_frames=0,
            pix_fmt="yuv420p",
            time_base="1/60000",
            side_data_list=[dict(rotation=-90)],
        )
        probe.return_value = json.dumps(
            dict(
                streams=[stream],
                packets=[dict(pts=x, flags="K_" if not x else "__") for x in pts],
            )
        ).encode()
        self.assertEqual(audit_movie(Path("out.mov"), "behind", pts)["gaps_after"], [1])
        for view, times in [("trail", pts), ("behind", [0, 250, 500])]:
            with self.assertRaises(ValueError):
                audit_movie(Path("bad.mov"), view, times)
