import importlib.util
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision.field_benchmark import COLUMNS, report
from vision.field_camera import estimate
from vision.field_physics import benchmark
from vision.impact import MASS, RADIUS, offset_strike


class FieldTests(unittest.TestCase):
    def row(self, **changes):
        r = dict.fromkeys(COLUMNS, "")
        r.update(
            attempt="1",
            split="holdout",
            player="p1",
            venue="v1",
            environment="indoor",
            ball="regulation",
            outcome="strike",
            capture="a",
        )
        r.update(changes)
        return r

    def record(self):
        return dict(
            capture={"demo": False},
            calibration={},
            reference={},
            analysis=dict(
                launch=dict(mph=102, elevation=11, direction=-1),
                spin=dict(source="estimated", rpm=7000),
            ),
            rangeFlight=dict(carryYards=150),
        )

    def test_coverage_and_references(self):
        a = self.record()
        a["game"] = dict(
            source="capture", land="fairway", carry=140 * 0.9144, total=145 * 0.9144
        )
        r = self.row(
            monitor="m",
            mph="99",
            elevation="10",
            direction="1",
            measured_rpm="3000",
            landing_yd="155",
            roll_yd="7",
            surface="fairway",
        )
        rows = [
            r,
            self.row(attempt="2", capture=""),
            self.row(attempt="3", capture="b"),
            self.row(attempt="4", outcome="control", capture="c"),
        ]
        result = report(
            rows, {"a": a, "b": dict(self.record(), analysis={}), "c": self.record()}
        )
        stats = result["holdout"]
        self.assertEqual(stats["coverage"], 1 / 3)
        self.assertEqual(stats["false_launches"], 1)
        self.assertEqual(stats["errors"]["mph"]["mae"], 3)
        self.assertEqual(stats["errors"]["direction"]["bias"], -2)
        self.assertEqual(stats["errors"]["regulation_carry_yd"]["mae"], 5)
        self.assertAlmostEqual(
            result["holdout/surface/fairway"]["errors"]["roll_yd"]["bias"], -2
        )
        self.assertIsNone(stats["errors"]["optical_rpm"])

    def test_no_leakage(self):
        for rows in (
            [self.row(), self.row(attempt="2")],
            [self.row(), self.row(attempt="2", capture="", split="development")],
            [self.row(mph="nan", monitor="x")],
            [self.row(capture="")],
            [self.row(mph="90")],
        ):
            with self.assertRaises(ValueError):
                report(rows, {"a": self.record()})
        with self.assertRaises(ValueError):
            report([self.row()], {"a": dict(self.record(), capture={"demo": True})})

    def test_foam_pairing(self):
        shot = self.record()
        shot["calibration"]["foam"] = {"grams": 9}
        shot["analysis"]["regulationProjection"] = {"carryYards": 100}
        r = self.row(ball="foam", landing_yd="112")
        with self.assertRaises(ValueError):
            report([r], {"a": shot})
        r["matched_delivery"] = "rig1"
        s = report([r], {"a": shot})["holdout"]["errors"]
        self.assertEqual(s["foam_transfer_yd"]["mae"], 12)
        self.assertIsNone(s["regulation_carry_yd"])

    def test_readout_from_reversing_edge(self):
        y, x = np.mgrid[0:160, 0:400]
        for scan in (0.002, -0.0015):
            # Discard frames at turnaround using a blank frame.
            frames = []
            for sign in (1, -1):
                for i in range(-12, 13):
                    edge = (
                        200
                        + sign * 7 * i
                        + (3 + sign * 7 * 240 * scan) * ((y + 0.5) / 160 - 0.5)
                    )
                    frames.append(np.clip(x - edge + 0.5, 0, 1) * 200)
                frames.append(x * 0)
            self.assertAlmostEqual(
                estimate(frames, 240)["readout_ms"], scan * 1000, places=2
            )
            with self.assertRaises(ValueError):
                estimate(frames[:25], 240)

    def test_public_driver_profile_and_offset(self):
        data = benchmark()
        self.assertLess(
            abs(data["carry_m"]["kk_reconstruction"][0] - data["paper_first_case_m"]), 3
        )
        for off in (-0.02, 0.02):
            v = np.array([45.0, 0, 0])
            r = np.array([0.04, off, 0])
            moments = np.array([0.0003, 0.0003, 0.00045])
            ball, spin, head, omega = offset_strike(
                v, [1, 0, 0], 0.203, moments, r, 0.8, 0.22
            )
            np.testing.assert_allclose(
                0.203 * head + MASS * ball, 0.203 * v, atol=1e-10
            )
            angular = (
                np.cross(r + [RADIUS, 0, 0], MASS * ball)
                + 0.4 * MASS * RADIUS**2 * spin
                + moments * omega
            )
            np.testing.assert_allclose(angular, 0, atol=1e-10)
            self.assertLess(spin[2] * off, 0)
            self.assertLess(np.linalg.norm(ball) * MASS, 0.203 * 45)

    @unittest.skipUnless(
        all(importlib.util.find_spec(m) for m in ("cv2", "moderngl")),
        "Renderer optional",
    )
    def test_plate_and_crop(self):
        import cv2

        from vision.dataset import read
        from vision.field_render import BASE, profile, render_job

        seed = BASE["train"] + 3
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            img = root / "empty.jpg"
            cv2.imwrite(str(img), np.full((540, 960, 3), [30, 60, 180], np.uint8))
            a = root / "a.npz"
            b = root / "b.npz"
            # Test both branches of the batch storage reserve independently
            # of the size of the volume holding these two tiny crops.
            with patch("vision.field_render.shutil.disk_usage") as usage:
                usage.return_value.free = 25 * 2**30 - 1
                with self.assertRaisesRegex(OSError, "SSD space"):
                    render_job((a, seed, False, img))
                self.assertFalse(a.exists())
                usage.return_value.free = 25 * 2**30
                render_job((a, seed, False, img))
                render_job((b, seed, False, None))
            frames, cam, truth, info = read(a)
            plain = read(b)
            self.assertTrue(info["private_plate"])
            self.assertEqual(info["exposure"], profile(seed)[1])
            self.assertEqual(frames[0].shape, (144, 224, 3))
            self.assertEqual(cam.width, 960)
            np.testing.assert_allclose(truth[:, :3], plain[2][:, :3])
            self.assertFalse(np.array_equal(plain[0][0], frames[0]))
