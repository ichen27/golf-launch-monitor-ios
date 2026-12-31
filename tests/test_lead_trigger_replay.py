"""Trigger-conditioned Lead diagnostics on tiny synthetic fixtures only."""

import json
import tempfile
import unittest
from contextlib import nullcontext
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision import lead_trigger_replay as replay
from vision.flight_optics import RADIUS, project
from vision.flight_study import digest

CAMERA = dict(
    eye=[0.28, 1.4, 0.82],
    matrix=[[1, 0, 0], [0, 0, 1], [0, -1, 0]],
    focal=360.0,
    width=960,
    height=540,
)
TEE = 0.023
ADDRESS = project(CAMERA, [0, 0, RADIUS + TEE]).tolist()


def hit(tick=0):
    return dict(bursts=1, before=15, after=24, departure_tick=tick, rest=ADDRESS)


def fixture(control=False):
    ball = [ADDRESS.copy() for _ in range(37)]
    if not control:
        for i in range(13, 37):
            ball[i][0] += 5 * (i - 12)
    return dict(
        id="s00_2",
        stationary=control,
        camera=CAMERA,
        readout_s=0.003,
        exposure_s=0.0005,
        tee_m=TEE,
        impact_tick=0,
        venue="Range",
        club="Driver",
        light="day",
        ball_color="white",
        ball_px=ball,
        club_px=[[180, 260]] * 37,
        launch=None
        if control
        else dict(speed_mph=90, elevation_deg=10, direction_deg=2),
    )


class LeadTriggerReplayTests(unittest.TestCase):
    def test_window_clips_only_at_the_padded_stream_boundaries(self):
        ticks, indices = replay.window(hit(-3))
        self.assertEqual(ticks.tolist(), list(range(-12, 25)))
        self.assertEqual(indices[:5].tolist(), [0, 0, 0, 0, 1])
        ticks, indices = replay.window(dict(hit(2), before=7, after=5))
        self.assertEqual(ticks.tolist(), list(range(-7, 6)))
        self.assertEqual(indices.tolist(), list(range(7, 20)))
        with self.assertRaisesRegex(ValueError, "Impossible"):
            replay.window(hit(19))

    def test_observed_ray_and_known_tee_set_scale(self):
        x, y, d = ADDRESS
        rest, px = replay.measured_rest(CAMERA, TEE, [x, y, d * 1.1])
        np.testing.assert_allclose(rest, [-0.28, RADIUS + TEE - 0.82, 1.4])
        np.testing.assert_allclose(px, ADDRESS)
        other, _ = replay.measured_rest(CAMERA, TEE, [x + 3, y, d])
        self.assertGreater(other[0], rest[0])
        self.assertIsNone(replay.measured_rest(CAMERA, TEE, [x, 100, d]))

    def test_repeated_endpoints_are_not_extra_localizations(self):
        c = fixture()
        x, y, d = c["ball_px"][-1]
        # A trigger two ticks late places the real final frame at +22.
        shift = 0.003 * ((y + 0.5) / 540 - 0.5)
        track = [[t / 240 + shift, x, y, d, 0.9] for t in (22, 23, 24)]
        p = dict(
            id="trial",
            departure_tick=2,
            bursts=1,
            padded_frames=2,
            setup=dict(observations=track),
            fit=dict(id="trial", result="noFit"),
        )
        event = replay.event(p, "trial", c)
        self.assertEqual(event["ball"]["count"], 1)
        self.assertEqual(event["ball"]["correct"], 1)

    def test_ambiguous_and_incomplete_attempts_do_not_reach_model(self):
        rows = [
            dict(default=dict(hit(), bursts=2), centered=dict(hit(), before=5)),
            dict(
                default=dict(hit(), after=3), centered=dict(hit(), rest=[330, 120, 5])
            ),
        ]
        clips = [(str(k), None, fixture()) for k in range(2)]
        with (
            patch.object(replay, "bridge", return_value=nullcontext(None)),
            patch.object(replay, "geometry") as geometry,
            patch.object(replay.lead, "read") as read,
        ):
            result = replay.replay(clips, rows, None, None, None)
        read.assert_not_called()
        geometry.assert_not_called()
        self.assertEqual(
            [r["blocked"] for r in result["default"]], ["multipleBursts", "shortWindow"]
        )
        self.assertEqual(
            [r["blocked"] for r in result["centered"]],
            ["shortWindow", "invalidAddress"],
        )

    def test_frozen_panel_checks_and_all_attempt_scoring(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.check_panel(Path(tmp))

    def check_panel(self, root):
        report, executable, weights, folder = (
            root / key for key in ("audit.json", "tool", "weights", "outputs")
        )
        executable.write_bytes(b"test executable")
        weights.write_bytes(b"test weights")
        inventory = dict(render_sha256="fixture inventory")
        fit = dict(audit=inventory, detector=digest(executable), model=digest(weights))
        (root / "fit.json").write_text(json.dumps(fit))
        clips, rows = [], []
        for i in range(3):
            file = root / f"{i}.mp4"
            file.write_bytes(bytes([i]))
            clip = dict(fixture(control=i == 2), sha256=digest(file))
            clips.append((str(i), file, clip))
            rows.append(
                dict(
                    id=str(i),
                    sha256=clip["sha256"],
                    stationary=clip["stationary"],
                    default=hit(-2) if i == 0 else dict(bursts=0),
                    centered=hit(2),
                )
            )
        audit = dict(
            schema="dimple-lead-trigger-1",
            split="dev",
            render_sha256=inventory["render_sha256"],
            tool_sha256=digest(executable),
            fixed_pose_degrees=dict(tilt=45, roll=0),
            padding=dict(repeat_first=33, repeat_last=18),
            clips=rows,
            summary={m: replay.trigger.summarize(rows, m) for m in replay.MODES},
        )
        report.write_text(json.dumps(audit))
        frozen = digest(report)
        args = (
            root,
            report,
            executable,
            executable,
            weights,
            executable,
            folder,
            "dev",
            frozen,
        )
        seen = []

        def observe(frames, times, address, readout):
            np.testing.assert_allclose(times, replay.lead.TICKS / 240)
            np.testing.assert_allclose(address, ADDRESS)
            self.assertEqual(readout, 0.003)
            seen.append((frames[0], frames[-1]))
            return [], []

        def solve(_, requests):
            return [
                dict(
                    id=s["id"],
                    result="resolved",
                    mph=90,
                    elevation=10,
                    direction=2,
                    velocity=[40, 0, 7] if s["id"] != "1" else [-40, 0, 7],
                )
                for s in requests
            ]

        with (
            patch.object(replay.lead, "inventory", return_value=(clips, [], inventory)),
            patch.object(replay.lead, "read", return_value=np.arange(37)) as read,
            patch.object(replay, "bridge", return_value=nullcontext(observe)),
            patch.object(replay, "geometry", side_effect=solve),
            patch("builtins.print"),
        ):
            replay.run(*args)
            self.assertEqual(read.call_count, 3)
            self.assertEqual(seen, [(0, 34), (2, 36), (2, 36), (2, 36)])
            stats = json.loads((folder / "score.json").read_bytes())
            default, centered = stats["default"], stats["centered"]
            self.assertEqual(
                (
                    default["attempts"],
                    default["missed"],
                    default["early"],
                    default["passed"],
                ),
                (2, 1, 1, 1),
            )
            self.assertEqual(
                (
                    centered["late"],
                    centered["passed"],
                    centered["no_read"],
                    centered["rejected_launches"],
                ),
                (2, 1, 1, 1),
            )
            self.assertEqual(
                (
                    centered["controls"],
                    centered["false_triggers"],
                    centered["false_reads"],
                ),
                (1, 1, 1),
            )
            freeze = json.loads((folder / "freeze.json").read_bytes())
            self.assertEqual(freeze["predictions"], digest(folder / "predictions.json"))
            self.assertEqual(freeze["trigger_audit"], frozen)
            with self.assertRaisesRegex(ValueError, "digest"):
                replay.run(*args[:-1], "wrong digest")
            with self.assertRaisesRegex(ValueError, "configuration"):
                replay.run(*args[:-2], "train", frozen)
            weights.write_bytes(b"different weights")
            with self.assertRaisesRegex(ValueError, "Training run"):
                replay.run(*args)
            weights.write_bytes(b"test weights")
            rows.pop()
            report.write_text(json.dumps(audit))
            with self.assertRaisesRegex(ValueError, "Incomplete"):
                replay.run(*args[:-1], digest(report))
