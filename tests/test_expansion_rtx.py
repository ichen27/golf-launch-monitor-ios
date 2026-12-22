import hashlib
import json
import os
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from vision import expansion_report, expansion_rtx
from vision.flight_optics import REST, project


class RenderTests(unittest.TestCase):
    def test_fractional_screen_contact_in_stage_coordinates(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            anchor = np.array([0.2, -0.8, 0.021335])
            positions = np.tile(anchor, (500, 1))
            positions[325:] = anchor + [1, -0.1, 0.3]
            positions[326:] = anchor + [0.9, -0.11, 0.31]
            hit = dict(tick=325.2, position_m=(anchor + [1.05, -0.1, 0.3]).tolist())
            data = dict(contacts=[hit], positions_m=positions.tolist())
            (root / "iron_a-Bay.json").write_text(json.dumps(data))
            at, tick, room = expansion_rtx.motion(root, "Bay", "iron_a", anchor)
            self.assertEqual(room, data)
            self.assertAlmostEqual(tick, 1.2)
            np.testing.assert_allclose(at(325.2), hit["position_m"])
            np.testing.assert_allclose(at(325.6), anchor + [0.975, -0.105, 0.305])

    def test_gallery_verifies_all_four_training_manifests_before_export(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            hashes = []
            for venue in ("Fairway", "Range", "Home", "Bay"):
                path = root / venue / "complete.json"
                path.parent.mkdir()
                path.write_text(venue)
                hashes.append(hashlib.sha256(path.read_bytes()).hexdigest())
            (root / "renders.json").write_text(
                json.dumps(dict(manifests=sorted(hashes)))
            )
            (root / "Range" / "complete.json").write_text("changed")
            with self.assertRaisesRegex(ValueError, "exact training captures"):
                expansion_report.images(root, root / "frames", root)
            self.assertFalse((root / "frames").exists())

    def test_lighting_coverage(self):
        levels = expansion_rtx.LIGHTS
        self.assertEqual(len(levels), len(expansion_rtx.IDS))
        for i in range(len(levels)):
            self.assertEqual(
                {levels[(i + j) % len(levels)] for j in range(4)},
                set(expansion_rtx.LEVELS),
            )

    @unittest.skipUnless(
        os.getenv("EXPANSION_PACKAGE"), "Requires private USD expansion"
    )
    def test_complete_stages_agree_with_training_pixels(self):
        from pxr import Usd, UsdGeom

        folder = Path(os.environ["EXPANSION_PACKAGE"])
        _, _, shots, cameras = expansion_rtx.inputs(folder)
        for venue in expansion_rtx.omni_eval.VENUES:
            stage = Usd.Stage.CreateInMemory()
            state = expansion_rtx.setup(stage, folder / "Release", venue, cameras)
            for row in shots:
                model, pose, center, _, hit = expansion_rtx.delivery(
                    stage, folder, venue, row, state
                )
                self.assertEqual(hit is not None, venue in ("Home", "Bay"))
                for t in (322.0, 323.92, 324.0, 324.08, 327.0, 348.0):
                    pose(t)
                    pos = np.asarray(state[0].Get())
                    np.testing.assert_allclose(
                        (pos - state[1]) * expansion_rtx.SIGN + REST,
                        center(t),
                        atol=1e-7,
                    )
                    for view in expansion_rtx.VIEWS:
                        pixel = project(cameras[view], center(t))[:2]
                        cam = UsdGeom.Camera.Get(
                            stage, "/World/" + view.title()
                        ).GetCamera(0)
                        frustum = cam.frustum
                        xyzw = (
                            np.r_[pos, 1.0]
                            @ np.asarray(frustum.ComputeViewMatrix())
                            @ np.asarray(frustum.ComputeProjectionMatrix())
                        )
                        uv = xyzw[:2] / xyzw[3] * [480, -270] + [479.5, 269.5]
                        if (
                            xyzw[3] > 0
                            and np.all(pixel >= 0)
                            and np.all(pixel < [960, 540])
                        ):
                            np.testing.assert_allclose(pixel, uv, atol=0.001, rtol=0)
                model.MakeInvisible()


class PairedTests(unittest.TestCase):
    def test_identical_input_required_even_when_attempt_counts_match(self):
        source = [dict(id=1, view="trail", luma_sha256="a")]
        detail = [
            dict(
                id=1,
                view="trail",
                result="noFit",
                arm="day",
                observations=0,
                reviewed=0,
                hits=0,
            )
        ]
        panel = dict(matches="m", centers="c", attempts=1, unfilmed=0)
        one = source, panel, detail
        self.assertEqual(
            expansion_report.paired(one, one)["all"]["common"][0]["attempts"], 0
        )
        with self.assertRaisesRegex(ValueError, "windows"):
            expansion_report.paired(
                one, ([dict(source[0], luma_sha256="b")], panel, detail)
            )
        with self.assertRaisesRegex(ValueError, "reference"):
            expansion_report.paired(one, (source, dict(panel, matches="bad"), detail))


class DiagnosticTests(unittest.TestCase):
    def test_review_replaces_pixels_and_never_invents_size_or_monitor_data(self):
        from vision.flight_bearings import requests

        event = dict(
            id=7,
            view="lead",
            pts=list(range(-500, 6250, 250)),
            input=dict(id="7", observations=[[0.05, 100, 100, 18, 0.9]], height=0.9),
        )
        mark = dict(
            sim_index=7, angle="Lead", after_marker_frames=6, x_960=415, y_540=337
        )
        request = requests([event], [mark])[7]
        self.assertEqual(request["observations"], [[0.025, 415, 337, 0, 1]])
        self.assertEqual(request["height"], 0.9)
        self.assertEqual(event["input"]["observations"][0][3], 18)
        for invalid in (
            [mark, mark],
            [dict(mark, angle="Trail")],
            [dict(mark, after_marker_frames=0)],
        ):
            with self.assertRaisesRegex(ValueError, "centre"):
                requests([event], invalid)
