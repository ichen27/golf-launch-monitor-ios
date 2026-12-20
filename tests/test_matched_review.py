"""Exercise the review export using synthetic metadata and no private footage."""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from vision import matched_review as review


def sample(style="daylight"):
    ball = dict(
        u=345,
        v=802,
        diameter_px=12.3,
        luma=122,
        observations=30,
        coverage=25,
        path="private-source.mov",
    )
    return dict(
        style=style,
        reference="AB123456",
        marker_s=12.3,
        offset_px=0.5,
        phone=ball,
        render=dict(ball, u=345.5, diameter_px=None),
        extra="private-source.mov",
    )


class MatchedReviewTests(unittest.TestCase):
    def test_metrics_preserve_missing_values_and_restrict_metadata(self):
        case = review.scene("olive", sample("olive"))
        self.assertEqual(case["width"], 720)
        self.assertIsNone(case["render"]["diameter_px"])
        self.assertEqual(case["phone"]["coverage"], 25)
        self.assertNotIn("private-source", json.dumps(case))

    def test_rejects_unsafe_or_out_of_frame_inputs(self):
        for field, value in [
            ("style", "dusk"),
            ("reference", "</script>"),
            ("marker_s", float("nan")),
            ("u", 540),
            ("v", -1),
            ("luma", True),
            ("diameter_px", "15"),
            ("coverage", 31),
            ("observations", 0),
        ]:
            row = sample()
            target = row if field in row else row["phone"]
            target[field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                review.scene("daylight", row)

    def test_clip_validation_distinguishes_phone_and_model_clocks(self):
        info = dict(width=540, height=960, nb_frames="61", avg_frame_rate="30000/1001")
        review.check_clip(info, 540, *review.CLOCKS["Phone"])
        review.check_clip(
            dict(info, nb_frames="25", avg_frame_rate="240/1"),
            540,
            *review.CLOCKS["Fast"],
        )
        for change in [
            dict(width=720),
            dict(height=540),
            dict(nb_frames=60),
            dict(avg_frame_rate="240/1"),
            dict(side_data_list=[{"rotation": -90}]),
        ]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                review.check_clip(dict(info, **change), 540, *review.CLOCKS["Render"])

    def test_export_copies_only_review_media_to_new_directory(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            output = root / "site"
            files = {"Phone.mp4", "Render.mp4", "Fast.mp4", "Pair.mp4", "Impact.jpg"}
            for style in review.WIDTHS:
                source = root / style
                source.mkdir()
                (source / "metrics.json").write_text(json.dumps(sample(style)))
                for name in files | {"private-source.mov"}:
                    (source / name).write_text(style + name)
            with patch.object(review, "_strips") as strips:
                review.export(root, output)
                self.assertEqual(strips.call_count, 12)
                for style, width in review.WIDTHS.items():
                    target = output / style
                    self.assertEqual(
                        {p.name for p in target.iterdir()},
                        files | {"frames", "metrics.json"},
                    )
                    for name in review.CLOCKS:
                        strips.assert_any_call(target, name, width)
                    for name in files:
                        self.assertEqual((target / name).read_text(), style + name)
                    self.assertNotIn(
                        "private-source", (target / "metrics.json").read_text()
                    )
            page = (output / "index.html").read_text()
            self.assertNotIn("__MATCHED_CASES__", page)
            self.assertNotIn("private-source", page)
            self.assertIn("AB123456", page)
            self.assertIn('href="Study.zip"', page)
            with self.assertRaises(FileExistsError):
                review.export(root, output)
