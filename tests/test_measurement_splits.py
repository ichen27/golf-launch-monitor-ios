import hashlib
import json
import tempfile
import unittest
from hashlib import sha256
from itertools import islice
from pathlib import Path
from unittest.mock import patch

from vision.measurement_splits import check, paired_rows, read_rows


def numeric(i, split="train", **changes):
    return (
        dict(
            dataset="sim",
            version="v1",
            modality="numeric",
            event_id=f"e{i}",
            family_id=f"f{i}",
            split=split,
            seed=i,
        )
        | changes
    )


def phone(i, split="dev", **changes):
    return (
        dict(
            dataset="study",
            version="v1",
            modality="phone",
            event_id=f"p{i}",
            family_id=f"f{i}",
            split=split,
            day=f"2026-03-{i:02}",
            view="close",
            participant_id=f"player{i}",
            venue_id=f"place{i}",
            session_id=f"s{i}",
        )
        | changes
    )


class SplitTests(unittest.TestCase):
    def test_views_and_variants_are_one_event(self):
        clip = numeric(1, modality="rendered", view="trail", asset_sha256="f" * 64)
        rows = [
            numeric(1),
            clip,
            numeric(1, modality="rendered", view="lead"),
            numeric(1, variant="jitter"),
        ]
        result = check(rows)
        self.assertEqual(result["splits"], {"train": 4, "dev": 0, "test": 0})
        self.assertEqual(
            (result["events"], result["families"], result["hashed_assets"]), (1, 1, 1)
        )
        self.assertEqual(check([dict(reversed(list(r.items()))) for r in rows]), result)
        self.assertNotEqual(
            check(rows[::-1])["manifest_sha256"], result["manifest_sha256"]
        )

    def test_leaks_across_sources(self):
        for values, error in (
            ({"family_id": "f1"}, "family_id"),
            ({"seed": 1}, "seed"),
            ({"family_id": "f1", "event_id": "e1", "variant": "crop"}, "event_id"),
            ({"asset_sha256": "A" * 64}, "duplicate asset"),
        ):
            with self.subTest(values), self.assertRaisesRegex(ValueError, error):
                check(
                    [
                        numeric(1, asset_sha256="a" * 64),
                        numeric(2, "dev", dataset="other", version="v2", **values),
                    ]
                )

    def test_bad_rows(self):
        for row in (
            {},
            numeric(0, version=" "),
            numeric(0, seed=True),
            numeric(0, asset_sha256="x"),
            numeric(0, reference=3),
            numeric(0, split="tune"),
            numeric(0, modality="rendered"),
            phone(1, view="side"),
            phone(1, day="2026-02-29"),
            phone(1, day="20260301"),
            phone(1, seed=100),
        ):
            with self.subTest(row), self.assertRaises(ValueError):
                check([row])
        with self.assertRaisesRegex(ValueError, "duplicate event"):
            check([numeric(0), numeric(0)])
        with self.assertRaisesRegex(ValueError, "inconsistent family"):
            check([numeric(0), numeric(0, variant="paired", family_id="other")])

    def test_detector_sources_include_supplements(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            train = root / "train"
            train.mkdir()
            panel, extra = root / "field.npz", train / "extra.npz"
            panel.write_bytes(b"main")
            extra.write_bytes(b"supplement")
            rows = [
                numeric(
                    i,
                    modality="rendered",
                    view="behind",
                    asset_sha256=hashlib.sha256(p.read_bytes()).hexdigest(),
                )
                for i, p in enumerate((panel, extra))
            ]
            with patch("vision.curriculum.full_panel", return_value=[panel]):
                check(rows, detector_train=(train, root))
                with self.assertRaisesRegex(ValueError, "unlisted"):
                    check(rows[:1], detector_train=(train, root))
                extra.write_bytes(b"main")
                with self.assertRaisesRegex(ValueError, "duplicate"):
                    check(rows, detector_train=(train, root))
                extra.unlink()
                with self.assertRaisesRegex(ValueError, "missing"):
                    check(rows, detector_train=(train, root))

    def test_reserved_ranges(self):
        for start, split in [(8_000_000, "dev"), (10_000_000, "test")]:
            for seed in [start, start + 999_999]:
                check([numeric(seed, split)])
                with self.assertRaisesRegex(ValueError, "reserved"):
                    check([numeric(seed)])
            check([numeric(start - 1), numeric(start + 1_000_000)])

    def test_day_and_claimed_holdouts(self):
        with self.assertRaisesRegex(ValueError, "shared day"):
            check([phone(1), phone(2, "train", day="2026-03-01")])
        for field in ("participant", "venue", "session"):
            key = field + "_id"
            rows = [phone(1), phone(2, "train", **{key: phone(1)[key]})]
            check(rows)
            with self.assertRaisesRegex(ValueError, f"shared {key}"):
                check(rows, **{"holdout_" + field: True})
            if field != "session":
                with self.assertRaisesRegex(ValueError, f"shared {key}"):
                    check(rows + [phone(3, "test")])

    def test_field_metadata_applies_to_all_phone_rows(self):
        self.assertEqual(
            check([phone(1), phone(2, "test")])["phone_holdouts"],
            ["day", "participant_id", "venue_id"],
        )
        older = phone(1)
        del older["participant_id"]
        check([older])
        with self.assertRaisesRegex(ValueError, "missing participant_id"):
            check([older, phone(2, "test")])

    def test_project_development_roster(self):
        rows = list(
            paired_rows(
                [
                    {
                        "id": f"id{i}",
                        "family": f"f{i % 500}",
                        "seed": i,
                        "reference": [1],
                    }
                    for i in range(550)
                ]
            )
        )
        self.assertNotIn("reference", rows[0])
        result = check(rows)
        self.assertEqual(
            (result["splits"]["dev"], result["events"], result["families"]),
            (1650, 550, 500),
        )
        with self.assertRaises(ValueError):
            check(paired_rows([]))

    def test_require_hashes_covers_every_source(self):
        complete = numeric(1, asset_sha256="e" * 64)
        self.assertEqual(check([complete], require_hashes=True)["hashed_assets"], 1)
        with self.assertRaisesRegex(ValueError, "row 2 missing asset_sha256"):
            check([complete, phone(2)], require_hashes=True)
        with self.assertRaisesRegex(ValueError, "requires --paired-roster"):
            check(read_rows([], paired_assets=True))

    def test_hash_paired_files_by_roster_position(self):
        with tempfile.TemporaryDirectory() as folder:
            roster = Path(folder) / "roster.json"
            roster.write_text(
                json.dumps(
                    [{"id": f"id{i}", "family": f"f{i}", "seed": i} for i in range(550)]
                )
            )
            for name in ("000/Behind", "000/Trail", "000/Lead", "001/Behind"):
                asset = roster.parent / "data" / f"{name}.npz"
                asset.parent.mkdir(parents=True, exist_ok=True)
                asset.write_bytes(name.encode())
            stream = read_rows([], roster, paired_assets=True)
            rows = list(islice(stream, 4))
            self.assertEqual(check(rows, require_hashes=True)["hashed_assets"], 4)
            self.assertEqual(
                rows[-1]["asset_sha256"], sha256(b"001/Behind").hexdigest()
            )
            with self.assertRaisesRegex(FileNotFoundError, "001/Trail.npz"):
                next(stream)
            asset.write_bytes(b"000/Lead")
            with self.assertRaisesRegex(ValueError, "duplicate asset"):
                check(read_rows([], roster, paired_assets=True))

    def test_jsonl_sources_are_checked_together(self):
        with tempfile.TemporaryDirectory() as folder:
            a, b = Path(folder) / "a.jsonl", Path(folder) / "b.jsonl"
            a.write_text(json.dumps(numeric(1)))
            for text, error in [
                ("", "empty source"),
                ('{"id":1,"id":2}', "duplicate JSON field"),
                (json.dumps(numeric(2, "dev", family_id="f1")), "shared family_id"),
            ]:
                b.write_text(text)
                with self.assertRaisesRegex(ValueError, error):
                    check(read_rows([a, b]))


class MonitorIsolation(unittest.TestCase):
    def test_recorded_without_camera(self):
        source = dict(
            dataset="range",
            version="v1",
            event_id="a",
            family_id="a",
            modality="monitor",
            day="2025-06-24",
            split="train",
            session_id="1",
        )
        phone = dict(source, modality="phone", view="behind")
        self.assertEqual(check([source, phone], holdout_session=True)["events"], 1)
        for changes in (
            dict(day=""),
            dict(seed=4),
            dict(view="lead"),
            dict(split="test"),
        ):
            with self.assertRaises(ValueError):
                check([dict(source, **changes)])
        with self.assertRaisesRegex(ValueError, "shared day"):
            check([source, dict(phone, event_id="b", family_id="b", split="dev")])
