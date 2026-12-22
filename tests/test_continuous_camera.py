import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import numpy as np

from vision.continuous_camera import derive, profile


def fixture(view):
    portrait = view == "behind"
    side = view == "lead"
    x = 760 if portrait else 320 if side else 480
    y = 270 if portrait or side else 390
    point = dict(x=x, y=y)
    row = dict(
        view=view, file=view + "/swing.mov", marker=2, x=x, y=y, club="7 iron", teeMM=0
    )
    source = dict(
        mount="portrait" if portrait else "landscape",
        viewpoint={"behind": "trailArm", "trail": "rear", "lead": "lead"}[view],
        capture=dict(width=1920, height=1080, fps=240, iso=400, exposure=0.001),
        lensCM=100,
        teeMM=0,
        focalPixels=1300,
        upRaw=[-1, 0, 0] if portrait else [0, 0.8, -0.6],
        mountChanged=not portrait,
    )
    if portrait:
        source["automatic"] = dict(ballRaw=point, zone={})
    else:
        far = dict(x=600, y=390) if side else dict(x=480, y=200)
        source["continuous"] = dict(
            zone=dict(targetLine=dict(nearRaw=dict(x=480, y=390), farRaw=far))
        )
    stream = dict(
        codec_type="video",
        codec_name="h264",
        width=1920,
        height=1080,
        has_b_frames=0,
        time_base="1/60000",
    )
    if portrait:
        stream["side_data_list"] = [dict(rotation=-90)]
    probe = dict(
        streams=[stream],
        packets=[
            dict(pts=120000 + i * 250 + (250 if i > 12 else 0)) for i in range(-130, 60)
        ],
    )
    return row, source, probe


class ContinuousTests(unittest.TestCase):
    def test_lead_ahead_of_ball_and_outside_live_mount(self):
        p, s = profile(*fixture("lead"))
        self.assertTrue(p["development_only"] and p["mount_changed"])
        self.assertFalse(p["initial_angle_in_range"] or p["pose_verified"])
        self.assertGreater(p["camera"]["eye"][0], 0)
        self.assertEqual(s["setup_px"], [640.5, 540.5])
        self.assertEqual(s["gaps"], 1)
        self.assertEqual(len(p["pts"]), 176)
        self.assertEqual(p["pts"][-1], 176 * 250)
        self.assertIsNone(p["readout_s"])

    def test_live_angle_does_not_override_mount_change(self):
        row, source, probe = fixture("lead")
        source["upRaw"] = [0, 0.5, -np.sqrt(0.75)]
        p, _ = profile(row, source, probe)
        self.assertTrue(p["initial_angle_in_range"] and p["mount_changed"])
        self.assertFalse(p["pose_verified"])
        source["continuous"]["zone"].clear()
        with self.assertRaisesRegex(ValueError, "floor marks"):
            profile(row, source, probe)

    def test_wrong_marker_stale_setup_and_broken_clock(self):
        row, source, probe = fixture("behind")
        for change in (
            dict(marker=2.001),
            dict(view="lead"),
            dict(x=761),
            dict(teeMM=1),
        ):
            with self.subTest(change=change), self.assertRaises(ValueError):
                profile(dict(row, **change), source, probe)
        with self.assertRaisesRegex(ValueError, "fixed portrait"):
            profile(row, dict(source, mountChanged=True), probe)
        probe["packets"][50] = probe["packets"][49]
        with self.assertRaisesRegex(ValueError, "timestamps"):
            profile(row, source, probe)

    def test_nominal_rate_cannot_stand_in_for_measured_cadence(self):
        row, source, probe = fixture("trail")
        probe["packets"] = [dict(pts=120000 + i * 500) for i in range(-130, 60)]
        with self.assertRaisesRegex(ValueError, "packet cadence"):
            profile(row, source, probe)

    def test_selection_excludes_reviewed_tee_and_strips_recording_ids(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            rows = []
            probes = []
            for index, view in enumerate(("behind", "trail", "lead")):
                row, source, probe = fixture(view)
                (root / view).mkdir()
                (root / view / "capture.json").write_text(json.dumps(source))
                rows.append(dict(row, id=index))
                probes.append(probe)
            rows.extend(
                [
                    dict(rows[-1], id=3, x=340),
                    dict(rows[-1], id=4, x=340, club="Driver"),
                ]
            )
            with patch("vision.continuous_camera.headers", side_effect=probes):
                profiles, report = derive(rows, root, [3])
            self.assertEqual(report["views"]["lead"]["available"], 1)
            self.assertEqual(report["views"]["lead"]["setup_px"], [640.5, 540.5])
            self.assertEqual(profiles["behind"]["rotation_deg"], -90)
            self.assertLess(profiles["trail"]["camera"]["eye"][0], 0)
            self.assertNotIn(".mov", json.dumps(profiles))
            with self.assertRaisesRegex(ValueError, "unknown exclusions"):
                derive(rows, root, [100])
