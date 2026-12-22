"""Keep visualization time, coordinates and source trust separate from dynamics."""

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
                        self.assertEqual(info["engine"], report["engine"])
                        self.assertEqual(info["summary"], entry["summary"])
                        radius = info["properties"]["ball"]["radiusM"]
                        self.assertEqual(radius, sphere.GetRadiusAttr().Get())
                        path = get("xformOp:translate")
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
