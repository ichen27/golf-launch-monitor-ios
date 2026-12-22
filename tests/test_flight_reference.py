import os
import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import numpy as np

from vision import flight_reference as ref


class FlightReferenceTests(unittest.TestCase):
    def test_reject_aliased_roots_and_mismatched_pixels(self):
        with TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            folder = root / "divot"
            folder.mkdir()
            alias = root / "alias"
            alias.symlink_to(folder, target_is_directory=True)
            with self.assertRaisesRegex(ValueError, "direct reference"):
                ref.reference(alias, root)
            image = folder / "322.png"
            image.write_bytes(b"raw")
            expected = ref.fingerprint(root, [image])
            with (
                patch.object(ref, "validate"),
                patch.dict(ref.REFERENCE_PASSES, divot=expected),
            ):
                self.assertEqual(ref._audit(root, "rig"), folder)
                image.write_bytes(b"review")
                with self.assertRaisesRegex(ValueError, "Wrong Fairway"):
                    ref._audit(root, "rig")
                image.unlink()
                image.symlink_to(root / "real.png")
                (root / "real.png").write_bytes(b"raw")
                with self.assertRaisesRegex(ValueError, "indirect"):
                    ref._audit(root, "rig")

    def test_native_matrix_undoes_portrait(self):
        camera = dict(width=540, height=960, matrix=np.eye(3).tolist())
        native = ref._native("Behind", camera)
        self.assertEqual((native["width"], native["height"]), (960, 540))
        np.testing.assert_array_equal(
            native["matrix"], [[0, -1, 0], [1, 0, 0], [0, 0, 1]]
        )
        self.assertEqual(np.linalg.det(native["matrix"]), 1)
        self.assertIs(ref._native("Lead", native), native)
        with self.assertRaises(ValueError):
            ref._native("Behind", native)

    @unittest.skipUnless(find_spec("cv2"), "Requires OpenCV")
    def test_portrait_pixels_and_only_integer_samples(self):
        portrait = np.zeros((960, 540), dtype=np.uint8)
        portrait[380, 54] = 171
        with patch("cv2.imread", return_value=portrait) as read:
            frames = ref._images(Path("source"), "Behind")
        self.assertEqual(
            [call.args[0] for call in read.call_args_list],
            [f"source/{t}.png" for t in range(322, 349)],
        )
        self.assertEqual(frames.shape, (27, 540, 960))
        self.assertTrue((frames[:, 539 - 54, 380] == 171).all())

    def test_score_coordinates_use_ground_origin_and_up_last(self):
        arc = dict(
            fps=240,
            impact=324,
            position_axes=["forward", "right", "up"],
            velocity_mps=[40, 13, -1],
            positions_m=[[0, 0, 0]] * 325 + [[1, -0.1, 0.3]] * 24,
        )
        truth = ref._truth(arc)
        np.testing.assert_array_equal(truth["velocity"], [40, -1, 13])
        self.assertEqual(truth["positions"].shape, (27, 3))
        np.testing.assert_allclose(truth["positions"][2], [0, 0, 0.021335])
        np.testing.assert_allclose(truth["positions"][3], [1, -0.1, 0.321335])

    @unittest.skipUnless(
        os.environ.get("COUPLED_SCENES") and find_spec("pxr") and find_spec("cv2"),
        "Requires the coupled release, original divot pass, OpenUSD and OpenCV",
    )
    def test_native_trajectory_agrees_with_usd(self):
        from pxr import Usd

        from vision.venue_replay import project

        scenes = Path(os.environ["COUPLED_SCENES"])
        frames = scenes.parent / "Frames"
        if not (frames / "divot").is_dir():
            self.skipTest("Private reference frames are unavailable")
        cases = ref.reference(scenes, frames)
        stage = Usd.Stage.Open(str(scenes / "Fairway/Views.usda"))
        attr = stage.GetPrimAtPath("/World/ShotBall").GetAttribute("xformOp:translate")
        xyz = np.array([attr.Get(i) for i in range(322, 349)])
        for view, count in (("behind", 24), ("trail", 24), ("lead", 8)):
            camera, ticks, images, truth = cases[view]
            self.assertEqual(images.shape, (27, 540, 960))
            self.assertEqual(images.dtype, np.uint8)
            np.testing.assert_array_equal(ticks, np.arange(-2, 25))
            np.testing.assert_allclose(
                truth["positions"], (xyz - xyz[0] * [1, 1, 0]) * [1, -1, 1], atol=1e-9
            )
            size = (540, 960) if view == "behind" else (960, 540)
            pixels, _, inside = project(stage, view.title(), xyz, size)
            if view == "behind":
                pixels = pixels[:, [1, 0]] * [1, -1] + [0, 539]
            rays = (truth["positions"] - camera["eye"]) @ np.array(camera["matrix"]).T
            native = [479.5, 269.5] + rays[:, :2] / rays[:, 2:] * [1, -1] * camera[
                "focal"
            ]
            np.testing.assert_allclose(native, pixels, rtol=0, atol=1e-5)
            self.assertEqual(inside[ticks > 0].sum(), count)
