"""Field errors must not drop failed attempts or reuse the wrong reference."""

import csv
import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision.expansion_rtx import render
from vision.lead_club import speed_mph, summarize
from vision.lead_field import METRICS, observe_lead, score


class LeadFieldTests(unittest.TestCase):
    def test_target_left_reflects_inputs_and_restores_sensor_coordinates(self):
        frames = np.zeros((2, 1, 960), dtype=np.uint8)
        frames[0, 0, 8] = 1
        mount = dict(rest=[0.4, 0, 1], forward=[0.1, 0, 0.99])
        rest = [623.5, 269.5, 15.36]

        def probe(images, times, address, readout):
            self.assertEqual(images[0, 0, 951], 1)
            self.assertEqual(address, [335.5, 269.5, 15.36])
            self.assertEqual(readout, 0.003)
            return [[[0.01, 375, 250, 14, 0.95]], [[-0.01, 303, 270, 0, 0.8]]]

        ball, club = observe_lead(probe, frames, [-0.01, 0.01], mount, rest, 0.003)
        self.assertEqual(ball, [[0.01, 584, 250, 14, 0.95]])
        self.assertEqual(club, [[-0.01, 656, 270, 0, 0.8]])

        def right(images, times, address, readout):
            self.assertIs(images, frames)
            self.assertEqual(address, rest)
            return ball, club

        mount["forward"] = [1, 0, 0]
        self.assertEqual(
            observe_lead(right, frames, [-0.01, 0.01], mount, rest, 0.003),
            (ball, club),
        )

    def test_transfer_comparison_on_total_and_shared_reads(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.check_report(Path(tmp))

    def check_report(self, tmp_path):
        panel = [
            dict(id=i, view="lead", file=f"{i}.mov", marker=1) for i in range(1, 4)
        ]
        refs = tmp_path / "matches.csv"
        with refs.open("w") as f:
            writer = csv.writer(f)
            writer.writerow(
                [
                    "camera",
                    "measurement_id",
                    "video",
                    "movie_seconds",
                    *METRICS,
                    "tm_club_mph",
                ]
            )
            for r in panel:
                writer.writerow(["Lead", r["id"], r["file"], 1, 75, 10, 1, 55])
        good = dict(
            result="resolved",
            mph=74,
            elevation=11,
            direction=0,
            velocity=[32.47, 0, 6.31],
        )
        miss = {"result": "clockGap"}
        rejected = dict(good, velocity=[32.47, 0, -6.31], elevation=-11)
        rows = [
            dict(id=1, original=good, temporal=good, club=[1, 2, 3]),
            dict(id=2, original=miss, temporal=good, club=[]),
            dict(
                id=3, original=good, temporal=rejected, club=[], estimated_club_mph=55
            ),
        ]
        frozen = tmp_path / "predictions.json"
        frozen.write_text(json.dumps(dict(panel=panel, rows=rows, weights="hash")))
        report = score(frozen, refs)
        assert report["attempts_with_three_club_points"] == 1
        assert report["both_read"]["temporal"]["attempts"] == 1
        assert report["at_least_75_mph"]["original"]["within_all"] == 2
        assert report["experimental_club_speed"]["reads"] == 0
        assert report["all"]["temporal"] == dict(
            attempts=3,
            reads=2,
            within_all=2,
            misses={"outsidePlayLimits": 1},
            mae_mph_launch_direction=[1, 1, 1],
        )
        rows[2]["id"] = 2
        frozen.write_text(json.dumps(dict(panel=panel, rows=rows, weights="hash")))
        with self.assertRaisesRegex(ValueError, "duplicate"):
            score(frozen, refs)

    def test_speed_diagnostic_rejects_short_tracks_and_missing_reference(self):
        s = dict(up=[0, 1, 0], forward=[1, 0, 0], rest=[-0.38, -0.10, 1.25], focal=360)
        track = []
        for tick in range(-5, 0):
            time = tick / 240
            arc = -30 * time
            bend = 1 - np.cos(arc / 1.36)
            x = s["rest"][0] - 0.02 - 1.36 * np.sin(arc / 1.36)
            y = s["rest"][1] + 1.14 * bend + 0.04 * arc - 0.008
            z = s["rest"][2] + 0.56 * bend
            track.append([time, 479.5 + 360 * x / z, 269.5 - 360 * y / z, 0, 1])
        self.assertAlmostEqual(speed_mph(track, s, 0), 30 / 0.44704)
        self.assertIsNone(speed_mph(track, s, None))
        self.assertIsNone(speed_mph(track[:2], s, 0))
        self.assertIsNone(speed_mph(track[::-1], s, 0))
        self.assertIsNone(
            speed_mph([[t, x, y - 130, d, c] for t, x, y, d, c in track], s, 0)
        )
        report = summarize([(65, 66), (60, None), (None, 70)])
        self.assertEqual(report["attempts"], 3)
        self.assertEqual(report["references"], 2)
        self.assertEqual(report["reads"], 1)
        self.assertEqual(report["mae_mph"], 1)


class FakeRender:
    def __init__(self, frame):
        self.frame = frame
        self.orchestrator = self
        self.steps = 0

    def get_data(self):
        return self.frame

    def step(self, **kwargs):
        self.steps += 1

    def update(self):
        pass


class RenderGuardTests(unittest.TestCase):
    def test_failed_render_records_reason_after_eight_attempts(self):
        for frame, reason in [
            (None, "missing frame"),
            (np.zeros((540, 960), np.uint8), "format"),
            (np.zeros((540, 960, 3), np.uint8), "uniform mean=0.00 std=0.00"),
        ]:
            with self.subTest(reason=reason):
                engine = FakeRender(frame)
                with self.assertRaises(RuntimeError) as exc:
                    render(engine, engine, {"lead": (None, engine)}, True)
                self.assertEqual(str(exc.exception).count(reason), 8)
                self.assertEqual(engine.steps, 9)
