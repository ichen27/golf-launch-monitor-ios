import gzip
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision import omni_eval as edition
from vision.omni_eval_audit import audit_capture
from vision.omni_eval_check import RASTERS
from vision.omni_eval_render import coverage
from vision.omni_stage import camera_transform


class Edition(unittest.TestCase):
    def test_families(self):
        rows = edition.roster()
        self.assertEqual(len(rows), 48)
        self.assertEqual(rows, edition.roster())
        for field in ("id", "seed"):
            self.assertEqual(len({row[field] for row in rows}), 48)
        self.assertEqual(
            {r["club"] for r in rows if not r["control"]}, set(edition.CLUBS)
        )
        self.assertEqual(sum(r["control"] for r in rows), 8)
        test = [r for r in rows if r["split"] == "test"]
        self.assertEqual((len(test), sum(r["control"] for r in test)), (8, 1))
        self.assertEqual((edition.SETUP, len(edition.TICKS)), (300, 277))
        self.assertEqual(edition.TICKS[240], 0)

    def test_projection_agrees_with_usd_and_guidance_zone(self):
        point = np.array(edition.REST)
        heights = []
        for row in edition.roster():
            cams = edition.cameras(row["seed"])
            heights.append(cams["behind"]["eye"][2])
            for name, cam in cams.items():
                self.assertEqual((cam["width"], cam["height"]), RASTERS[name])
                pix, ok = edition.project(cam, point)
                self.assertTrue(ok)
                if name == "behind":
                    self.assertTrue((np.abs(pix - [631.5, 1303.5]) < 80).all())
                x, y, z, _ = np.r_[point * [1, -1, 1], 1] @ np.linalg.inv(
                    camera_transform(cam)
                )
                self.assertLess(z, 0)
                expected = (np.array(RASTERS[name]) - 1) / 2 + cam["focal"] * np.array(
                    [-x, y]
                ) / z
                np.testing.assert_allclose(pix, expected)
                _, ok = edition.project(cam, np.array(cam["eye"]) - cam["matrix"][2])
                self.assertFalse(ok)
        self.assertGreater(max(heights) - min(heights), 0.85)

    def test_sidecar_and_retry(self):
        row = edition.roster()[0]
        poses = dict(frames=[dict(points=dict(ball=edition.REST))])
        with patch.object(
            edition,
            "motion",
            side_effect=[ValueError("Grip outside bounded arm reach"), ({}, poses)],
        ) as m:
            packet, key, public = edition.build(row, Path("."))
        self.assertEqual(m.call_args.args[1], row["seed"] + 1000)
        self.assertEqual(key["rejectedMotion"][0]["seed"], row["seed"])
        self.assertEqual(key["impact_index"], 540)
        self.assertEqual(packet["camera"], key["cameras"]["behind"])
        self.assertFalse(
            {"seed", "control", "split", "impact_index", "setup_ball"} & public.keys()
        )
        for cam in public["cameras"].values():
            self.assertNotIn("eye", cam)
        with patch.object(edition, "motion", side_effect=ValueError("unexpected")):
            with self.assertRaisesRegex(ValueError, "unexpected"):
                edition.build(row, Path("."))
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "reference.json.gz"
            edition.write(path, key)
            self.assertEqual(json.loads(gzip.decompress(path.read_bytes())), key)
            with self.assertRaises(FileExistsError):
                edition.write(path, key)

    def test_visible_pixels_exclude_spare_balls(self):
        packet = dict(
            info=dict(
                idToLabels={
                    "9": {"class": "ball"},
                    "2": {"class": "head"},
                    "4": {"class": "spare"},
                }
            ),
            data=np.array([[4, 4, 2], [9, 9, 2]]),
        )
        self.assertEqual(
            coverage(packet), dict(ball=2, head=2, body=0, shaft=0, ball_xy=[0.5, 1.0])
        )

    def test_receipt_verifies_time_visibility_and_mount(self):
        views = {
            v: dict(
                names=["ball"],
                setup_xy=[1, 1],
                xy=[[[1, 1]]] * 277,
                in_frame=[[True]] * 277,
            )
            for v in RASTERS
        }
        key = dict(
            id="x",
            impact_index=540,
            setup_frames=300,
            projections=views,
            frames=[dict(tick=t) for t in edition.TICKS],
        )
        frames = []
        for i in range(577):
            n = int(i >= 300)
            frames.append(
                dict(
                    frame=i,
                    **{
                        v: dict(
                            sample=str(i),
                            ball=16,
                            ball_xy=[1, 1],
                            body=n,
                            shaft=n,
                            head=n,
                        )
                        for v in views
                    },
                )
            )
        receipt = dict(
            id="x",
            frames=frames,
            renderer="PathTracing",
            probe=False,
            fps=240,
            packet_sha256="digest",
        )
        frames[550]["behind"]["ball"] = 0
        stats = audit_capture(key, receipt, "digest")
        self.assertEqual(stats["behind"]["visible_100ms"], 23)
        self.assertEqual(stats["behind"]["in_frame_100ms"], 24)
        for broken in (
            dict(probe=True),
            dict(fps=30),
            dict(frames=frames[:-1]),
            dict(packet_sha256="other"),
        ):
            with self.assertRaises(ValueError):
                audit_capture(key, receipt | broken, "digest")
        frames[0]["trail"]["ball_xy"] = [999, 999]
        with self.assertRaisesRegex(ValueError, "calibration"):
            audit_capture(key, receipt, "digest")
