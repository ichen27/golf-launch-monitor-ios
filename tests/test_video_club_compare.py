"""Check portable comparison planning without requiring a video backend."""

import json
import unittest
from fractions import Fraction
from pathlib import Path
from tempfile import TemporaryDirectory

from vision.video_club_compare import events, frame_rate, plan, slow_window


class CompareTests(unittest.TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.index = self.root / "index.csv"
        self.views = self.root / "views.json"
        self.source = self.root / "source"
        nested = self.source / "nested"
        nested.mkdir(parents=True)
        self.mov = nested / "clip.mov"
        self.mov.touch()
        self.index.write_text(
            "id,source_file,source_start,source_end,frames,fps,top_key,impact_key,club,view\n"
            "first,clip.mov,10,69,60,29.97,24,36,iron,Front\n"
            "second,clip.mov,72,131,60,30000/1001,24,36,tee-shot,Rear\n"
        )
        view = {"crop_center": [200, 100], "side_px": 200, "top": 24, "impact": 36}
        self.views.write_text(json.dumps({"first": view, "second": view}))

    def jobs(self, *ids):
        return plan(self.index, self.views, self.source, list(ids))

    def test_preserves_exact_rate_and_order(self):
        other, first = self.jobs("second", "first")
        self.assertEqual(other["id"], "second")
        self.assertEqual(other["club"], "Tee shot")
        self.assertEqual(other["start"], 72)
        self.assertEqual(first["path"], self.mov.resolve())
        self.assertEqual(first["box"], (100, 0, 200))
        self.assertEqual(first["fps"], Fraction(30000, 1001))
        self.assertEqual(frame_rate("29.97002997002997"), first["fps"])
        self.assertEqual(frame_rate("30"), 30)

    def test_events_play_every_key_and_clamp_strike_replay(self):
        (job,) = self.jobs("first")
        schedule = list(events(job))
        self.assertEqual(
            [k for k, speed, held, _ in schedule if speed == 1 and not held],
            list(range(60)),
        )
        self.assertEqual(
            [(k, n) for k, speed, held, n in schedule if speed == 6 and not held],
            [(k, 6) for k in range(23, 48)],
        )
        self.assertIn((36, 6, True, 16), schedule)
        self.assertEqual(slow_window(dict(n=9, impact=6)), (0, 8))

    def test_missing_unsafe_and_duplicate_ids(self):
        for ids in [(), ("../bad",), ("first", "first"), ("absent",)]:
            with self.subTest(ids=ids), self.assertRaises(ValueError):
                self.jobs(*ids)

    def test_ambiguous_and_escaping_sources(self):
        duplicate = self.source / self.mov.name
        duplicate.touch()
        with self.assertRaisesRegex(ValueError, "Ambiguous"):
            self.jobs("first")
        duplicate.unlink()
        self.mov.unlink()
        self.mov.symlink_to(self.index)
        with self.assertRaisesRegex(ValueError, "nonlocal"):
            self.jobs("first")

    def test_invalid_key_range_or_clock(self):
        csv = self.index.read_text()
        for before, after in [
            (",69,", ",68,"),
            (",10,", ",-1,"),
            (",36,", ",35,"),
            ("29.97", "30"),
        ]:
            self.index.write_text(csv.replace(before, after))
            with self.subTest(before=before), self.assertRaises(ValueError):
                self.jobs("first", "second")
        self.index.write_text(csv + csv.splitlines(keepends=True)[1])
        with self.assertRaisesRegex(ValueError, "duplicated"):
            self.jobs("first")

    def test_fractional_crop_would_break_registration(self):
        self.views.write_text(
            self.views.read_text().replace("[200, 100]", "[200.25, 100]")
        )
        with self.assertRaisesRegex(ValueError, "integral"):
            self.jobs("first")
