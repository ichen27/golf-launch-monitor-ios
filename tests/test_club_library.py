import csv
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision.club_library import assess, clips, summarize


def swing():
    frames = np.full((48, 200, 200), 62, dtype=np.uint8)
    frames[:31, 171:182, 159:170] = 224
    # A backswing and a downswing, only the latter followed by departure.
    for index in (10, 30):
        for h in range(130):
            x = 145 - int(h * 0.45)
            frames[index, 176 - h, x - 1 : x + 2] = 240
    return frames


class MotionTests(unittest.TestCase):
    def test_line_must_coincide_with_departure(self):
        frames = swing()
        result = assess(frames, 31)
        self.assertTrue(result["shaft_early"])
        self.assertFalse(result["early"])
        self.assertTrue(result["timely"])
        self.assertTrue(result["stable"])
        self.assertEqual(result["frame"], 30)
        # A different scoring annotation cannot alter the visual prediction.
        later = assess(frames, 38)
        self.assertFalse(later["timely"])
        self.assertEqual(later["frame"], 30)
        self.assertEqual(later["slope"], result["slope"])

    def test_reject_unstable_backswing_occlusion(self):
        frames = swing()
        frames[10:14, 168:185, 155:174] = 10
        frames[11, 168:185, 155:174] = 40
        result = assess(frames, 31)
        self.assertTrue(result["initial_early"])
        self.assertFalse(result["early"])
        self.assertTrue(result["timely"])

    def test_occlusion_and_static_edges(self):
        frames = swing()
        frames[32:, 171:182, 159:170] = 224
        self.assertTrue(assess(frames, 31)["missing"])
        frames = swing()
        frames[10] = frames[9]
        frames[30] = frames[29]
        frames[:, :, 120:123] = 250
        self.assertTrue(assess(frames, 31)["missing"])

    def test_missing_counts_in_denominator(self):
        a = swing()
        b = a.copy()
        b.fill(0)
        results = [dict(source="video", club="iron", **assess(x, 31)) for x in (a, b)]
        summary = summarize(results)
        self.assertEqual(summary["club"]["iron"]["n"], 2)
        self.assertEqual(summary["source"]["video"]["timely"], 1)
        self.assertEqual(summary["all"]["missing"], 1)

    def test_checks_input(self):
        with self.assertRaises(ValueError):
            assess(swing()[:5], 3)
        with self.assertRaises(ValueError):
            assess(swing(), 47)


class LibraryTests(unittest.TestCase):
    def setUp(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.root = Path(d.name)
        self.index = dict(
            shot_id="C1",
            event_id="E1",
            golfer="group",
            starter_set="True",
            view="down_the_line",
            file="Wedge/C1.mp4",
            club="wedge",
            reference_carry_yd="142",
        )
        self.mark = dict(
            shot_id="C1",
            event_id="E1",
            source="group",
            starter_set="True",
            view="down_the_line",
            portrait_width=540,
            portrait_height=960,
            ball_x_px=410,
            ball_y_px=830,
            group_id="A",
            clip_impact_frame=45,
            clip_frames=60,
        )

    def read(self, repeat=False):
        for filename, item in [("Clips.csv", self.index), ("starter.csv", self.mark)]:
            with (self.root / filename).open(
                "w", encoding="utf-8-sig", newline=""
            ) as f:
                w = csv.DictWriter(f, fieldnames=list(item))
                w.writeheader()
                w.writerow(item)
                if repeat:
                    w.writerow(
                        dict(item, shot_id="C2", file="C2.mp4")
                        if filename == "Clips.csv"
                        else dict(item, shot_id="C2")
                    )
        return clips(self.root, self.root / "starter.csv")

    def test_context_cannot_change_inputs(self):
        before = self.read()
        self.index["reference_carry_yd"] = "unavailable"
        self.assertEqual(self.read(), before)
        self.assertEqual(before[0].source, "A")

    def test_alternate_angles_and_unsafe_paths(self):
        with self.assertRaisesRegex(ValueError, "event"):
            self.read(repeat=True)
        self.index["file"] = "../C1.mp4"
        with self.assertRaisesRegex(ValueError, "path"):
            self.read()

    def test_invalid_annotation(self):
        self.mark["ball_y_px"] = "nan"
        with self.assertRaisesRegex(ValueError, "geometry"):
            self.read()
