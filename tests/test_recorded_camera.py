import json
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision.matched_camera import basis, project
from vision.recorded_camera import BALL_RADIUS, extract, measure, summarize


def sample(view):
    sensor = dict(width=1920, height=1080, fps=240, iso=500, exposure=0.001)
    sidecar = dict(capture=sensor)
    if view == "behind":
        sidecar.update(
            mount="portrait",
            lensCM=88,
            teeMM=12,
            focalPixels=1380,
            upRaw=[-1, 0, 0],
            automatic=dict(ballRaw=dict(x=650, y=230), zone={}),
            # Automatic saved targets can be synthetic and must not set yaw.
            alignment=dict(targetRaw=dict(x=12, y=42)),
        )
    else:
        sidecar.update(
            calibration=dict(
                up=[0, 1, 0],
                focal=690,
                height=0.88,
                tee=0.012,
                k1=0,
                ball=dict(x=525, y=444),
                target=dict(x=655, y=352),
                readout=0,
            )
        )
    stream = dict(
        codec_type="video",
        codec_name="h264",
        pix_fmt="yuv420p",
        profile="High",
        level=52,
        has_b_frames=0,
        codec_tag_string="avc1",
        width=1920,
        height=1080,
        nb_frames=4,
        bit_rate="71234567",
        time_base="1/60000",
    )
    if view == "behind":
        stream["side_data_list"] = [dict(rotation=-90)]
    packets = [
        dict(pts=pts, flags="K_" if i == 0 else "__")
        for i, pts in enumerate([0, 251, 501, 1002])
    ]
    return sidecar, dict(streams=[stream], packets=packets)


class RecordedCameraTests(unittest.TestCase):
    def test_native_ball_projection_and_mount(self):
        for view, anchor, rotation in (
            ("behind", [1300.5, 460.5], -90),
            ("trail", [1050.5, 888.5], 0),
        ):
            with self.subTest(view=view):
                m = measure(view, *sample(view))
                c = m["camera"]
                self.assertEqual(c["focal"], 1380)
                self.assertEqual(m["rotation_deg"], rotation)
                self.assertAlmostEqual(c["eye"][2], 0.88)
                self.assertEqual(m["setup_px"], anchor)
                np.testing.assert_allclose(
                    project(c, [0, 0, BALL_RADIUS + 0.012]), anchor
                )
                angles = np.radians([m[k + "_deg"] for k in ("yaw", "pitch", "roll")])
                np.testing.assert_allclose(basis(*angles), c["matrix"], atol=1e-12)
                self.assertIsNone(m["readout_s"])
                self.assertIsNone(m["color_space"])
                self.assertEqual(m["bit_rate"], 71234567)
                self.assertEqual(m["app_target_bit_rate"], 72000000)
                self.assertEqual(
                    m["heading_source"],
                    "assumed_optical_heading" if rotation else "saved_target",
                )

    def test_heading_and_configured_timing(self):
        sidecar, probe = sample("behind")
        sidecar["configuredReadoutSeconds"] = 0.003
        sidecar["automatic"]["zone"]["targetLine"] = dict(
            nearRaw=dict(x=690, y=230), farRaw=dict(x=595, y=195)
        )
        m = measure("behind", sidecar, probe)
        self.assertEqual(m["heading_source"], "marked_floor_line")
        self.assertNotAlmostEqual(m["yaw_deg"], 0)
        self.assertEqual(m["configured_readout_s"], 0.003)
        self.assertIsNone(m["readout_s"])

    def test_uses_integer_packet_clock_and_checks_both_references(self):
        sidecar, probe = sample("behind")
        times = np.array([0, 251, 501, 1002]) / 60000
        sidecar["clock"] = {"seconds": times.tolist()}
        with patch(
            "vision.recorded_camera.subprocess.check_output",
            return_value=json.dumps(probe),
        ):
            m = extract("behind", Path("fixture.mov"), sidecar, times + 15)
        self.assertEqual(m["pts"], [0, 251, 501, 1002])
        self.assertEqual(m["gap_after"], [2])
        self.assertEqual(m["keyframes"], [0])
        self.assertTrue(m["verified_clock"])
        with self.assertRaisesRegex(ValueError, "Timestamp mismatch"):
            measure("behind", sidecar, probe, [0, 1, 2, 3])
        sidecar["clock"]["seconds"] = [0, 1, 2, 3]
        with self.assertRaisesRegex(ValueError, "Timestamp mismatch"):
            measure("behind", sidecar, probe, times)

    def test_rejects_reordered_missing_or_duplicated_frames(self):
        for tick in (0, 1002):
            sidecar, probe = sample("trail")
            probe["packets"][2]["pts"] = tick
            with self.assertRaisesRegex(ValueError, "unordered"):
                measure("trail", sidecar, probe)
        sidecar, probe = sample("trail")
        probe["packets"].pop()
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            measure("trail", sidecar, probe)

    def test_rejects_unrelated_formats_and_invalid_setups(self):
        for key, value in (("width", 960), ("has_b_frames", 1), ("side_data_list", [])):
            sidecar, probe = sample("behind")
            probe["streams"][0][key] = value
            with self.assertRaises(ValueError):
                measure("behind", sidecar, probe)
        with self.assertRaises(ValueError):
            measure("lead", *sample("trail"))
        sidecar, probe = sample("trail")
        for key, value in (
            ("up", [0, 0, 0]),
            ("ball", dict(x=455, y=212)),
            ("tee", 0.2),
            ("k1", 0.15),
            ("readout", float("nan")),
        ):
            with self.subTest(key=key), self.assertRaises(ValueError):
                measure(
                    "trail",
                    dict(sidecar, calibration={**sidecar["calibration"], key: value}),
                    probe,
                )

    def test_preserves_population_and_gaps_without_pooling_views(self):
        m = measure("trail", *sample("trail"))
        summary = summarize([m, dict(m, iso=1250, exposure_s=0.0012)])
        self.assertEqual(summary["interval_ticks"], {251: 2, 250: 2, 501: 2})
        self.assertEqual(summary["gaps"], 2)
        self.assertEqual(summary["clips_with_gaps"], 2)
        self.assertEqual(summary["frames"], 8)
        self.assertEqual(len(summary["exposure_iso_counts"]), 2)
        self.assertEqual(summary["ranges"]["iso"], [500, 1250])
        self.assertNotIn("pts", summary)
        self.assertNotIn("camera", summary)
        with self.assertRaises(ValueError):
            summarize([m, measure("behind", *sample("behind"))])
        with self.assertRaises(ValueError):
            summarize([])
