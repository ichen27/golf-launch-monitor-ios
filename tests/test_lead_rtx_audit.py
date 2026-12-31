"""Synthetic fixtures exercise receipt, clock, model split and geometry checks."""

import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision import lead_rtx, lead_rtx_audit, lead_temporal, omni_eval
from vision.flight_optics import REST, project
from vision.flight_study import digest


def capture(root, variant, seed, practice):
    t = np.array(lead_rtx.TICKS)
    xyz = REST + np.array([1.0, 0, 0]) * np.maximum(t[:, None], 0) * 0.125
    head = (
        REST
        + np.array([1.0, 0, 0]) * t[:, None] * 0.1
        - [0.02, 0.21 if practice else 0, 0]
    )
    if practice:
        xyz[:] = REST
    camera = lead_rtx.camera(np.random.default_rng(seed), 0)
    name = f"clip{seed}.npz"
    np.savez(
        root / name,
        frames=np.broadcast_to(np.arange(960, dtype=np.uint8) + seed, (37, 540, 960)),
    )
    return dict(
        camera=camera,
        venue="Fairway",
        light="bright",
        ball_color="yellow",
        id=f"s06_{variant}",
        seed=seed,
        view="lead",
        split=lead_rtx.SPLITS[variant],
        impact_tick=0,
        tee_m=0,
        club="7i",
        file=name,
        sha256=digest(root / name),
        ticks=t.tolist(),
        stationary=practice,
        readout_s=0,
        exposure_s=0.0005,
        shutter_samples=3,
        launch=None
        if practice
        else dict(
            speed_mps=30,
            speed_mph=30 / 0.44704,
            direction_deg=0,
            elevation_deg=0,
        ),
        delivery=dict(club_speed_mps=24),
        club_m=head.tolist(),
        centers_m=xyz.tolist(),
        club_px=project(camera, head)[:, :2].tolist(),
        ball_px=project(camera, xyz).tolist(),
        ball_row_ticks=t.tolist(),
        club_row_ticks=t.tolist(),
    )


class AuditTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.clips = [capture(self.root, i, 4 * i, i == 2) for i in range(4)]

    def run_audit(self, verify=False, *, home=False):
        manifest = dict(
            schema=lead_rtx.SCHEMA,
            scene=dict(
                release=omni_eval.RELEASE,
                rig=omni_eval.RIG_ID,
                components=omni_eval.PINNED,
            ),
            renderer="PathTracing",
            probe=False,
            clock_hz=240,
            face_sha256=lead_rtx.FACE_HASH,
            expansion_sha256=lead_temporal.BAG,
            clips=self.clips,
        )
        for file in ("manifest.json", "complete.json"):
            (self.root / file).write_text(json.dumps(manifest))
        return lead_rtx_audit.audit(self.root, verify, home=home)

    def test_fit_rechecks_source_bytes_even_with_a_warm_feature_cache(self):
        self.run_audit()
        clips, _, audit = lead_temporal.training_inventory(self.root)
        self.assertEqual(audit["plans"], [lead_temporal.BAG])
        clips[0][1].write_bytes(b"replaced")
        with self.assertRaises(ValueError):
            lead_temporal.training_inventory(self.root)

    def test_home_requires_separate_inventory(self):
        for clip in self.clips:
            clip.update(
                venue="Home",
                seed=clip["seed"] + lead_rtx.VENUES.index("Home"),
                first_contact_tick=None if clip["stationary"] else 30,
            )
        with self.assertRaisesRegex(ValueError, "empty manifest"):
            self.run_audit()
        report = self.run_audit(home=True)
        self.assertEqual(report["scope"], "home_diagnostic")
        self.assertEqual(report["all"]["counts"]["venue"], {"Home": 4})

    def test_reject_wrong_package_seed_or_shutter_schedule(self):
        self.clips[0]["seed"] = 40000
        with self.assertRaisesRegex(ValueError, "package's range"):
            self.run_audit()
        self.clips[0]["seed"] = 0
        self.clips[0]["readout_s"] = 0.0035
        with self.assertRaisesRegex(ValueError, "rendering conditions"):
            self.run_audit()

    def test_count_partial_panels_and_actual_clips_only(self):
        report = self.run_audit(True)
        self.assertEqual(report["all"]["clips"], 4)
        self.assertEqual(report["all"]["strikes"], 3)
        self.assertEqual(report["all"]["counts"]["tee_mm"], {"0": 4})
        self.assertEqual(report["by_split"]["dev"]["practice"], 1)
        self.assertEqual(report["by_split"]["test"]["clips"], 1)
        self.assertEqual(report["by_split"]["train"]["clips"], 2)

    def test_reject_bad_delivery_or_clock(self):
        self.clips[0]["delivery"]["club_speed_mps"] = 46
        with self.assertRaisesRegex(ValueError, "Club position"):
            self.run_audit()
        self.clips[0]["delivery"]["club_speed_mps"] = 24
        self.clips[2]["club_row_ticks"][2] += 0.1
        with self.assertRaisesRegex(ValueError, "Label time"):
            self.run_audit()

    def test_reject_tampered_projection_launch_or_split(self):
        self.clips[0]["split"] = "test"
        with self.assertRaisesRegex(ValueError, "crossed splits"):
            self.run_audit()
        self.clips[0]["split"] = "train"
        self.clips[-1]["ball_px"][12][0] += 2
        with self.assertRaisesRegex(ValueError, "Projection mismatch"):
            self.run_audit()
        self.clips[-1]["ball_px"][12][0] -= 2
        self.clips[1]["launch"]["direction_deg"] = -4
        with self.assertRaisesRegex(ValueError, "Flight disagrees"):
            self.run_audit()
