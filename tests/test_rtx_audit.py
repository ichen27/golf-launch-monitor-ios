"""Fabricated inventories and packed bytes. These checks never require shot labels."""

import hashlib
import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from vision import rtx_audit as audit
from vision.temporal_stream import checksum, read, write


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()


def row(seed, view, split):
    return dict(
        dataset="continuous",
        version="refit",
        modality="rendered",
        family_id=f"family{seed}",
        event_id=f"event{seed}",
        split=split,
        view=view,
        seed=seed,
        asset_sha256=digest(f"{seed}/{view}"),
    )


class AuditTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = self.root = Path(tmp.name)
        protocol = self.protocol = root / "protocol"
        previous = root / "old"
        write(protocol / "sources.json", dict(previous=str(previous), phone="pilot"))
        self.counts = {"train": 15, "dev": 2, "test": 3}
        replacements = patch.multiple(audit, COUNTS=self.counts, CLUBS=1)
        replacements.start()
        self.addCleanup(replacements.stop)
        self.rows = []
        seed = 0
        for split, count in self.counts.items():
            entries = []
            for _ in range(count):
                seed += 1
                for view in audit.VIEWS:
                    r = row(seed, view, split)
                    entries.append([r["event_id"], view, r["asset_sha256"]])
                    if split == "test":
                        del r["asset_sha256"]
                    self.rows.append(r)
            path = root / "video" / split / "club00.mp4"
            path.parent.mkdir(parents=True)
            path.write_bytes(split.encode())
            write(
                path.with_suffix(".json"), dict(sha256=checksum(path), entries=entries)
            )
        self.previous = [r for r in self.rows if r["split"] != "test"]
        self.previous.append(row(300, "lead", "test"))
        write(previous / "protocol/assets.json", self.previous)
        write(protocol / "inventory.json", self.rows)
        self.supplement = [row(401, v, "train") for v in audit.VIEWS]
        write(protocol / "supplement.json", self.supplement)
        self.extra = root / "extra.jsonl"
        other = row(402, "behind", "train")
        self.extra.write_text(json.dumps(other) + "\n")
        self.exposed = [self.extra]
        old = self.previous + [other]
        write(
            protocol / "design.json",
            dict(
                main=audit.check(
                    self.rows, three_views=True, check_holdout=True, exposed=old
                ),
                combined=audit.check(self.rows + self.supplement, exposed=old),
            ),
        )

    def run_audit(self, full=False):
        return audit.audit(self.root, full=full, exposed=self.exposed)

    def test_fit_then_full_without_keys(self):
        test = self.root / "video/test"
        test.rename(self.root / "sealed")
        fit = self.run_audit()
        self.assertEqual(fit["main"]["hashed_assets"], 51)
        self.assertEqual(fit["combined"]["hashed_assets"], 54)
        self.assertFalse((self.protocol / "assets.json").exists())
        (self.root / "sealed").rename(test)
        full = self.run_audit(full=True)
        self.assertEqual(full["main"]["test_fraction"], 0.15)
        self.assertEqual(full["main"]["hashed_assets"], 60)
        self.assertEqual(full["main"]["exposed_rows"], 53)
        self.assertEqual(full["combined"]["hashed_assets"], 63)
        self.assertEqual(read(self.protocol / "verified-full.json"), full)
        self.assertTrue(
            all("asset_sha256" in r for r in read(self.protocol / "assets.json"))
        )
        self.assertEqual(read(self.protocol / "inventory.json"), self.rows)

    def test_video_bytes_and_extra_files(self):
        folder = self.root / "video/dev"
        extra = folder / "club01.json"
        write(extra, {})
        with self.assertRaisesRegex(ValueError, "roster"):
            self.run_audit()
        extra.unlink()
        (folder / "club00.mp4").write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "Video changed"):
            self.run_audit()

    def test_receipt_changes_after_fit(self):
        self.run_audit()
        path = self.root / "video/train/club00.json"
        path.write_bytes(path.read_bytes() + b" ")
        with self.assertRaisesRegex(ValueError, "changed after verification"):
            self.run_audit(full=True)

    def test_wrong_split_duplicate_camera_or_changed_rgb(self):
        path = self.root / "video/dev/club00.json"
        for fault in ("wrong split", "duplicate", "order", "rgb"):
            info = read(path)
            original = path.read_bytes()
            entries = info["entries"]
            if fault == "wrong split":
                for e in entries[:3]:
                    e[0] = self.rows[0]["event_id"]
            elif fault == "duplicate":
                entries[:3] = entries[3:6]
            elif fault == "order":
                entries[0], entries[1] = entries[1], entries[0]
            else:
                entries[0][2] = digest("tampered")
            path.write_text(json.dumps(info))
            with self.subTest(fault=fault), self.assertRaises(ValueError):
                self.run_audit()
            path.write_bytes(original)

    def test_exposed_and_supplement_hashes(self):
        path = self.root / "video/test/club00.json"
        for row in (
            self.previous[-1],
            json.loads(self.extra.read_text()),
            self.supplement[0],
        ):
            info = read(path)
            info["entries"][0][2] = row["asset_sha256"]
            path.write_text(json.dumps(info))
            with self.assertRaisesRegex(ValueError, "asset_sha256"):
                self.run_audit(full=True)
            self.assertFalse((self.protocol / "verified-full.json").exists())

    def test_require_variant_for_prior_camera_but_not_numeric(self):
        item = row(402, "behind", "train")
        missing = {k: v for k, v in item.items() if k != "asset_sha256"}
        history = [missing, {"modality": "numeric"}]
        with self.assertRaisesRegex(ValueError, "Incomplete camera"):
            audit.camera_history(history, [])
        variants = [dict(item, variant="strike"), dict(item, variant="control")]
        self.assertEqual(audit.camera_history(history, variants), variants)

    def test_missing_exposure_history(self):
        with self.assertRaisesRegex(ValueError, "exposure history"):
            audit.audit(self.root, full=True)
