import json
import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from vision.contact_motion import camera_azimuth, intercepts, lateral_mm, motion
from vision.impact_views import VIEWS, setup, trial
from vision.view_replay import rotation_setup
from vision.view_score import collect, errors, panel, score


class ImpactViewTests(unittest.TestCase):
    def test_impulse_and_contact_geometry(self):
        for i in [0, 1]:
            swing, t = trial(i)
            ball, _, point, basis, _ = swing.pose(0.0)
            np.testing.assert_allclose(
                (ball - point) @ basis,
                [swing.radius, t["side"] / 1000, t["height"] / 1000],
                atol=1e-9,
            )
            before = swing.head(-0.001)[1]
            self.assertGreater(np.linalg.norm(swing.twist), 0)
            after = swing.head(0.005)[1]
            swing.twist = np.zeros(3)
            np.testing.assert_allclose(before, swing.head(-0.001)[1])
            self.assertGreater(np.linalg.norm(after - swing.head(0.005)[1]), 1e-4)
        miss, t = trial(24)
        self.assertTrue(t["miss"])
        np.testing.assert_allclose(miss.pose(0.01)[0], miss.origin)

    def test_views_share_optics_and_round_trip(self):
        for i in [0, 1]:
            swing, t = trial(i)
            optics = set()
            for name in VIEWS:
                cam, c = setup(name, swing, np.random.default_rng(17))
                optics.add((cam.focal, cam.readout))
                cfg = rotation_setup(
                    dict(calibration=c, club="Driver" if i == 0 else "7 iron"),
                    dict(launch=dict(mph=110, impactSeconds=0.15), times=[]),
                )
                np.testing.assert_allclose(cfg["rotation"], cam.matrix.T, atol=1e-10)
                np.testing.assert_allclose(
                    cam.project(swing.origin)[:2], 2 * np.array(cfg["ball"]) + 0.5
                )
                self.assertAlmostEqual(cfg["height_above_tee"], cam.eye[2] - t["tee"])
                self.assertEqual(cfg["wood"], i == 0)
                self.assertAlmostEqual(camera_azimuth(cfg), VIEWS[name][1])
            self.assertEqual(len(optics), 1)

    def test_lateral_projection_and_abstention(self):
        self.assertAlmostEqual(lateral_mm([2, 0, 6, 0], 60), -8)
        self.assertIsNone(lateral_mm(None, 15))
        self.assertIsNone(lateral_mm([0] * 4, 90))
        self.assertIsNone(lateral_mm([np.nan] * 4, 15))

    def test_intercepts_require_both_sides(self):
        obs = [(t, 3 + 200 * t, 4 - 300 * t) for t in [-0.011, -0.006, 0.004, 0.01]]
        np.testing.assert_allclose(intercepts(obs), [3, 4, 3, 4])
        self.assertIsNone(intercepts(obs[:-1]))
        self.assertIsNone(intercepts(obs[:-1] + [(0.005, 1, 1)]))

    @unittest.skipUnless(find_spec("cv2"), "requires vision dependencies")
    def test_background_cannot_supply_a_motion_cue(self):
        _, c = setup("range", trial(1)[0], np.random.default_rng(1))
        cfg = rotation_setup(
            dict(calibration=c, club="7 iron"),
            dict(launch=dict(mph=100, impactSeconds=0.15), times=[]),
        )
        images = [np.zeros((530, 940), np.uint8)] * 9
        self.assertIsNone(motion(images, np.arange(-4, 5) / 240, (480, 400), cfg))
        with self.assertRaises(ValueError):
            motion(images, np.zeros(9), (480, 400), cfg)

    def test_partial_folders_and_mismatched_answers_fail(self):
        with TemporaryDirectory() as d:
            root = Path(d)
            with self.assertRaises(ValueError):
                collect(root, 1)
            for sub in ("answers", "predictions", "features"):
                (root / sub).mkdir()
                for v in VIEWS:
                    (root / sub / f"0000-{v}.json").write_text(
                        json.dumps(
                            {"seed": v, "exposure": 0.001}
                            if sub == "answers"
                            else {"motion": None, "pose_mm": None}
                            if sub == "features"
                            else {}
                        )
                    )
            with self.assertRaisesRegex(ValueError, "pair"):
                collect(root, 1)

    def test_missing_launch_and_wrapped_axis(self):
        _, t = trial(0)
        t["shot"][-1] = 179
        self.assertEqual(errors(t, dict(spin=dict(axisDegrees=-178)))[-1], 3)
        reading = dict(
            launch=dict(zip(("mph", "elevation", "direction"), t["shot"][:3])),
            motion=None,
        )
        stats, _ = panel(
            [dict(truth=t, views=dict(range=r)) for r in [reading, dict(motion=None)]],
            "range",
        )
        self.assertEqual(
            (
                stats["strikes"],
                stats["launch"],
                stats["pass_launch"],
                stats["pass_with_delivery"],
            ),
            (2, 1, 1, 0),
        )
        self.assertIsNone(stats["mae"][-1])

    def test_pose_only_compares_center_on_the_same_rows(self):
        from vision.view_score import pose

        rows = [
            dict(
                truth=dict(side=side, height=height),
                views=dict(range=dict(pose_mm=pred)),
            )
            for side, height, pred in [(10, 4, [7, 3]), (1, 1, None), (2, 3, [10, 2])]
        ]
        stats = pose(rows, "range")
        self.assertEqual(stats["n"], 2)
        self.assertEqual(stats["mae_mm"], [5.5, 1.0])
        self.assertEqual(stats["center_mae_same_mm"], [6.0, 3.5])
        self.assertEqual(stats["within_5mm_both"], 1)
        self.assertEqual(pose(rows[1:2], "range")["mae_mm"], [None, None])

    def test_published_panel_is_reproducible(self):
        path = Path(__file__).resolve().parents[1] / "examples" / "impact-views"
        for repeat in [False, True]:
            prefix = "repeat-" if repeat else ""
            rows = json.loads((path / (prefix + "rows.json")).read_text())
            self.assertEqual(len({r["truth"]["seed"] for r in rows}), 52)
            self.assertEqual(
                score(rows, repeat=repeat),
                json.loads((path / (prefix + "summary.json")).read_text()),
            )
            with self.assertRaises(ValueError):
                score(rows, repeat=not repeat)
            views = rows[0]["views"]
            views["shutter"]["exposure"] = views["range"]["exposure"]
            with self.assertRaisesRegex(ValueError, "shutter"):
                score(rows, repeat=repeat)
