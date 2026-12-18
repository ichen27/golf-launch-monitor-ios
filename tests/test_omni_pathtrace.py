"""Exercise RTX plan selection before paying for GPU work."""

import json
import unittest
from dataclasses import asdict
from pathlib import Path

import numpy as np

from vision.omni_contact import _sole
from vision.omni_lens import matched_profile, native_capture
from vision.omni_pathtrace import frames


class ReviewTests(unittest.TestCase):
    def setUp(self):
        self.plan = dict(
            interaction={"training_ok": True},
            camera={"eye": [1, 2, 3]},
            samples=8,
            frames=[
                [{"seconds": (i - 6 + (s - 3.5) / 100) / 240} for s in range(8)]
                for i in range(16)
            ],
        )

    def test_burst_keeps_cadence_and_sample_order(self):
        plan, samples = frames(self.plan, "burst")
        self.assertIs(plan, self.plan)
        self.assertEqual([i for i, _ in samples], np.repeat(np.arange(16), 8).tolist())
        self.assertTrue(np.all(np.diff([s["seconds"] for _, s in samples]) > 0))
        self.assertEqual([i for i, _ in frames(plan, "look")[1]], [4, 6, 7, 12, 15])
        self.assertEqual(frames(plan, "probe")[1], [(6, plan["frames"][6][4])])
        self.plan["frames"][3].pop()
        with self.assertRaises(ValueError):
            frames(self.plan, "burst")

    def test_motion_cannot_change_impact_camera_or_accept_mistimed_input(self):
        motion = dict(
            ticks=[424, 432, 433],
            poses=[{"seconds": s / 240} for s in (-8, 0, 1)],
            camera={"eye": [4, 5, 6]},
        )
        view, sequence = frames(self.plan, "motion", motion)
        self.assertEqual(self.plan["camera"]["eye"], [1, 2, 3])
        self.assertEqual(view["camera"], motion["camera"])
        self.assertEqual(sequence[1][1]["seconds"], 0)
        motion["ticks"][1] = 428
        with self.assertRaisesRegex(ValueError, "Pose times"):
            frames(self.plan, "motion", motion)
        self.plan["interaction"]["training_ok"] = False
        for mode in ("probe", "look", "motion", "burst"):
            with self.assertRaisesRegex(ValueError, "screened"):
                frames(self.plan, mode)

    def test_native_capture_preserves_ray_geometry_and_timing(self):
        phone = matched_profile(samples=8)
        plan = dict(
            self.plan,
            scene={"camera": {"focal": phone.focal_px}},
            phone=asdict(phone),
            camera=dict(
                width=960, height=540, focal=phone.focal_px, matrix=np.eye(3).tolist()
            ),
        )
        full = native_capture(plan)
        self.assertEqual(
            (full["camera"]["width"], full["camera"]["height"]), (1920, 1080)
        )
        self.assertEqual(full["camera"]["focal"] / 1920, plan["camera"]["focal"] / 960)
        self.assertEqual(full["phone"]["focal_px"], full["camera"]["focal"])
        self.assertEqual(full["phone"]["exposure_s"], plan["phone"]["exposure_s"])
        self.assertEqual(full["frames"], plan["frames"])
        self.assertEqual(plan["camera"]["width"], 960)
        self.assertEqual(full["camera"]["matrix"], plan["camera"]["matrix"])
        with self.assertRaises(ValueError):
            native_capture(full)
        plan["phone"]["k1"] = -0.05
        with self.assertRaises(ValueError):
            native_capture(plan)

    def test_new_sole_keeps_face_coordinates(self):
        for name, loft in (("7i", 30), ("SW", 56), ("LW", 60)):
            old, new = (_sole(name, None, s) for s in (False, True))
            np.testing.assert_array_equal(new[old[:, 0] == 0], old[old[:, 0] == 0])
            up = np.array([np.sin(np.deg2rad(loft)), 0, np.cos(np.deg2rad(loft))])
            self.assertGreater((new @ up).min(), (old @ up).min() + 0.005)

    def test_published_audit_separates_replacement_tees(self):
        root = Path(__file__).resolve().parents[1] / "examples/omniverse"
        audit = json.loads((root / "rtx/lie-audit.json").read_text())
        before = json.loads((root / "fidelity/ground-audit.json").read_text())
        self.assertEqual(len(audit["rows"]), 252)
        original = sum(r["profile_ok"] for r in audit["rows"])
        self.assertEqual(original, 166)
        for row, prior in zip(audit["rows"], before["rows"], strict=True):
            self.assertEqual(row["before_ok"], prior["ground_ok"])
            self.assertEqual(row["club"], prior["club"])
            if row["recess_mm"]:
                self.assertEqual(row["ground"], "mat")
                self.assertFalse(row["profile_ok"])
                self.assertTrue(row["ground_ok"])
                self.assertEqual(row["variant"], "recessed-tee")

    def test_capture_hashes_and_still_correspondence(self):
        import hashlib
        import zipfile

        from vision.omni_render import plan_hash

        folder = Path(__file__).resolve().parents[1] / "examples/omniverse/rtx"
        runs = json.loads((folder / "captures.json").read_text())["runs"]
        self.assertEqual(len(runs), 10)
        with (
            zipfile.ZipFile(folder / "inputs.zip") as inputs,
            zipfile.ZipFile(folder / "stills.zip") as stills,
        ):
            self.assertEqual(len(stills.namelist()), 8)
            for name, run in runs.items():
                plan = json.loads(inputs.read(str(run["row"]) + ".json"))
                if name == "native":
                    plan = native_capture(plan)
                motion = (
                    json.loads(inputs.read("swing.json")) if name == "swing" else None
                )
                self.assertEqual(run["planHash"], plan_hash(plan))
                self.assertEqual(
                    run["motionHash"], plan_hash(motion) if motion else None
                )
                self.assertEqual(run["renderer"], "PathTracing")
                poses = frames(plan, run["mode"], motion)[1]
                self.assertEqual(len(poses), len(run["captures"]))
                by_digest = {}
                for (tick, pose), capture in zip(poses, run["captures"], strict=True):
                    self.assertEqual(tick, capture["frame"])
                    self.assertEqual(capture["seconds"], pose["seconds"])
                    key = f"sharp-{tick:03d}-{capture['slot']:02d}.png"
                    digest = run["sha256"][key]
                    state = {k: v for k, v in pose.items() if k != "seconds"}
                    self.assertEqual(by_digest.setdefault(digest, state), state)
                self.assertEqual(run["uniqueFrames"], len(by_digest))
                if "still" in run:
                    item = run["still"]
                    self.assertEqual(
                        hashlib.sha256(stills.read(item["file"])).hexdigest(),
                        run["sha256"][item["source"]],
                    )
        for prefix, width in (("phone", 960), ("native", 1920)):
            info = json.loads((folder / (prefix + "-quality.json")).read_text())
            self.assertEqual(info["stream"]["width"], width)
            self.assertEqual(info["stream"]["avg_frame_rate"], "240/1")
            self.assertEqual(info["repeated_adjacent_frames"], 0)
            self.assertEqual(
                info["sha256"],
                hashlib.sha256(
                    (folder / (prefix + "-240fps.mp4")).read_bytes()
                ).hexdigest(),
            )
