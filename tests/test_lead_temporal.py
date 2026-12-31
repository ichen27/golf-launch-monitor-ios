"""Training and scoring contracts for the Lead Ultra Wide prototype."""

import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision import lead_temporal as lead
from vision import lead_temporal_score as score
from vision.flight_optics import project
from vision.omni_eval import PINNED, RELEASE, RIG_ID


def clip():
    camera = dict(
        width=960,
        height=540,
        focal=360,
        matrix=np.eye(3).tolist(),
        eye=[0.3, 0.1, -1.4],
    )
    c = dict(
        id="s00_0",
        seed=9,
        ticks=lead.TICKS.tolist(),
        exposure_s=0.001,
        readout_s=0.003,
        stationary=False,
        first_contact_tick=6.3,
        impact_tick=0.2,
        camera=camera,
        tee_m=0.014,
        club_px=[[200.0, 270.0]] * len(lead.TICKS),
        view="lead",
        venue="Bay",
        file="run.npz",
        sha256="a" * 64,
    )
    rest = project(camera, lead.address(c))
    c["ball_px"] = [rest.tolist() for _ in lead.TICKS]
    for i in range(13, len(lead.TICKS)):
        c["ball_px"][i][0] += 15 * (i - 12)
    return c


class LeadTemporalTests(unittest.TestCase):
    def test_split_guard_and_duplicate_assets(self):
        c = clip()
        self.assertEqual(lead.split(c), "train")
        with self.assertRaises(ValueError):
            lead.split(dict(c, split="test"))
        with self.assertRaises(ValueError):
            list(lead.label([], dict(c, id="s00_3")))
        batch = dict(
            schema=lead.SOURCE,
            scene=dict(release=RELEASE, rig=RIG_ID, components=PINNED),
            probe=False,
            renderer="PathTracing",
            face_sha256=lead.FACE_HASH,
            expansion_sha256=lead.BAG,
            clock_hz=240,
            clips=[c, dict(c, id="s01_2", seed=17)],
        )
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "manifest.json").write_text(json.dumps(batch))
            with self.assertRaisesRegex(ValueError, "duplicate asset"):
                lead.inventory(root)

    def test_home_never_participates_in_model_selection(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for venue, sha in [("Home", "1"), ("Bay", "2")]:
                directory = root / venue
                directory.mkdir()
                batch = dict(
                    schema=lead.SOURCE,
                    scene=dict(release=RELEASE, rig=RIG_ID, components=PINNED),
                    probe=False,
                    renderer="PathTracing",
                    face_sha256=lead.FACE_HASH,
                    expansion_sha256=lead.BAG,
                    clock_hz=240,
                    clips=[dict(clip(), venue=venue, sha256=sha * 64)],
                )
                (directory / "manifest.json").write_text(json.dumps(batch))
            self.assertEqual([r[2]["venue"] for r in lead.inventory(root)[0]], ["Bay"])
            self.assertEqual(
                [r[2]["venue"] for r in lead.inventory(root, home=True)[0]], ["Home"]
            )

    def test_address_and_contact_masks(self):
        c = clip()
        x, y, d = c["ball_px"][0]
        self.assertAlmostEqual(x, 479.5 - 108 / 1.435335)
        self.assertAlmostEqual(y, 269.5 + 36 / 1.435335)
        self.assertAlmostEqual(d, 360 * 0.04267 / 1.435335)
        _, _, moving, approach = lead.targets(c)
        np.testing.assert_array_equal(lead.TICKS[moving], np.arange(1, 7))
        self.assertEqual(lead.TICKS[approach][0], -11)
        c["stationary"] = True
        self.assertFalse(lead.targets(c)[2].any())
        c["tee_m"] += 0.06
        with self.assertRaisesRegex(ValueError, "address"):
            lead.targets(c)

    def test_supervision_and_feature_separation(self):
        c = clip()
        frames = [[] for _ in lead.TICKS]
        x, y, d = c["ball_px"][13]
        features = list(range(lead.N_FEATURES))
        frames[13] = [[13, x + 1, y, d, *features]]
        frames[10] = [[10, 200, 271, 2 * d, *features]]
        coverage = []
        rows = list(lead.label(frames, c, coverage))
        self.assertEqual(coverage[:3], [1, 6, 1])
        self.assertEqual([r[0] for r in rows], [features, features])
        self.assertEqual([r[1][0] for r in rows], [2, 1])
        self.assertAlmostEqual(rows[0][1][-1], -1 / d)
        self.assertEqual(rows[1][1][1:4], [-1, 0, 1])

    def test_projection_time_matching_and_denominators(self):
        c = clip()
        ball, _, moving, _ = lead.targets(c)
        x, y, d = ball[13]
        # A component observed at the bottom of the frame appears late.
        t = 1 / 240 + 0.003 * ((y + 0.5) / 540 - 0.5)
        track = [[t, x, y, d, 0.95]]
        matches = score.localize(track, ball, moving, 2, 0.003)
        self.assertEqual(matches["correct"], 1)
        with self.assertRaises(ValueError):
            score.localize(track * 2, ball, moving, 2, 0.003)
        missing = dict(stationary=False, ball=matches, head=None, status="noFit")
        control = dict(missing, stationary=True, status="resolved")
        result = score.summary([control, missing])
        self.assertEqual(
            (result["attempts"], result["no_read"], result["false_reads"]), (1, 1, 1)
        )
        self.assertIsNone(result["mae"])

    def test_replay_strata_include_no_reads_and_boundary_exposures(self):
        p = dict(
            id="burst",
            fit=dict(id="burst", result="noFit"),
            setup=dict(observations=[]),
            sensor_readout_s=0.003,
            club_track=[],
        )
        c = dict(clip(), club="7i", light="day", ball_color="white")
        for t, height, exposure, lie in [
            (0.0005, 0, "<=0.5 ms", "floor"),
            (0.001, 0.003, ">0.5 ms", "teed"),
        ]:
            # Move the camera with the ball to preserve the fixture projection.
            cfg = dict(c, exposure_s=t, tee_m=height)
            cfg["camera"] = dict(c["camera"], eye=[0.3, 0.1, -1.414 + height])
            row = score.compare(p, "burst", cfg)
            self.assertEqual((row["exposure_group"], row["lie"]), (exposure, lie))
            self.assertEqual(score.summary([row])["no_read"], 1)

    def test_resolved_fits_still_require_playable_launch(self):
        c = dict(clip(), club="7i", light="day", ball_color="white")
        p = dict(
            id="burst",
            setup=dict(observations=[]),
            sensor_readout_s=0.003,
            club_track=[],
        )
        for velocity, mph in [
            ([-1, 0, 1], 75),
            ([1, 0, 0], 75),
            ([1, 0, 1], 0.99),
            ([1, 0, 1], 230.1),
        ]:
            fit = dict(id="burst", result="resolved", velocity=velocity, mph=mph)
            rows = [
                score.compare(dict(p, fit=fit), "burst", dict(c, stationary=control))
                for control in (False, True)
            ]
            result = score.summary(rows)
            self.assertEqual(result["no_read"], 1)
            self.assertEqual(result["false_reads"], 0)
            self.assertEqual(result["rejected_launches"], 1)
            self.assertEqual(result["rejected_controls"], 1)
        for speed in (1, 230):
            fit = dict(fit, mph=speed, elevation=45, direction=0)
            self.assertEqual(score.play_status(fit), "resolved")

    def test_inference_readout_does_not_shift_render_labels(self):
        c = dict(clip(), club="7i", light="day", ball_color="white")
        # Opposite readouts shift the rounded frame if scoring uses the
        # render clock in place of the clock applied by the detector.
        c["ball_px"][13][1] = 528
        x, y, d = c["ball_px"][13]
        t = 1 / 240 - 0.003 * ((y + 0.5) / 540 - 0.5)
        p = dict(
            id="burst",
            fit=dict(id="burst", result="noFit"),
            setup=dict(observations=[[t, x, y, d, 1.0]]),
            sensor_readout_s=-0.003,
            club_track=[],
        )
        row = score.compare(p, "burst", c)
        self.assertEqual(row["ball"]["correct"], 1)
        self.assertEqual(row["render_readout_s"], 0.003)
        self.assertEqual(row["sensor_readout_s"], -0.003)
        for bad_readout in [20, np.nan]:
            with self.assertRaisesRegex(ValueError, "240 Hz"):
                score.run(
                    None, None, None, None, None, "dev", assume_readout_ms=bad_readout
                )

    def test_relevance_is_training_only(self):
        strokes = [
            dict(
                time=f"2026-12-16T00:11:{second:02d}Z",
                measurement=dict(ballSpeed=44.704, launchAngle=10, launchDirection=1),
                normalizedMeasurement=dict(
                    ballSpeed=0, launchAngle=88, launchDirection=90
                ),
            )
            for second in range(24)
        ]
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "shots.json"
            path.write_text(json.dumps(dict(strokes=strokes, strokeCount=24)))
            references, rows = lead.raw_monitor(path)
            self.assertEqual(len(rows), 24)
            np.testing.assert_allclose(references[0], [100, 10, 1])
            shots = [
                (
                    "close",
                    None,
                    dict(
                        clip(),
                        launch=dict(speed_mph=100, elevation_deg=10, direction_deg=1),
                    ),
                ),
                (
                    "far",
                    None,
                    dict(
                        clip(),
                        launch=dict(speed_mph=16, elevation_deg=55, direction_deg=-60),
                    ),
                ),
                ("stationary", None, dict(clip(), stationary=True)),
                ("dev", None, dict(clip(), id="s00_2")),
                ("test", None, dict(clip(), id="s00_3")),
            ]
            weights = lead.relevance(shots, references)
            self.assertEqual(set(weights), {"close", "far"})
            self.assertTrue(0.75 <= weights["far"] < weights["close"] <= 1.5)
            strokes[0]["time"] = "2026-12-20T21:21:41Z"
            path.write_text(json.dumps(dict(strokes=strokes, strokeCount=24)))
            with self.assertRaisesRegex(ValueError, "training visit"):
                lead.raw_monitor(path)

    def test_augmentation_preserves_time_and_address_ratios(self):
        x = np.ones((128, 103), np.float32)
        y = np.full((128, 6), 1, np.float32)
        a, b = lead.augment_scale(x, y, 9377)
        self.assertGreater(np.ptp(a[:, 0]), 1)
        np.testing.assert_allclose(a[:, 0] ** 2, a[:, 18])
        np.testing.assert_allclose(a[:, 0], b[:, 1])
        np.testing.assert_array_equal(a[:, 22:], x[:, 22:])
        np.testing.assert_array_equal(b[:, 3:], y[:, 3:])

    @unittest.skipUnless(importlib.util.find_spec("torch"), "requires PyTorch")
    def test_export_matches_three_tied_temporal_windows(self):
        import torch

        torch.manual_seed(12)
        network = lead.network().eval()
        x = (
            np.random.default_rng(128)
            .normal(size=(5, lead.N_FEATURES))
            .astype(np.float32)
        )
        mean, scale = lead.normalize(x)
        x = (x - mean) * scale
        model = lead.export(network, mean, scale)

        def dense(layer, batch):
            bias = np.asarray(layer["bias"])
            return batch @ np.asarray(layer["weights"]).reshape(len(bias), -1).T + bias

        temporal = [
            np.maximum(0, dense(model["temporal"], x[:, k : k + 45]))
            for k in (28, 43, 58)
        ]
        hidden = np.concatenate([x[:, :28], *temporal], axis=1)
        for key in ("first", "second"):
            hidden = np.maximum(0, dense(model[key], hidden))
        y = dense(model["output"], hidden)
        np.testing.assert_allclose(
            network(torch.from_numpy(x)).detach().numpy(), y, atol=2e-6
        )
