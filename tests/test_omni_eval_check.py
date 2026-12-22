import hashlib
import json
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision import omni_eval_check as audit


def manifest():
    return dict(
        id="fixture",
        club="7 iron",
        fps=240,
        setup_frames=audit.SETUP,
        swing_frames=audit.SWING,
        cameras={
            view: dict(width=w, height=h, focal=1354.5454, matrix=np.eye(3).tolist())
            for view, (w, h) in audit.RASTERS.items()
        },
    )


class TestOmniMovieCheck(unittest.TestCase):
    def test_public_schema(self):
        audit._inputs(manifest())
        for change in (
            dict(fps=120),
            dict(id="  "),
            dict(setup_frames=299),
            dict(swing_frames=278),
            dict(answer={}),
            dict(cameras={}),
        ):
            with self.subTest(change=change), self.assertRaises(ValueError):
                audit._inputs(manifest() | change)
        for change in (
            dict(eye=[0, 0, 0]),
            dict(focal=float("nan")),
            dict(width=1920),
            dict(matrix=np.diag([-1, 1, 1]).tolist()),
            dict(matrix=[[1, 0, 0]]),
        ):
            data = manifest()
            data["cameras"]["behind"].update(change)
            with self.subTest(change=change), self.assertRaises(ValueError):
                audit._inputs(data)

    def test_packet_order_does_not_hide_retiming(self):
        stream = dict(codec_name="h264", width=1920, height=1080, time_base="1/60000")
        packets = [
            dict(pts=i * 250, duration=250)
            for i in reversed(range(audit.SETUP + audit.SWING))
        ]
        info = dict(
            format=dict(format_name="mov,mp4"),
            streams=[stream],
            packets=packets,
        )
        audit._clock(info, (1920, 1080))
        for change in (dict(pts=251), dict(pts=0), dict(duration=249)):
            with (
                patch.dict(packets[-2], change),
                self.assertRaisesRegex(ValueError, "timestamp"),
            ):
                audit._clock(info, (1920, 1080))
        with (
            patch.dict(stream, side_data_list=[dict(rotation=-90)]),
            self.assertRaisesRegex(ValueError, "upright"),
        ):
            audit._clock(info, (1920, 1080))
        packets.pop()
        with self.assertRaisesRegex(ValueError, "frame count"):
            audit._clock(info, (1920, 1080))

    def test_sampled_frame_health(self):
        frames = np.zeros((5, 12, 18), np.uint8)
        frames[:, :, 6:] = 80
        for phase in ("setup", "swing"):
            with self.assertRaisesRegex(ValueError, "Frozen"):
                audit._segment(frames, phase)
        # One changed pixel resembles sensor noise. This is plausible at setup,
        # but a golfer swinging should cause larger regions to change.
        frames[2, 3, 0] = 1
        setup = audit._segment(frames, "setup")
        self.assertEqual(setup["adjacent_duplicates"], 2)
        self.assertEqual(setup["duplicate_fraction"], 0.6)
        with self.assertRaisesRegex(ValueError, "Frozen swing"):
            audit._segment(frames, "swing")
        frames[1] = 7
        with self.assertRaisesRegex(ValueError, "Blank setup frame 1"):
            audit._segment(frames, "setup")

    @unittest.skipUnless(
        shutil.which("ffprobe") and shutil.which("ffmpeg"), "needs FFmpeg"
    )
    def test_real_three_view_decode_and_duplicate_camera(self):
        with (
            tempfile.TemporaryDirectory() as d,
            patch.multiple(audit, SETUP=3, SWING=5),
        ):
            folder = Path(d)
            (folder / "input.json").write_text(json.dumps(manifest()))
            for i, (view, (w, h)) in enumerate(audit.RASTERS.items()):
                frames = np.full((8, h // 10, w // 10), 32 + 10 * i, dtype=np.uint8)
                for n, image in enumerate(frames):
                    image[25:60, 5 * n : 5 * n + 45] = 200
                subprocess.run(
                    [
                        "ffmpeg",
                        "-v",
                        "error",
                        "-f",
                        "rawvideo",
                        "-pix_fmt",
                        "gray",
                        "-s",
                        f"{w // 10}x{h // 10}",
                        "-r",
                        "240",
                        "-i",
                        "-",
                        "-vf",
                        f"scale={w}:{h}:flags=neighbor",
                        "-filter_threads",
                        "1",
                        "-c:v",
                        "libx264",
                        "-threads",
                        "1",
                        "-preset",
                        "ultrafast",
                        "-pix_fmt",
                        "yuv420p",
                        str(folder / f"{view}.mp4"),
                    ],
                    input=frames.tobytes(),
                    check=True,
                )
            report = audit.check(folder)
            json.dumps(report, allow_nan=False)
            self.assertEqual(set(report["views"]), set(audit.RASTERS))
            for name, row in report["views"].items():
                self.assertEqual(row["setup"]["frames"], 3)
                self.assertEqual(row["swing"]["frames"], 5)
                self.assertEqual(
                    row["sha256"],
                    hashlib.sha256((folder / f"{name}.mp4").read_bytes()).hexdigest(),
                )
            shutil.copyfile(folder / "trail.mp4", folder / "lead.mp4")
            with self.assertRaisesRegex(ValueError, "Duplicate camera"):
                audit.check(folder)
