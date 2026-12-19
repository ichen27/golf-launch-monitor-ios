import csv
import hashlib
import itertools
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision import temporal_real as field


class RealTemporalTests(unittest.TestCase):
    def test_clock_keeps_gaps_and_rejects_resampling(self):
        probe = {
            "streams": [{"width": 1920, "height": 1080}],
            # Simulate compressed packets in decode order rather than display order.
            "packets": [{"pts_time": t} for t in ("1.0", "1.0125", "1.004167")],
        }
        times = [2, 2 + 1 / 240, 2 + 3 / 240]
        np.testing.assert_allclose(field.clock(probe, times), [0, 1 / 240, 3 / 240])
        for bad in (
            [0, 1 / 240, 2 / 240],
            [0, 1 / 240],
            [0, 0, 3 / 240],
            [0, 3 / 240, 1 / 240],
            [0, 1 / 240, float("nan")],
        ):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                field.clock(probe, bad)

    def test_crop_uses_working_position_and_rotates_only_portrait(self):
        for view, setup, width, target in (
            ("behind", (652, 215), 300, (96, 108)),
            ("trail", (569.5, 333), 384, (90, 114)),
        ):
            x, y, w = field.crop_box(view, setup)
            self.assertEqual((x % 2, y % 2, w), (0, 0, width))
            u = (2 * setup[0] + 1 - x) * 192 / w - 0.5
            v = (2 * setup[1] + 1 - y) * 192 / w - 0.5
            if view == "behind":
                u, v = 191 - v, u
            np.testing.assert_allclose((u, v), target, atol=0.7)
        for view, point in [
            ("lead", (640, 270)),
            ("trail", (2, 3)),
            ("behind", (960, 539)),
        ]:
            with self.assertRaises(ValueError):
                field.crop_box(view, point)

    def test_development_replay_writes_only_pixels_and_real_clock(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            path = root / "movie.mov"
            path.write_bytes(b"development movie")
            source = dict(
                dataset="test-input",
                version="v1",
                split="dev",
                event_id="clip",
                family_id="clip",
                day="2026-12-14",
                session_id="s",
                modality="phone",
                view="trail",
                asset_sha256=field.digest(path),
            )
            recipe = dict(
                path=str(path),
                family="clip",
                file="0123456789abcdef01234567.npz",
                view="trail",
                times=[0, 0.0042],
                setup=[540, 300],
            )
            for change in [
                dict(family="unknown"),
                dict(file="../oops.npz"),
                dict(view="behind"),
            ]:
                with self.assertRaises(ValueError):
                    field.lineage([source], [dict(recipe, **change)])
            with self.assertRaises(ValueError):
                field.lineage([dict(source, split="train")], [recipe])
            (root / "source.jsonl").write_text(json.dumps(source))
            (root / "recipe.json").write_text(json.dumps([recipe]))
            pixels = np.zeros((2, 192, 192, 3), dtype=np.uint8)
            times = np.array(recipe["times"])
            with patch.object(field, "decode", return_value=(pixels, times)):
                field.prepare(root)
            with np.load(root / "inputs" / recipe["file"]) as archive:
                self.assertEqual(set(archive.files), {"pixels", "times"})
                np.testing.assert_equal(archive["times"], times)
            result = json.loads((root / "crop-check.json").read_text())
            self.assertEqual((result["families"], result["hashed_assets"]), (1, 2))
            path.write_bytes(b"different file")
            with self.assertRaises(ValueError):
                field.lineage([source], [recipe])

    def test_reservation_cannot_be_mistaken_for_observed_attempts(self):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td) / "future"
            labels = [f"club {i}" for i in range(39)]
            plan = field.reserve(root, labels)
            self.assertEqual(plan["status"], "uncollected")
            self.assertEqual(plan["observed_at_reservation"], 0)
            self.assertEqual(
                plan["slots_sha256"],
                hashlib.sha256((root / "slots.csv").read_bytes()).hexdigest(),
            )
            with (root / "slots.csv").open(newline="") as f:
                rows = list(csv.DictReader(f))
            self.assertEqual(len({r["slot"] for r in rows}), 702)
            self.assertEqual(
                {(r["club"], r["scenario"], r["view"]) for r in rows},
                set(itertools.product(labels, field.SCENARIOS, field.VIEWS)),
            )
            for name in ("sessions.csv", "attempts.csv"):
                with (root / name).open(newline="") as f:
                    self.assertEqual(list(csv.DictReader(f)), [])
            with self.assertRaises(FileExistsError):
                field.reserve(root, labels)
