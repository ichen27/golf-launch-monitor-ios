"""Keep visualization time, coordinates and source trust separate from dynamics."""

import hashlib
import json
import os
import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import numpy as np

from vision import material_review as review
from vision.omni_eval import preflight


class MaterialReviewTests(unittest.TestCase):
    def test_impact_origin_axis_and_fractional_contact_and_rest(self):
        shot = {
            "positions_m": [[0, 0, 0], [1, 2, 3], [2, 3, 4]],
            "events": [{"time": 0.5 / 240, "position": [2, 1, 3]}],
            "summary": {"restS": 1.5 / 240},
        }
        origin = np.array([0.2, -1, 0.1])
        keys = review._keys(shot, origin)
        self.assertEqual(list(keys), [324, 324.5, 325, 325.5])
        np.testing.assert_allclose(keys[324], origin)
        np.testing.assert_allclose(keys[324.5], [2.2, -2, 3.1])
        np.testing.assert_allclose(keys[325.5], [2.2, -4, 4.1])
        shot["summary"]["restS"] = 2.5 / 240
        with self.assertRaisesRegex(ValueError, "trajectory"):
            review._keys(shot, origin)

    def test_first_landing_geometry_cannot_depend_on_rebound(self):
        x = np.array([0, 1, 2, 3.5])
        event = dict(
            kind="ground", time=1.5 / 240, position=[1.5, 0.3, 0], incoming=[5, 1, -2]
        )
        for lateral in (-1, 0, 1):
            shot = dict(
                events=[event], positions_m=[[0, 0, 0], [1, 0.2, 1], [2, lateral, 0.3]]
            )
            np.testing.assert_allclose(
                review._flight_line(shot, x), x / 5, rtol=0, atol=1e-14
            )

    def test_private_calibration_provenance_and_scope(self):
        request = {"ball": "golf"}
        self.assertEqual(review._calibration(request, None), {"kind": "engine-default"})
        self.assertNotIn("golfAero", request)
        with TemporaryDirectory() as folder:
            path = Path(folder) / "private.json"
            raw = b'{"dragBase":0.23,"dragSpin":0.18,"dragSlow":0.1,"liftSpin":1.6,"liftLimit":3}'
            path.write_bytes(raw)
            self.assertEqual(
                review._calibration(request, path),
                {"kind": "private-golf", "sha256": hashlib.sha256(raw).hexdigest()},
            )
            self.assertEqual(request["golfAero"], json.loads(raw))
            with self.assertRaisesRegex(ValueError, "foam"):
                review._calibration({"ball": "foam"}, path)
            path.write_text('{"liftSpin":1,"liftSpin":2}')
            with self.assertRaisesRegex(ValueError, "Duplicate"):
                review._calibration(request, path)

    def test_study_scope_and_provenance_track_actual_stages(self):
        with TemporaryDirectory() as folder:
            path = Path(folder) / "study.json"
            request = {"ball": "golf"}
            with self.assertRaisesRegex(ValueError, "Choose"):
                review._calibration(request, path, path)
            with self.assertRaisesRegex(ValueError, "foam"):
                review._calibration({"ball": "foam"}, None, path)
            path.write_text('{"tee":{"friction":1,"friction":0}}')
            with self.assertRaisesRegex(ValueError, "Duplicate"):
                review._calibration(request, None, path)
            # The engine decides which family a delivery uses.
            raw = b'{"impact":{"wood":{}},"tee":{}}'
            path.write_bytes(raw)
            source = review._calibration(request, None, path)
            self.assertEqual(source["sha256"], hashlib.sha256(raw).hexdigest())
            self.assertEqual(request["golfStudy"], json.loads(raw))
            props = {"club": {}, "ground": {"material": {"teeResponse": {}}}}
            provenance = review._provenance(request, source, props)
            self.assertEqual(provenance["aero_source"], {"kind": "engine-default"})
            info = provenance["study_source"]
            self.assertEqual(info["kind"], "private-golf-study")
            self.assertEqual(info["requested_stages"], ["impact", "tee"])
            self.assertEqual(info["stages"], ["tee"])
            self.assertTrue(info["tee_substitution"])
            self.assertTrue(info["review_only"])
            props["club"]["rotation"] = {}
            self.assertEqual(
                review._provenance(request, source, props)["study_source"]["stages"],
                ["impact", "tee"],
            )
            request["golfStudy"]["ballProperties"] = {"radiusM": 0.0214}
            props["ball"] = {"radiusM": 0.021335, "material": {}}
            with self.assertRaisesRegex(ValueError, "Engine ball differs"):
                review._provenance(request, source, props)

    @unittest.skipUnless(find_spec("pxr"), "Requires USD")
    def test_roundtrip_detects_changed_non_event_position_and_time(self):
        from pxr import Gf, Usd, UsdGeom

        with TemporaryDirectory() as folder:
            dest = Path(folder) / "test.usda"
            stage = Usd.Stage.CreateNew(str(dest))
            stage.SetTimeCodesPerSecond(240)
            stage.SetFramesPerSecond(240)
            sphere = UsdGeom.Sphere.Define(stage, "/World/ShotBall")
            op = sphere.AddTranslateOp()
            keys = {0: [0, 0, 0], 325: [1, 2, 3], 325.123456789: [2, 3, 4]}
            for t, point in keys.items():
                op.Set(Gf.Vec3d(*point), t)
            stage.GetRootLayer().Save()
            review._verify_keys(dest, keys)
            with self.assertRaisesRegex(ValueError, "positions"):
                review._verify_keys(dest, {**keys, 325: [1, 2, 4]})
            with self.assertRaisesRegex(ValueError, "timing"):
                review._verify_keys(dest, {**keys, 326: [3, 4, 5]})

    def test_edge_is_not_rest(self):
        shot = {
            "positions_m": [[0, 0, 0], [1, 0, 0], [2, 0, 0]],
            "events": [{"time": 1 / 240, "position": [1, 0, 0]}, {"time": 1.6 / 240}],
            "summary": {"hangS": 1 / 240, "restS": 2 / 240, "totalM": 2},
        }
        with self.assertRaisesRegex(ValueError, "First landing"):
            review._at_edge(shot, 0.9)
        review._at_edge(shot, 1.8)
        self.assertEqual(len(shot["events"]), 1)
        self.assertEqual(shot["summary"]["cutoffS"], 1 / 240)
        self.assertIsNone(shot["summary"]["restS"])
        self.assertIsNone(shot["summary"]["totalM"])
        self.assertEqual(max(review._keys(shot, np.zeros(3))), 325)

    def test_no_overwrite_or_unverified_inputs(self):
        with (
            TemporaryDirectory() as folder,
            patch.object(review, "_simulate") as engine,
        ):
            root = Path(folder)
            source, output = root / "source", root / "review"
            source.mkdir()
            for target in (source / "review", root):
                with self.assertRaisesRegex(ValueError, "outside the release"):
                    review.export(source, root, target)
            with self.assertRaises((FileNotFoundError, ValueError)):
                review.export(source, root, output)
            self.assertFalse(output.exists())
            engine.assert_not_called()

    @unittest.skipUnless(
        os.environ.get("COUPLED_SCENES")
        and os.environ.get("ARC_LAB")
        and find_spec("pxr"),
        "Requires the private coupled release, corresponding Arc Lab revision and USD",
    )
    def test_study_exports_only_outdoor_replays_with_tee_provenance(self):
        from pxr import Usd

        source, arc = os.environ["COUPLED_SCENES"], os.environ["ARC_LAB"]
        # Synthetic test inputs. A wood-only override must leave the iron alone.
        tee = dict(
            restitution=0.45,
            ratePerMps=0.03,
            rollLossPerMps=0.04,
            friction=0.4,
            tangentialRestitution=0.1,
            slipLossPerMps=0.01,
            pitchPerMps=0.01,
        )
        wood = dict(
            depthM=0.03,
            centerToeM=0,
            centerUpM=0,
            inertiaKgM2=[0.0003, 0.00034, 0.00048],
            stiffnessNPerM=1e7,
        )
        with TemporaryDirectory() as folder:
            root = Path(folder)
            path = root / "study.json"
            path.write_text(json.dumps({"impact": {"wood": wood}, "tee": tee}))
            out = root / "review"
            report = review.export(source, arc, out, golf_study=path)
            self.assertEqual(set(report["venues"]), {"Fairway", "Range"})
            self.assertEqual({f.stem for f in out.glob("*.usda")}, {"Fairway", "Range"})
            control = review.export(source, arc, root / "control")
            for key, entry in report["venues"].items():
                before = control["venues"][key]["events"][1]
                after = entry["events"][1]
                for field in ("time", "position", "incoming", "omegaIn"):
                    self.assertEqual(before[field], after[field])
                self.assertNotEqual(before["outgoing"], after["outgoing"])
            info = report["study_source"]
            self.assertEqual(
                info["sha256"], hashlib.sha256(path.read_bytes()).hexdigest()
            )
            self.assertEqual(info["requested_stages"], ["impact", "tee"])
            self.assertEqual(info["stages"], ["tee"])
            for venue in report["venues"]:
                stage = Usd.Stage.Open(str(out / f"{venue}.usda"))
                attr = stage.GetPrimAtPath("/World/ShotBall").GetAttribute(
                    "dimple:physics"
                )
                data = json.loads(attr.Get())
                self.assertEqual(data["study_source"], info)
                self.assertIn("Tee-turf", data["geometry"])
                self.assertEqual(
                    data["properties"]["ground"]["material"]["teeResponse"], tee
                )
                self.assertNotIn("rotation", data["properties"]["club"])

    @unittest.skipUnless(
        os.environ.get("COUPLED_SCENES")
        and os.environ.get("ARC_LAB")
        and find_spec("pxr"),
        "Requires the private coupled release, corresponding Arc Lab revision and USD",
    )
    def test_ball_study_preserves_contact_height_and_records_the_override(self):
        from pxr import Usd, UsdGeom

        ball = dict(
            massKg=0.0457,
            radiusM=0.0214,
            inertiaFactor=0.4,
            friction=0.44,
            stiffnessNPerM=2e6,
            restitution=0.88,
            ratePerMps=0.003,
        )
        with TemporaryDirectory() as folder:
            path = Path(folder) / "study.json"
            path.write_text(json.dumps({"ballProperties": ball}))
            out = Path(folder) / "out"
            report = review.export(
                os.environ["COUPLED_SCENES"],
                os.environ["ARC_LAB"],
                out,
                golf_study=path,
            )
            info = report["study_source"]
            self.assertEqual(info["requested_stages"], ["ballProperties"])
            self.assertEqual(info["stages"], ["ballProperties"])
            for venue in ("Fairway", "Range"):
                stage = Usd.Stage.Open(str(out / f"{venue}.usda"))
                sphere = UsdGeom.Sphere.Get(stage, "/World/ShotBall")
                get = sphere.GetPrim().GetAttribute
                self.assertEqual(
                    json.loads(get("dimple:physics").Get())["study_source"], info
                )
                radius = ball["radiusM"]
                self.assertEqual(sphere.GetRadiusAttr().Get(), radius)
                np.testing.assert_allclose(
                    sphere.GetExtentAttr().Get(), [[-radius] * 3, [radius] * 3]
                )
                self.assertAlmostEqual(get("xformOp:translate").Get(324)[2], radius)

    @unittest.skipUnless(
        os.environ.get("COUPLED_SCENES")
        and os.environ.get("ARC_LAB")
        and find_spec("pxr"),
        "Requires the private coupled release, corresponding Arc Lab revision and USD",
    )
    def test_playback_matches_every_contact_without_changing_release(self):
        from pxr import Usd, UsdGeom

        source, arc = os.environ["COUPLED_SCENES"], os.environ["ARC_LAB"]
        receipt = preflight(source)
        with TemporaryDirectory() as folder:
            for profile in ("golf", "foam"):
                out = Path(folder) / profile
                report = review.export(source, arc, out, profile)
                self.assertTrue(report["review_only"])
                self.assertEqual(
                    set(report["venues"]), {"Fairway", "Range", "Home", "Bay"}
                )
                for venue, entry in report["venues"].items():
                    with self.subTest(profile=profile, venue=venue):
                        stage = Usd.Stage.Open(str(out / f"{venue}.usda"))
                        self.assertEqual(stage.GetTimeCodesPerSecond(), 240)
                        self.assertEqual(UsdGeom.GetStageMetersPerUnit(stage), 1)
                        sphere = UsdGeom.Sphere.Get(stage, "/World/ShotBall")
                        self.assertEqual(sphere.ComputeVisibility(360), "inherited")
                        get = sphere.GetPrim().GetAttribute
                        info = json.loads(get("dimple:physics").Get())
                        self.assertEqual(info["source_sha256"], report["source_sha256"])
                        self.assertEqual(info["engine"], "arc-lab/materials-v2")
                        self.assertEqual(info["engine"], report["engine"])
                        self.assertEqual(info["aero_source"], report["aero_source"])
                        self.assertEqual(info["summary"], entry["summary"])
                        radius = info["properties"]["ball"]["radiusM"]
                        self.assertEqual(radius, sphere.GetRadiusAttr().Get())
                        path = get("xformOp:translate")
                        self.assertEqual(
                            len(path.GetTimeSamples()), entry["verified_keys"]
                        )
                        origin = np.asarray(path.Get(324))
                        self.assertAlmostEqual(origin[2], radius)
                        np.testing.assert_allclose(path.Get(0), origin)
                        for event in entry["events"]:
                            key = np.asarray(path.Get(324 + 240 * event["time"]))
                            np.testing.assert_allclose(
                                key,
                                origin + np.array(event["position"]) * [1, -1, 1],
                                atol=1e-9,
                                rtol=0,
                            )
                        barrier = any(e["kind"] == "barrier" for e in entry["events"])
                        self.assertEqual(barrier, venue in ("Home", "Bay"))
        self.assertEqual(preflight(source), receipt)
