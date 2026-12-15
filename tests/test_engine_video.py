"""Exercise the shared engine bridge without a GPU or private recordings."""

import json
import tempfile
import unittest
from dataclasses import replace
from pathlib import Path

import numpy as np

from flight import RADIUS
from vision.engine_video import (
    EngineSwing,
    Sensor,
    allocate,
    impact_time,
    native_club,
    read_events,
    read_profile,
    scan_projection,
    synthetic_profile,
    treatment,
    visible_fraction,
)
from vision.engine_video_score import score

EXAMPLE = Path(__file__).resolve().parents[1] / "examples" / "engine-video"


class EngineVideoTests(unittest.TestCase):
    def setUp(self):
        self.event = read_events(EXAMPLE / "event.jsonl")[0]

    def test_legacy_camera_roll_and_pixel_centers(self):
        c = synthetic_profile().calibration
        c["up"] = [0.02, 0.93, -0.367]
        c["tee"] = 0.03
        cam = Sensor(c)
        ball = cam.project([0, 0, c["tee"] + RADIUS])
        np.testing.assert_allclose(
            ball[:2], [2 * c["ball"][k] + 0.5 for k in ("x", "y")]
        )
        self.assertAlmostEqual(cam.eye[2], c["height"])
        np.testing.assert_allclose(cam.matrix @ cam.matrix.T, np.eye(3), atol=1e-8)
        # The target must lie on the forward line on the mat.
        q = c["target"]
        direction = cam.matrix.T @ np.array(
            [q["x"] - 479.5, 269.5 - q["y"], c["focal"]]
        )
        target = cam.eye - direction * cam.eye[2] / direction[2]
        self.assertGreater(target[0], 0)
        self.assertAlmostEqual(target[1], 0)

    def test_shared_route_drives_motion_not_ballistic_reconstruction(self):
        self.event.pop("config", None)
        self.event["path"] = [[0, 0, 0, 0, 50], [0.02, 1, 0.15, 0.4, 49]]
        swing = EngineSwing(self.event, 41, 0)
        np.testing.assert_allclose(
            swing.pose(0.01)[0] - swing.origin, [0.5, 0.075, 0.2]
        )
        np.testing.assert_allclose(swing.pose(-0.01)[0], swing.origin)
        miss = EngineSwing(self.event, 41, 0, miss=True)
        np.testing.assert_allclose(miss.pose(0.01)[0], swing.origin)
        self.assertEqual(miss.omega, 0)
        self.assertGreater(
            np.linalg.norm(swing.pose(0.005)[2] - swing.pose(-0.005)[2]), 0.1
        )

    def test_grade_is_clearance_not_geometric_height(self):
        self.event["path"] = [[0, 0, 0, 0, 50], [0.02, 1, 0.15, 0.4, 49]]
        self.event["config"] = dict(settings=dict(grade=-2.0, crossGrade=4.0))
        swing = EngineSwing(self.event, 41, 0)
        np.testing.assert_allclose(
            swing.pose(0.01)[0] - swing.origin, [0.5, 0.075, 0.193]
        )
        self.assertEqual(self.event["path"][1][3], 0.4)

    def test_example_launch_agrees_with_first_segment(self):
        swing = EngineSwing(self.event, 41, 0)
        t, x, y, z, _ = swing.route[1]
        self.assertAlmostEqual(
            np.rad2deg(np.arctan2(z, np.hypot(x, y))),
            self.event["launch"]["loft"],
            delta=0.1,
        )
        self.assertAlmostEqual(
            np.linalg.norm([x, y, z]) / t / 0.44704,
            self.event["launch"]["speed"],
            delta=0.15,
        )

    def test_duplicate_shots_and_invalid_times_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "events.jsonl"

            def check(*rows):
                path.write_text("".join(json.dumps(e) + "\n" for e in rows))
                with self.assertRaises(ValueError):
                    read_events(path)

            other = dict(self.event, id="holdout", split="test")
            check(self.event, other)
            check(self.event, self.event)
            check(dict(self.event, path=[[0, 0, 0, 0, 1], [0, 0, 0, 0, 2]]))
            check(
                dict(self.event, family="X"),
                dict(other, family="X", delivery=dict(other["delivery"], face=2)),
            )

    def test_profile_allowlist_and_disjoint_sources(self):
        p = synthetic_profile()
        record = dict(
            capture=dict(p.capture, camera="Back Camera", secret="ignore"),
            calibration=dict(p.calibration, player="ignore"),
            analysis=dict(times=[t / 60000 for t in p.ticks], launch={"truth": 52}),
        )
        result = read_profile(record)
        self.assertEqual(result.ticks, p.ticks)
        self.assertEqual(result.capture, p.capture)
        self.assertEqual(result.calibration, p.calibration)
        splits = [dict(split="dev"), dict(split="train")]
        with self.assertRaises(ValueError):
            allocate([result, result], splits)
        with self.assertRaises(ValueError):
            allocate([result], splits)
        pools = allocate([result, replace(result, ticks=result.ticks[:-1])], splits)
        self.assertNotEqual(pools["dev"], pools["train"])
        record["analysis"]["times"][2] = 0.0
        with self.assertRaises(ValueError):
            read_profile(record)

    def test_contact_inside_native_trajectory_window(self):
        # Variable PTS, including a dropped frame before capture.
        ticks = [round(250.4 * i) + (250 if i > 26 else 0) for i in range(120)]
        for phase in (0.01, 0.5, 0.99):
            t = impact_time(ticks, phase)
            self.assertEqual(sum(tick / 60000 > t for tick in ticks), 56)
            end = (ticks[-1] + 250) / 60000
            self.assertLess(end - 64.5 / 240, t)
            self.assertGreater(end - 31.5 / 240, t)

    def test_treatments_are_repeatable_and_independent_of_scan_experiment(self):
        cameras = [synthetic_profile(), replace(synthetic_profile(), source="other")]
        rows = []
        for i in range(128):
            camera, recorded = treatment(str(i), cameras)
            other, simulated = treatment(str(i), cameras, [-4.17], "dots")
            self.assertIs(camera, other)
            self.assertEqual(camera.calibration["readout"], 0)
            self.assertEqual(recorded["readoutSource"], "configured")
            self.assertEqual(
                simulated,
                dict(
                    recorded,
                    readoutSource="simulated",
                    readoutSeconds=-0.00417,
                    marking="dots",
                ),
            )
            rows.append((camera.source, recorded))
        self.assertEqual(
            len({(source, r["marking"], r["inside"]) for source, r in rows}), 8
        )
        self.assertEqual(len({r["color"] for _, r in rows}), 6)
        self.assertEqual(len({r["light"] for _, r in rows}), 6)
        for invalid in ([], [float("nan")], [5.0]):
            with self.assertRaises(ValueError):
                treatment("x", cameras, invalid)

    def test_signed_row_time_in_projection(self):
        cam = Sensor(synthetic_profile().calibration)
        swing = EngineSwing(self.event, 42, 0)
        t = 0.003
        global_center = cam.project(swing.pose(t)[0])
        np.testing.assert_allclose(scan_projection(cam, swing, t), global_center)
        for readout in (-0.00417, 0.00417):
            cam.readout = readout
            p = scan_projection(cam, swing, t)
            self.assertGreater(np.linalg.norm(p - global_center), 0.1)
            delta = ((p[1] + 0.5) / cam.height - 0.5) * readout
            np.testing.assert_allclose(
                p, cam.project(swing.pose(t + delta)[0]), atol=1e-5
            )

    def test_markings_follow_right_handed_launch_axes_and_stop_for_whiffs(self):
        for axis, point, expected in [
            (0, [0, 0, 1], [-1, 0, 0]),
            (90, [1, 0, 0], [0, 1, 0]),
        ]:
            self.event["launch"].update(direction=0, loft=0, spin=3000, axis=axis)
            swing = EngineSwing(self.event, 42, 0)
            # A quarter revolution at 3,000 rpm takes 5 ms. Undo initial texture.
            turn = swing.pose(0.005)[1] @ swing.pose(0)[1].T
            np.testing.assert_allclose(turn @ point, expected, atol=1e-9)
            whiff = EngineSwing(self.event, 42, 0, miss=True)
            np.testing.assert_allclose(whiff.pose(0.005)[1], whiff.pose(0)[1])

    def test_fraction_weights_exposure_instead_of_counting_blur_trail(self):
        hard = np.array([255, 0, 0, 0, 0], dtype=np.uint8)
        blur = np.full(5, 51, dtype=np.uint8)
        self.assertAlmostEqual(visible_fraction(hard, 2), 1 / np.pi)
        self.assertEqual(visible_fraction(hard, 2), visible_fraction(blur, 2))
        self.assertEqual(visible_fraction(hard, 0), 0)

    def test_native_spelling(self):
        self.assertEqual(native_club("3 Wood"), "3 wood")
        self.assertEqual(native_club("7 Iron"), "7 iron")
        self.assertEqual(native_club("Pitching wedge"), "PW")
        self.assertEqual(native_club("LW"), "LW")

    def test_packaged_examples_separate_truth(self):
        capture = EXAMPLE / "capture"
        answers = [
            json.loads(row)
            for row in (capture / "answers" / "train.jsonl").read_text().splitlines()
        ]
        self.assertEqual([a["miss"] for a in answers], [False, True])
        for answer in answers:
            folder = capture / "inputs" / "train" / answer["id"]
            self.assertEqual(
                {p.name for p in folder.iterdir()}, {"setup.json", "swing.mp4"}
            )
            self.assertEqual(
                set(json.loads((folder / "setup.json").read_text())),
                {"calibration", "club"},
            )
            self.assertEqual(answer["profile"], "synthetic")
            self.assertGreater((folder / "swing.mp4").stat().st_size, 10000)
            self.assertEqual(len(answer["frames"]), 120)
            if not answer["miss"]:
                self.assertEqual(
                    sum(
                        r[0] / 60000 > answer["impactSeconds"] for r in answer["frames"]
                    ),
                    56,
                )
            self.assertEqual(answer["launch"] is None, answer["miss"])

    def test_scoring_counts_misses_and_abstentions(self):
        a = dict(id="a", miss=False, launch=self.event["launch"], impactSeconds=0.2)
        truth = [a, dict(a, id="b"), dict(id="c", miss=True)]
        with self.assertRaises(ValueError):
            score(truth, {"a": {}})
        pred = {
            "launch": dict(
                mph=a["launch"]["speed"],
                elevation=a["launch"]["loft"],
                direction=a["launch"]["direction"],
                impactSeconds=0.2,
            ),
            "spin": dict(source="estimated", rpm=500, axisDegrees=2),
        }
        summary = score(truth, dict(a=pred, b={}, c=pred))
        self.assertEqual(summary["shots"], 2)
        self.assertEqual(summary["launchReads"], 1)
        self.assertEqual(summary["launchWithinLimits"], 1)
        self.assertEqual(summary["falseLaunches"], 1)
        self.assertEqual(summary["absoluteError"]["estimatedRpm"]["n"], 1)
        self.assertNotIn("opticalRpm", summary["absoluteError"])
