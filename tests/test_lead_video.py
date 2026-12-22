"""Verify that transport keeps detector intensities and training provenance."""

import json
import shutil
import subprocess
import tarfile
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision import lead_video as video
from vision import omni_eval


class ArchiveTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.batch = self.root / "Bay-000000"
        self.batch.mkdir()
        self.movie = self.batch / "sample.npz"
        self.marker = self.batch / "complete.json"
        self.archive = self.root / "Bay-000000.tar"

    def write_marker(self, **options):
        meta = dict(
            schema=video.SCHEMA,
            renderer="PathTracing",
            clock_hz=240,
            probe=False,
            scene=dict(
                release=omni_eval.RELEASE,
                rig=omni_eval.RIG_ID,
                components=omni_eval.PINNED,
            ),
            expansion_sha256=omni_eval.SWEEP_PLAN,
            face_sha256=omni_eval.LEAD_FACE_HASH,
            clips=[
                dict(
                    file=self.movie.name,
                    sha256=video.digest(self.movie),
                    ticks=video.TICKS,
                    venue="Bay",
                    seed=omni_eval.VENUES.index("Bay"),
                    view="lead",
                )
            ],
        )
        self.marker.write_text(json.dumps({**meta, **options}))
        (self.batch / "manifest.json").write_bytes(self.marker.read_bytes())

    def test_no_packaging_without_exact_scene_plan_and_seed_range(self):
        self.movie.write_bytes(b"unmarked")
        for option in (
            dict(scene=None),
            dict(scene={"release": omni_eval.RELEASE}),
            dict(expansion_sha256="unreviewed"),
            dict(
                expansion_sha256=next(
                    k for k, offset in omni_eval.BAG_OFFSETS.items() if offset
                )
            ),
            dict(face_sha256="older"),
        ):
            self.write_marker(**option)
            with self.subTest(option=option), self.assertRaises(ValueError):
                video.package(self.batch, self.root, 13)
        self.write_marker()
        (self.batch / "manifest.json").write_text("{}")
        with self.assertRaises(ValueError):
            video.package(self.batch, self.root, 13)
        self.assertFalse(self.archive.exists())

    def test_refuse_probes_damaged_data_and_wrong_clock(self):
        self.movie.write_bytes(b"unmarked")
        for option in (dict(probe=True), dict(clock_hz=60)):
            self.write_marker(**option)
            with self.assertRaisesRegex(ValueError, "Only complete"):
                video.package(self.batch, self.root, 13)
        self.write_marker()
        self.movie.write_bytes(b"damaged")
        with self.assertRaisesRegex(ValueError, "Bad input digest"):
            video.package(self.batch, self.root, 13)
        self.assertFalse(self.archive.exists())

    def test_reject_unexpected_luma_shape(self):
        np.savez(self.movie, frames=np.zeros((37, 540, 480), np.uint8))
        with self.assertRaisesRegex(ValueError, "Unexpected analysis"):
            video.luma(self.movie)

    @unittest.skipUnless(shutil.which("ffmpeg"), "requires FFmpeg")
    def test_lossless_round_trip_including_full_range_codes(self):
        encoders = subprocess.check_output(["ffmpeg", "-hide_banner", "-encoders"])
        if b"libx264 " not in encoders:
            self.skipTest("requires FFmpeg with libx264")
        frames = np.zeros(video.SHAPE, np.uint8)
        frames[:, :, 480:] = 255
        frames[:, :32, :256] = np.arange(256, dtype=np.uint8)
        frames[:, 32:64, :] = np.arange(37, dtype=np.uint8)[:, None, None]
        np.savez(self.movie, frames=frames)
        self.write_marker()
        video.package(self.batch, self.root, 0)
        with tarfile.open(self.archive) as archive:
            output = self.root / "read"
            archive.extractall(output, filter="data")
        batch = output / self.batch.name
        self.assertEqual(self.marker.read_bytes(), (batch / "source.json").read_bytes())
        manifest = json.loads((batch / "manifest.json").read_bytes())
        clip = manifest["clips"][0]
        self.assertEqual(clip["source_sha256"], video.digest(self.movie))
        self.assertEqual(clip["sha256"], video.digest(batch / clip["file"]))
        np.testing.assert_array_equal(video.luma(batch / clip["file"]), frames)
        with self.assertRaises(FileExistsError):
            video.package(self.batch, self.root, 0)
