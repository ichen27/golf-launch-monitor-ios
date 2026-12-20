"""Check synthetic plan and local reference labels without a rendering runtime."""

import json
import unittest
from pathlib import Path

import numpy as np

from flight import RADIUS
from vision.engine_video import digest, read_events
from vision.omni_pilot import prepare

FIXTURE = Path(__file__).resolve().parents[1] / "examples/engine-video/event.jsonl"


class OmniPilotTests(unittest.TestCase):
    def setUp(self):
        self.event = read_events(FIXTURE)[0]

    def test_deterministic_transport_excludes_local_records(self):
        plan, labels, *_ = prepare(self.event, samples=5)
        other = dict(self.event, id="another", family="private", notes="never send")
        again, refs, *_ = prepare(other, samples=5)
        self.assertEqual(plan, again)
        self.assertEqual(labels["planHash"], digest(again))
        self.assertEqual((refs["event"], refs["family"]), ("another", "private"))
        self.assertEqual(labels["launch"], self.event["launch"])
        self.assertEqual(labels["delivery"], self.event["delivery"])
        payload = json.dumps(again, allow_nan=False)
        for key in (
            "id",
            "event",
            "family",
            "notes",
            "split",
            "delivery",
            "launch",
            "path",
            "control",
        ):
            self.assertNotIn(f'"{key}":', payload)

    def test_camera_and_labels_follow_sensor_row_time(self):
        plan, labels, cam, swing = prepare(self.event, readout=0.0025)
        camera = plan["camera"]
        self.assertEqual(
            (camera["width"], camera["height"], camera["focal"]), (960, 540, 680)
        )
        self.assertEqual(plan["fps"], 240)
        self.assertEqual(len(plan["frames"]), 16)
        self.assertEqual(len(labels["frames"]), 16)
        np.testing.assert_allclose(
            labels["frames"][0]["ballXYDiameter"][:2], [525, 333]
        )
        for i, frame in enumerate(labels["frames"]):
            t = (i - 6) / 240
            self.assertEqual(frame["seconds"], t)
            for key, k in (("ballXYDiameter", 0), ("clubFaceOriginXY", 2)):
                xy = frame[key]
                dt = ((xy[1] + 0.5) / 540 - 0.5) * 0.0025
                expected = cam.project(swing.pose(t + dt)[k])
                np.testing.assert_allclose(xy, expected[: len(xy)], atol=1e-4, rtol=0)

    def test_shared_flight_applies_both_slopes_at_subframe_times(self):
        event = dict(
            self.event,
            path=[[0, 0, 0, 0, 50], [0.1, 5, -0.5, 0.9, 48]],
            config={"settings": {"grade": 2, "crossGrade": -4}},
        )
        plan, *_ = prepare(event, readout=0, exposure=0.001, samples=2)
        self.assertEqual(plan["tee"], 0.035)
        origin = np.array([0, 0, RADIUS + 0.035])
        # The route stores height above grade. In 100 ms the ground rises
        # by 5*0.02 + (-0.5)*(-0.04) = 0.12 m.
        displacement = np.array([5, -0.5, 0.9 + 0.12])
        for i, frame in enumerate(plan["frames"]):
            for offset, pose in zip((-0.00025, 0.00025), frame, strict=True):
                t = max(0, (i - 6) / 240 + offset)
                np.testing.assert_allclose(
                    pose["ball"], origin + displacement * (t / 0.1)
                )

    def test_whiff_has_moving_club_but_no_strike_labels(self):
        plan, refs, *_ = prepare(dict(self.event, club="7 iron"), miss=True, samples=4)
        self.assertTrue(refs["control"])
        self.assertIsNone(refs["launch"])
        self.assertIsNone(refs["delivery"])
        self.assertEqual((plan["club"], plan["tee"]), ("7i", 0))
        first, last = plan["frames"][0][0], plan["frames"][-1][-1]
        self.assertNotEqual(first["head"], last["head"])
        for frame in plan["frames"]:
            for pose in frame:
                self.assertEqual(pose["ball"], [0, 0, RADIUS])
                self.assertEqual(pose["spin"], first["spin"])

    def test_reject_invalid_timing_and_unsupported_events(self):
        for options in (
            dict(exposure=0),
            dict(readout=-0.005),
            dict(exposure=np.nan),
            dict(samples=129),
            dict(samples=2),
            dict(light="unknown"),
        ):
            with self.subTest(options=options), self.assertRaises(ValueError):
                prepare(self.event, **options)
        for change in (
            dict(split="dev"),
            dict(split="test"),
            dict(club="5i"),
            dict(path=self.event["path"][:2]),
        ):
            with self.subTest(change=change), self.assertRaises(ValueError):
                prepare(dict(self.event, **change))
