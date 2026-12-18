"""Geometry and clock checks for the two-view analysis movie."""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np
from PIL import Image

from vision.swing_orbit import measures
from vision.swing_review import (
    FRAME,
    HEADER,
    SIZE,
    display,
    font,
    graphics,
    plane,
    playback,
    render,
)
from vision.swing_stage import project
from vision.video_swing_rig import _positions


def sample():
    world = np.tile(np.eye(3), (10, 21, 1, 1))
    joint = _positions(np.tile([0, 0.94, 0], (10, 1)), world)
    shaft = np.tile([0, np.sqrt(0.75), -0.5], (10, 1))
    head = np.column_stack(
        (np.linspace(-1.25, 1.25, 10), np.full(10, 0.26), np.full(10, 0.7))
    )
    grip = head + shaft * 0.83
    club = np.stack([grip + shaft * 0.1, grip, head + 0.01 * shaft, head], axis=1)
    views = dict(
        front=dict(eye=[0, 1, 8], aim=[0, 1, 0], span=3.6),
        line=dict(eye=[-8, 1, 0], aim=[0, 1, 0], span=3.6),
        angle=dict(eye=[-6.0, 2.0, 5.0], aim=[0, 1, 0], span=3.6),
    )
    return dict(
        capture=dict(keys=list(range(10)), views=views),
        events=list(range(10)),
        fps=30,
        joint=joint,
        club=club,
        guide=measures(joint, shaft, head, 0, 6),
    )


class Playback(unittest.TestCase):
    def test_holds_keep_each_dense_impact_sample_in_order(self):
        events = [0, 8, 20, 31, 39, 46, 53, 60, 79, 120]
        keys = sorted(set([*range(0, 121, 4), *range(31, 78), *events]))
        plan = playback(keys, events, 240)
        self.assertEqual(keys, [k for k, _ in plan])
        self.assertEqual([k for k, n in plan if n > 2], [0, 31, 53, 120])
        self.assertEqual([n for k, n in plan if 45 <= k < 53], [2] * 8)
        with self.assertRaisesRegex(ValueError, "impact"):
            playback([k for k in keys if k != 54], events, 240)
        with self.assertRaisesRegex(ValueError, "ten positions"):
            playback([k for k in keys if k != 79], events, 240)

    def test_units_and_signs(self):
        self.assertEqual(display("plane_cm", -0.001), "0.0 cm")
        self.assertEqual(display("plane_cm", 1.27), "+1.3 cm")
        self.assertEqual(display("shift_cm", -1.27), "−1.3 cm")
        self.assertEqual(display("shoulders_deg", 90), "+90.0°")
        self.assertEqual(display("lead_deg", 5.8), "5.8°")


class CalibratedViews(unittest.TestCase):
    def test_physical_reference_is_on_plane_and_ends_on_ground(self):
        d = sample()
        g = d["guide"]
        base, top = plane(g)
        self.assertAlmostEqual(base[1], 0)
        for point in (base, top, top + [0.6, 0, 0]):
            self.assertAlmostEqual(np.dot(point - g["origin"], g["normal"]), 0)
        a, b = project([base, top], d["capture"]["views"]["line"], SIZE)
        self.assertAlmostEqual(np.degrees(np.arctan2(a[1] - b[1], a[0] - b[0])), 60)

    def test_renderer_without_system_fonts(self):
        from PIL import ImageFont

        original = ImageFont.truetype

        def no_files(path, *args, **kwargs):
            if isinstance(path, str):
                raise OSError("No system fonts")
            return original(path, *args, **kwargs)

        with (
            patch("vision.swing_review.Path.exists", return_value=False),
            patch("vision.swing_review.ImageFont.truetype", side_effect=no_files),
        ):
            self.assertGreater(font(37).getlength("Plane"), 40)

    def test_head_tracker_and_trail_never_expose_future_motion(self):
        d = sample()
        pixels = np.asarray(graphics(d, "front", 3))
        path = project(d["club"][:, 3], d["capture"]["views"]["front"], SIZE)

        def pixel(k):
            x, y = np.rint(path[k]).astype(int)
            return pixels[y, x]

        self.assertGreater(pixel(3)[1], 205)
        self.assertGreater(pixel(1)[3], 150)
        self.assertEqual(pixel(8)[3], 0)
        # Later samples do not affect the transparent annotation layer.
        d["club"][4:, 3, 0] += 1
        np.testing.assert_array_equal(pixels, np.asarray(graphics(d, "front", 3)))

    def test_still_uses_actual_key_per_view_and_preserves_source(self):
        with (
            tempfile.TemporaryDirectory() as folder,
            patch("vision.swing_review.read", return_value=sample()),
        ):
            root = Path(folder)
            for mode, value in (("angle", 23), ("line", 61)):
                (root / mode).mkdir()
                Image.new("RGB", (SIZE, SIZE), (value, 0, 0)).save(
                    root / mode / "0003.png"
                )
            out = root / "still.png"
            render(root, root, out, ("angle", "line"), 3)
            with Image.open(out) as composite:
                self.assertEqual(composite.size, FRAME)
                self.assertEqual(
                    composite.getpixel((SIZE - 25, HEADER + 20)), (23, 0, 0)
                )
                self.assertEqual(
                    composite.getpixel((2 * SIZE - 25, HEADER + 20)), (61, 0, 0)
                )
            with Image.open(root / "angle/0003.png") as original:
                self.assertEqual(original.getpixel((400, 400)), (23, 0, 0))
            with self.assertRaisesRegex(ValueError, "distinct"):
                render(root, root, out, ("angle", "angle"), 3)

            with self.assertRaisesRegex(ValueError, "source frame"):
                render(root, root, root / "line/0003.png", ("angle", "line"), 3)
            report = {"fps": 30, "views": sample()["capture"]["views"]}
            report["views"]["line"]["span"] = 4.1
            (root / "complete.json").write_text(json.dumps(report))
            with self.assertRaisesRegex(ValueError, "mismatch"):
                render(root, root, out, ("angle", "line"), 3)
