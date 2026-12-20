"""Synthetic checks for the private indoor phone review."""

import csv
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision import video_detail_phone as phone


def device_case():
    pts = np.arange(447) / 240
    anchor = 400
    return dict(
        camera=dict(
            width=960,
            height=540,
            focal=670.0,
            eye=[-1.9, 0.0, 1.0],
            matrix=[[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
        ),
        phone=dict(width=960, height=540, fps=240, readout_s=0.0, exposure_s=0.001),
        timing=dict(
            frame_count=len(pts),
            anchor_frame=anchor,
            anchor_pts_s=pts[anchor],
            app_impact_s=pts[anchor],
            times_from_impact_s=(np.arange(-6, 10) / 240).tolist(),
        ),
    ), pts


GROOVES = np.array(
    [[0.0, -0.02, -0.8], [0.0, 0.02, -0.8], [0.0, -0.02, -0.84], [0.0, 0.02, -0.84]]
)


class PhoneMatchTests(unittest.TestCase):
    def test_face_tangency_uses_the_y_up_club_and_z_up_ground(self):
        frame = np.eye(4)
        frame[3, :3] = [0.1, 0.04, 0.81]
        np.testing.assert_allclose(
            phone.face_origin(GROOVES, frame),
            [-0.1 - phone.RADIUS, -0.01, 0.0],
            atol=1e-10,
        )
        with self.assertRaises(ValueError):
            phone.face_origin(np.zeros((4, 3)), frame)
        with self.assertRaises(ValueError):
            phone.face_origin(GROOVES, np.diag([-1.0, -1.0, 1.0, 1.0]))

    def test_short_flight_clamps_setup_and_rejects_late_followthrough(self):
        v = [24.0, -1.0, 10.0]
        np.testing.assert_allclose(
            phone.ball_position(-0.3, v), [0.0, 0.0, phone.RADIUS]
        )
        self.assertAlmostEqual(phone.ball_position(0.04, v)[0], 0.96)
        with self.assertRaises(ValueError):
            phone.ball_position(0.1, v)

    def test_comparison_uses_nearest_pts_and_true_key_rate(self):
        device, pts = device_case()
        rows = phone.align(pts, device, 21, 66, 68, 30000 / 1001)
        self.assertEqual([r["real_frame"] for r in rows], list(range(40, 417, 8)))
        self.assertAlmostEqual(rows[0]["offset_ms"], -1501.5)
        self.assertEqual(rows[45]["delta_ms"], 0.0)
        self.assertLess(max(abs(r["delta_ms"]) for r in rows), 2.1)
        events = list(phone.review_frames(rows, 66))
        self.assertEqual(
            [k for k, mode, n in events if mode == "1× speed"], list(range(21, 69))
        )
        self.assertIn((66, "Strike estimate", 32), events)
        with self.assertRaises(ValueError):
            phone.align(pts, device, 2, 66, 68, 30000 / 1001)
        with self.assertRaises(ValueError):
            phone.align(pts + 0.1, device, 21, 66, 68, 30000 / 1001)

    def test_renderer_metadata_matches_shutter_timing_and_clip(self):
        from vision.video_club_render import samples

        view = dict(impact=66, fps=30000 / 1001, top=57)
        rows = [dict(tick=k) for k in range(21, 69)]
        captures = [
            dict(key="swing", frame=k, sample=t)
            for k, _, t in samples(view, 80, "phone", False)
        ]
        report = dict(
            venue="phone",
            width=1920,
            height=1080,
            captures=captures,
            renderer="PathTracing",
            spp=16,
        )
        self.assertEqual(phone.check_captures(report, rows, 66)["captures"], 62)
        for invalid in (
            captures[:-1],
            [dict(captures[0], key="other"), *captures[1:]],
            [*captures[:-2], captures[-1], captures[-1]],
        ):
            with self.assertRaises(ValueError):
                phone.check_captures(dict(report, captures=invalid), rows, 66)

    def test_shutter_is_symmetric_and_constant_preserving(self):
        a = np.arange(256, dtype=np.uint8)
        np.testing.assert_array_equal(
            phone.integrate((a, a, a), 0.000999, 30000 / 1001), a
        )
        b = 255 - a
        np.testing.assert_array_equal(
            phone.integrate((a, b, b), 0.000999, 30000 / 1001),
            phone.integrate((b, b, a), 0.000999, 30000 / 1001),
        )
        with self.assertRaises(ValueError):
            phone.integrate((a, b, b), 1.0 / 30.0, 30000 / 1001)
        with self.assertRaises(ValueError):
            phone.integrate((a, b, b[:23]), 0.001, 30.0)

    def test_sphere_clearance_checks_faces_edges_and_vertices(self):
        tri = np.array([[[0, 0, 0], [1.0, 0, 0], [0, 1.0, 0]]])
        for center, dist in (
            ([0.2, 0.4, 0.03], 0.03),
            ([-0.01, 0.5, 0], 0.01),
            ([-0.03, -0.04, 0], 0.05),
        ):
            self.assertAlmostEqual(
                phone.triangle_gap_mm(tri, center), (dist - phone.RADIUS) * 1000
            )
            self.assertAlmostEqual(
                phone.triangle_gap_mm(tri[:, ::-1], center),
                (dist - phone.RADIUS) * 1000,
            )
        with self.assertRaises(ValueError):
            phone.triangle_gap_mm(tri * 0, [0, 0, 0])

    @unittest.skipUnless(find_spec("pxr"), "OpenUSD required")
    def test_clearance_interpolates_between_setup_and_delivery(self):
        from pxr import Usd, UsdGeom

        x = Usd.Stage.CreateInMemory()
        x.SetEndTimeCode(6)
        x.SetTimeCodesPerSecond(30)
        shift = UsdGeom.Xform.Define(x, "/Equipment").AddTranslateOp()
        for t, d in enumerate((-0.08, 0.08, -0.09, -0.06, -phone.RADIUS, 0.02, 0.1)):
            shift.Set((d, phone.RADIUS, 0.82), t)
        mesh = UsdGeom.Mesh.Define(x, "/Equipment/Head/Face")
        mesh.CreatePointsAttr(GROOVES.astype("f"))
        mesh.CreateFaceVertexCountsAttr([4])
        mesh.CreateFaceVertexIndicesAttr([0, 1, 3, 2])
        check = phone.contact_screen(x, 4, [0.0, 0.0, phone.RADIUS], [25, 0.0, 8.0])
        self.assertIn(0.5, check["overlaps"])
        self.assertLess(abs(check["strike_gap_mm"]), 0.0001)
        self.assertEqual(check["closest_key"], 0.5)
        self.assertGreater(check["after_min_mm"], 0.0)

    @unittest.skipUnless(find_spec("pxr"), "OpenUSD required")
    def test_library_preserves_staged_data_and_flags_hypothetical_overlap(self):
        from pxr import Usd, UsdGeom

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "animated").mkdir()
            header = "id,frames,fps,top_key,impact_key,model,hand\n"
            (root / "index.csv").write_text(
                header + "Stage,7,30,2,4,7i,R\nTrial,7,30,2,4,7i,R\n"
            )
            r = phone.RADIUS
            for key in ("Stage", "Trial"):
                path = root / "animated" / (key + ".usdc")
                stage = Usd.Stage.CreateNew(str(path))
                stage.SetEndTimeCode(6)
                stage.SetTimeCodesPerSecond(30)
                shift = UsdGeom.Xform.Define(stage, "/Equipment").AddTranslateOp()
                start = -0.09 if key == "Stage" else 0.08
                for t, d in enumerate((-0.08, start, -0.09, -0.06, -r, 0.02, 0.1)):
                    shift.Set((d, r, 0.82), t)
                mesh = UsdGeom.Mesh.Define(stage, "/Equipment/Head/Grooves")
                mesh.CreatePointsAttr(GROOVES.astype("f"))
                mesh.CreateFaceVertexCountsAttr([4])
                mesh.CreateFaceVertexIndicesAttr([0, 1, 3, 2])
                stage.GetRootLayer().Save()
            camera = dict(
                impact=4,
                top=2,
                fps=30,
                ball_m=[0.0, 0.0, r],
                velocity_mps=[30.0, 1.0, 6.0],
                right=[1, 0, 0],
                up=[0, 1, 0],
                toward=[0, 0, 1],
                scale=100,
                side_px=600,
                center=[0, 0],
                crop_center=[0, 0],
            )
            checks = root / "checks"
            summary = phone.library_contact(root, {"Stage": camera}, checks)
            self.assertEqual(summary, (checks / "contact.txt").read_text())
            self.assertIn("1 passed all sampled checks", summary)
            with (checks / "contact.csv").open(newline="") as stream:
                first, second = csv.DictReader(stream)
            self.assertEqual(first["flags"], "clear")
            self.assertEqual(float(first["vy_mps"]), 1.0)
            self.assertEqual(second["placement"], "hypothetical")
            self.assertEqual(first["use"], second["use"])
            self.assertEqual(second["use"], "diagnostic_only")
            self.assertIn("early_overlap", second["flags"])
            self.assertIn("0.5", second["overlap_keys"].split())
            with self.assertRaisesRegex(ValueError, "Stale staged timing"):
                phone.library_contact(root, {"Stage": dict(camera, impact=3)}, checks)
            self.assertEqual(summary, (checks / "contact.txt").read_text())

    def test_library_rejects_missing_duplicate_or_external_ids(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            for ids, staged in [
                (["take"], "absent"),
                (["take", "take"], "take"),
                (["../take"], "../take"),
            ]:
                (folder / "index.csv").write_text("id\n" + "\n".join(ids) + "\n")
                with self.assertRaises(ValueError):
                    phone.library_contact(folder, {staged: {}}, folder / "checks")
            self.assertFalse((folder / "checks").exists())

    def test_exposure_preserves_white_and_bounds_gain(self):
        middle = [1, 110, 200]
        identity, gain = phone.exposure_curve(middle, middle)
        np.testing.assert_array_equal(identity, np.arange(256))
        self.assertEqual(gain, 0)
        bright, gain = phone.exposure_curve(middle, [1, 8, 19])
        self.assertEqual(gain, 3.5)
        self.assertEqual((bright[0], bright[-1]), (0, 255))
        self.assertTrue(np.all(np.diff(bright.astype(int)) >= 0))
        with self.assertRaises(ValueError):
            phone.exposure_curve(middle, [0, 0, 0])

    def test_limited_tone_mapping(self):
        lut = phone.tone_curve(
            np.array([50.0, 85.0, 213.0]), np.array([19.0, 139.0, 246.0])
        )
        self.assertEqual((lut[0], lut[-1]), (0, 255))
        self.assertLessEqual(max(abs(lut - np.arange(256))), 16)
        self.assertTrue(np.all(np.diff(lut.astype(int)) >= 0))

    @unittest.skipUnless(find_spec("pxr"), "OpenUSD required")
    def test_room_can_move_without_the_scan_or_source_films(self):
        from pxr import Sdf, Usd, UsdGeom

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src = root / "maps"
            src.mkdir()
            for file in phone.MAPS:
                (src / file).write_bytes(b"reference-only")
            device, _ = device_case()
            phone.build_room(device, src, root / "room", 66)
            dest = (root / "room").rename(root / "moved")
            anim = root / "synthetic.usda"
            x = Usd.Stage.CreateNew(str(anim))
            x.SetEndTimeCode(68)
            x.SetTimeCodesPerSecond(30)
            UsdGeom.Xform.Define(x, "/Equipment")
            mesh = UsdGeom.Mesh.Define(x, "/Equipment/Head/Grooves")
            mesh.CreatePointsAttr(GROOVES.astype("f"))
            x.GetRootLayer().Save()
            stage = Usd.Stage.CreateInMemory()
            player = UsdGeom.Xform.Define(stage, "/World/Player")
            player.AddRotateXOp().Set(90.0)
            update = phone.install_phone(stage, dest, player, anim)
            self.assertFalse(stage.GetPrimAtPath("/World/Shaft"))
            self.assertFalse(stage.GetPrimAtPath("/World/Head"))
            self.assertTrue(UsdGeom.Camera.Get(stage, "/World/Camera"))
            files = [
                a.Get()
                for p in stage.Traverse()
                for a in p.GetAttributes()
                if a.GetTypeName() == Sdf.ValueTypeNames.Asset and a.Get()
            ]
            self.assertEqual(
                {Path(a.resolvedPath).parent for a in files},
                {(dest / "maps").resolve()},
            )
            self.assertEqual(len(files), len(phone.MAPS))
            ball = UsdGeom.Xform.Get(stage, "/World/Ball")
            update(66)
            self.assertAlmostEqual(ball.GetLocalTransformation()[3][2], phone.RADIUS)
            update(67)
            self.assertGreater(ball.GetLocalTransformation()[3][0], 0.5)
