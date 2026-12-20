"""Public fixtures for motion screening and retiming. No recorded swings required."""

import csv
import hashlib
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision import omni_library as library
from vision.omni_mocap import match_timing, phase_clock


def height(t):
    return 0.6 * np.sin(np.pi * t) ** 2


def samples():
    t = np.arange(-110, 11) / 100
    p = np.zeros((len(t), 21, 3))
    p[:, 12, 1] = 0.65
    p[:, [16, 20], 0] = [-0.05, 0.05]
    p[:, [16, 20], 1] = height(t)[:, None]
    p[:, :, 1] += 0.3 * t[:, None]
    return t, p


def entry(i=1):
    return dict(
        shot=f"s{i}",
        golfer="group",
        group_id="group",
        club="7-iron",
        license="CC0-1.0",
        clock_or_track_flags="none",
        imc_sha256=f"body{i}",
        front_sha256=f"front{i}",
        ball_sha256=f"ball{i}",
    )


class LibraryTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name).resolve()
        self.manifest = self.root / "manifest.csv"
        self.output = self.root / "library"

    def test_hip_relative_landmarks_and_all_tied_rows_removed(self):
        t, p = samples()
        info, arrays = library.describe(t, p)
        self.assertEqual(info["status"], "arc")
        np.testing.assert_allclose(
            arrays["landmarks_s"], [-0.75, -0.5, -0.25], atol=0.002
        )
        # Corrupt every member of a three-way tie. Keeping even one spoils the arc.
        t[39:42] = t[40]
        p[39:42] = 99
        info, arrays = library.describe(t, p)
        self.assertEqual(info["dropped_rows"], 3)
        self.assertEqual(info["status"], "arc")
        good = t != t[40]
        _, expected = library.hand_landmarks(t[good], height(t[good]))
        np.testing.assert_allclose(arrays["hand_y_m"], expected, atol=1e-12)

    def test_invalid_arcs_never_supply_landmarks(self):
        t, p = samples()
        keep = abs(t + 0.5) > 0.04
        for clock, reason in (
            (t[::-1], "invalid_clock"),
            (t[keep], "clock_gap"),
            (t[:-11], "short_window"),
        ):
            with (
                self.subTest(reason=reason),
                self.assertRaisesRegex(ValueError, reason),
            ):
                library.hand_landmarks(clock, height(clock))
        with self.assertRaisesRegex(ValueError, "incomplete_arc"):
            library.hand_landmarks(t, 0.1 * height(t))
        info, arrays = library.describe(t[keep], p[keep])
        self.assertEqual(info["status"], "clock_gap")
        self.assertFalse(arrays)

    def test_annotation_uses_source_frame_and_clock(self):
        path = self.root / "camera.csv"
        for frame, value, anchor, reference in (
            (1, "10.1", 2, 10.1),
            (1, "10.1", 1, 10.12),
            (3, "10.1", 1, 10.1),
            (1, "nan", 0, 10),
            (1, "10", 0, 10),
            (1, "9.9", 0, 10),
        ):
            path.write_text(f"frame_index_in_swing,time\n0,10\n{frame},{value}\n")
            with (
                self.subTest(frame=frame, value=value, anchor=anchor),
                self.assertRaises(ValueError),
            ):
                library._clock(path, "time", anchor, reference)
        path.write_text("frame_index_in_swing,time\n0,10\n1,10.03\n2,10.07\n")
        np.testing.assert_allclose(
            library._clock(path, "time", 1, 10.03), [-0.03, 0, 0.04]
        )

    def test_manifest_guards_precede_reading(self):
        for field in ("shot", "imc_sha256", "front_sha256", "ball_sha256"):
            duplicate = dict(entry(2), **{field: entry()[field]})
            library.write_table(self.manifest, [entry(), duplicate])
            with (
                self.subTest(field=field),
                self.assertRaisesRegex(ValueError, "Duplicate"),
            ):
                library.build(self.manifest, self.output)
        for bad in (
            dict(license="unknown"),
            dict(shot="../escape"),
            dict(group_id="x"),
            dict(club="driver"),
        ):
            library.write_table(self.manifest, [dict(entry(), **bad)])
            with self.subTest(bad=bad), self.assertRaisesRegex(ValueError, "Invalid"):
                library.build(self.manifest, self.output)
        for path, error in (
            ("../escape", "outside"),
            ("manifest.csv", "Hash mismatch"),
        ):
            with self.assertRaisesRegex(ValueError, error):
                library._verified(self.root, dict(entry(), imc_file=path), "imc")

    def test_original_flags_dropped_rows_and_rejections_stay_review_only(self):
        rows = [entry(i) for i in range(4)]
        rows[1]["clock_or_track_flags"] = "source_gap"
        library.write_table(self.manifest, rows)
        arc = dict(status="arc", tempo_band="extended", dropped_rows=0)
        results = [arc, arc, dict(arc, dropped_rows=2), dict(status="bad_clock")]
        with patch.object(library, "_read", side_effect=[(r, {}) for r in results]):
            summary = library.build(self.manifest, self.output)
        self.assertEqual(summary["usage"], {"development": 1, "review_only": 3})
        self.assertEqual(summary["development_bands"], {"extended": 1})
        self.assertEqual(summary["groups"], 1)
        with (self.output / "swings.csv").open() as src:
            self.assertEqual(
                [r["shot"] for r in csv.DictReader(src) if r["usage"] == "development"],
                ["s0"],
            )

    @unittest.skipUnless(find_spec("h5py"), "optional HDF5 reader")
    def test_two_independent_view_clocks_and_one_metric_track(self):
        import h5py

        t, p = samples()
        row = entry()

        def register(key, file):
            row[key + "_file"] = file.name
            row[key + "_sha256"] = hashlib.sha256(file.read_bytes()).hexdigest()

        file = self.root / "body.h5"
        with h5py.File(file, "w") as f:
            group = f.create_group(library.STREAM)
            group["time_s"] = t + 1000
            group["data"] = (p * 100).reshape(-1, 63)
        register("imc", file)
        for view, field, origin, fps in (
            ("front", "timestamp_color_unix_s", 1000, 20),
            ("fpv", "timestamp_unix_s", 2000, 40),
        ):
            file = self.root / f"{view}.csv"
            library.write_table(
                file,
                [
                    {"frame_index_in_swing": i, field: origin - 1 + i / fps}
                    for i in range(fps + 1)
                ],
            )
            register(view + "_timestamps", file)
            row[view + "_impact_unix_s"] = origin
            row[view + "_impact_source"] = fps
        library.write_table(self.manifest, [row])
        self.assertEqual(
            library.build(self.manifest, self.output)["usage"], {"development": 1}
        )
        with (self.output / "swings.csv").open() as f:
            (result,) = csv.DictReader(f)
        self.assertEqual(
            (result["front_apex_frame"], result["fpv_apex_frame"]), ("10", "20")
        )
        with np.load(self.output / result["track"], allow_pickle=False) as track:
            np.testing.assert_allclose(track["joints_m"], p, atol=1e-7)
            np.testing.assert_allclose(track["time_s"], t, atol=1e-10)
            for view, fps in (("front", 20), ("fpv", 40)):
                np.testing.assert_allclose(
                    track[view + "_s"], np.linspace(-1, 0, fps + 1)
                )


class Rig:
    specification = {"loft_deg": 30}
    events = dict(high=-0.5, impact=0, finish=0.7)

    def body(self, t):
        hip = np.array([t, 0, 1 + t])
        return dict(pelvis=hip, grip=hip + [0, 0, height(t)]), None

    def motion(self, t):
        return t


class TimingTests(unittest.TestCase):
    def test_landmarks_monotonicity_and_continuous_rate(self):
        source, target = [-0.75, -0.5], [-0.65, -0.37]
        clock = phase_clock(source, target)
        np.testing.assert_allclose(list(map(clock, target)), source)
        grid = np.linspace(-2, 1, 3001)
        rates = np.diff(list(map(clock, grid))) / np.diff(grid)
        self.assertGreaterEqual(rates.min(), 0.4)
        self.assertLessEqual(rates.max(), 2)
        h = 1e-6
        for t in (-1.8, *target, -0.08):
            left = (clock(t) - clock(t - h)) / h
            right = (clock(t + h) - clock(t)) / h
            self.assertAlmostEqual(left, right, delta=1e-5)

    def test_invalid_landmarks_and_interior_rate_extrema(self):
        good = [-0.75, -0.5]
        for bad in (
            [-1, -0.5],
            [-0.5, -0.5],
            [-0.5, -0.08],
            [np.nan, -0.5],
            [-0.6],
            good + [-0.25],
        ):
            for args in ((bad, good), (good, bad)):
                with self.subTest(args=args), self.assertRaises(ValueError):
                    phase_clock(*args)
        # Both sets have valid knot derivatives and secants. Interior rates
        # exceed 2 in the first case and drop below 0.4 in the second.
        for rise in (-0.5, -0.9):
            with self.assertRaisesRegex(ValueError, "tempo"):
                phase_clock(good, [rise, -0.37])

    def test_shared_clock_event_inverse_and_delivery_protection(self):
        row = dict(
            entry(),
            usage="development",
            status="arc",
            rise_half_s="-0.65",
            apex_s="-0.37",
            fall_half_s="unused",
        )
        rig = Rig()
        fitted = match_timing(rig, row)
        self.assertAlmostEqual(fitted.events["high"], -0.37)
        self.assertEqual(rig.events["high"], -0.5)
        for key, t in fitted.events.items():
            self.assertAlmostEqual(fitted.motion(t), rig.events[key])
        for t in (-1.9, -1.8, -0.08, -0.03, 0, 0.2, 1.2):
            self.assertEqual(fitted.motion(t), t)
        for t in (-1, -0.65, -0.37, -0.15, 0, 0.2):
            self.assertEqual(fitted.body(t)[0]["pelvis"][0], fitted.motion(t))
        for bad in (
            dict(usage="review_only"),
            dict(status="clock_gap"),
            dict(clock_or_track_flags="gap"),
            dict(club="driver"),
        ):
            with self.assertRaisesRegex(ValueError, "screened"):
                match_timing(rig, dict(row, **bad))
        with self.assertRaisesRegex(ValueError, "screened"):
            match_timing(object(), row)


@unittest.skipUnless(find_spec("pxr"), "requires OpenUSD")
class RigidPlaybackTests(unittest.TestCase):
    def test_rotating_grip_stays_rigid_between_keys(self):
        from pxr import Gf, Usd, UsdGeom

        from vision.omni_mocap import rigid_playback

        stage = Usd.Stage.CreateInMemory()
        objects = {}
        for name, offset in (
            ("Ball", 0),
            ("Hands", 0),
            ("Shaft", -0.82),
            ("Head", -0.87),
        ):
            frame = UsdGeom.Xform.Define(stage, "/World/" + name)
            op = frame.AddTransformOp()
            objects[name] = frame
            for tick, angle in ((Usd.TimeCode.Default(), 0), (0, 10), (4, 100)):
                mount = Gf.Matrix4d().SetTranslate(Gf.Vec3d(0, 0, offset))
                turn = Gf.Matrix4d().SetRotate(Gf.Rotation(Gf.Vec3d(0, 1, 0), angle))
                op.Set(mount * turn, tick)

        def transform(key, t):
            return np.asarray(objects[key].ComputeLocalToWorldTransform(t))

        before = transform("Head", 4)
        self.assertLess(np.linalg.det(transform("Shaft", 2)), 0.6)
        rigid_playback(stage)
        np.testing.assert_allclose(transform("Head", 4), before, atol=1e-12)
        for t in np.linspace(0, 4, 17):
            for name, offset in (("Shaft", -0.82), ("Head", -0.87)):
                mat = transform(name, t)
                self.assertAlmostEqual(np.linalg.det(mat), 1)
                rel = mat @ np.linalg.inv(transform("Hands", t))
                np.testing.assert_allclose(rel[3], [0, 0, offset, 1], atol=1e-10)
