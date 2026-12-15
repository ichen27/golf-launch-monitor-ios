import importlib.util
import json
import unittest
from unittest.mock import patch

import numpy as np

from flight import RADIUS
from vision.dual_clip import _verify_movie, inputs, read_take, window
from vision.dual_data import setup
from vision.whole_swing import placement


def example(portrait=True):
    camera = (
        placement("hands", True)
        if portrait
        else placement("control", False, 1.86, 0.89, -16)
    )
    up = camera.matrix[:, 2]
    mount = "portrait" if portrait else "landscape"
    ball = (camera.project([0, 0, RADIUS])[:2] + 0.5) / 2 - 0.5
    x, y = ball
    d = dict(
        capture=dict(
            fps=240, width=1920, height=1080, exposure=0.001, camera="fixture"
        ),
        clock=dict(seconds=(np.arange(120) / 240).tolist()),
        club="7 iron",
        teeMM=0,
        lensCM=90 if portrait else 89,
        focalPixels=camera.focal,
        mount=mount,
        viewpoint="trailArm" if portrait else "rear",
        upRaw=[-up[1], up[0], up[2]] if portrait else up.tolist(),
        alignment=dict(ballRaw=dict(x=y, y=539 - x) if portrait else dict(x=x, y=y)),
    )
    cal = dict(
        camera="fixture",
        fps=240,
        focalPixels=camera.focal,
        mount=mount,
        displaySize=[camera.width, camera.height],
        timing=dict(
            scanAxis="-x" if portrait else "+y", scanSeconds=0.003, splitDifferenceUs=1
        ),
        alignment=dict(
            eyeMeters=camera.eye.tolist(),
            rotation=camera.matrix.tolist(),
            fitRmsPx=0,
            checkRmsPx=0,
            checkLineDeg=0,
        ),
    )
    return d, cal, ball


class ImpactTakeTests(unittest.TestCase):
    def test_timebase(self):
        t = np.arange(192) / 240
        self.assertEqual(window(t, 0.25), 54)
        # A lost frame before the relevant window shifts indices only.
        self.assertEqual(window(np.delete(t, 18), 0.25), 53)
        for t_bad in (
            np.delete(t, 55),
            np.delete(t, 69),
            t * 1.03,
            np.r_[t, t[-1]],
            t + 0.5,
        ):
            with self.assertRaises(ValueError):
                window(t_bad, 0.25)
        for impact in (0, np.nan, t[-1]):
            with self.assertRaises(ValueError):
                window(t, impact)

    @patch("vision.dual_clip.subprocess.check_output")
    def test_validate_movie_orientation_and_pts(self, probe):
        t = np.arange(20) / 240
        probe.return_value = json.dumps(
            dict(
                streams=[
                    dict(width=1920, height=1080, side_data_list=[dict(rotation=-90)])
                ],
                frames=[dict(best_effort_timestamp_time=str(x + 1)) for x in t],
            )
        )
        _verify_movie("swing.mov", t, True)
        for times, portrait in [(t, False), (t[:-1], True), (np.roll(t, 1), True)]:
            with self.assertRaises(ValueError):
                _verify_movie("swing.mov", times, portrait)

    def test_recover_address_in_both_views(self):
        for p in (False, True):
            d, cal, ball = example(p)
            for club, expected in (
                ("7 iron", "7i"),
                ("3 wood", "3W"),
                ("SW 54°", "54°"),
                ("GW 50°", "GW"),
            ):
                m = inputs(dict(d, club=club, configuredReadoutSeconds=0), cal)
                self.assertEqual(m["mode"], "portrait" if p else "horizontal")
                self.assertEqual(m["station"], "trailArm" if p else "rear")
                self.assertEqual(m["club"], expected)
                np.testing.assert_allclose(np.add(m["offset"], m["address"]), ball)
                self.assertEqual(m["scan"], 0.003)
            driver = inputs(dict(d, club="Driver", teeMM=35, alignment=None), cal)
            self.assertLess(np.add(driver["offset"], driver["address"])[1], ball[1])

    def test_training_geometry_with_yaw_jitter(self):
        rng = np.random.default_rng(889)
        for mode in ("portrait", "horizontal"):
            portrait = mode == "portrait"
            d, cal, _ = example(portrait)
            d.pop("alignment")
            for _ in range(40):
                cam = setup(mode, rng, 0.003)
                up = cam.matrix[:, 2]
                d["upRaw"] = [-up[1], up[0], up[2]] if portrait else up.tolist()
                cal["alignment"].update(
                    eyeMeters=cam.eye.tolist(), rotation=cam.matrix.tolist()
                )
                result = inputs(d, cal)
                np.testing.assert_allclose(
                    np.add(result["offset"], result["address"]),
                    cam.project([0, 0, RADIUS])[:2],
                )

    def test_rejects_face_on_even_when_relabelled(self):
        d, cal, _ = example()
        for label in ("faceOn", None):
            with self.assertRaises(ValueError):
                inputs(dict(d, viewpoint=label), cal)
        no_view = dict(d)
        no_view.pop("viewpoint")
        with self.assertRaises(ValueError):
            inputs(no_view, cal)
        d.pop("alignment")
        for view in ("side", "ball", "rear"):
            wrong = placement(view, True)
            cal["alignment"].update(
                eyeMeters=wrong.eye.tolist(), rotation=wrong.matrix.tolist()
            )
            with self.assertRaisesRegex(ValueError, "station"):
                inputs(d, cal)

    def test_invalid_conditions(self):
        d, cal, _ = example()
        for overrides in (
            dict(upRaw=[0, 1, 0]),
            dict(viewpoint="rear"),
            dict(teeMM=20),
            dict(club="9 hybrid"),
            dict(focalPixels=500),
            dict(capture=dict(d["capture"], fps=120)),
            dict(alignment=dict(ballRaw=dict(x=0, y=0))),
        ):
            with self.assertRaises(ValueError):
                inputs(dict(d, **overrides), cal)
        for bad in (
            dict(mount="landscape"),
            dict(camera="different"),
            dict(timing=dict(cal["timing"], scanSeconds=-0.003)),
            dict(alignment=dict(cal["alignment"], checkLineDeg=2)),
        ):
            with self.assertRaises(ValueError):
                inputs(d, dict(cal, **bad))

    @unittest.skipUnless(importlib.util.find_spec("cv2"), "OpenCV is optional")
    @patch("vision.dual_clip.sensor_frames")
    @patch("vision.dual_clip._verify_movie")
    @patch("vision.dual_clip.read_metadata")
    def test_orient_exactly_once(self, metadata, probe, frames):
        for p in (False, True):
            d, cal, _ = example(p)
            metadata.return_value = d
            # Ramps increasing to the right of the displayed image.
            row = np.arange(1080)[::-1, None] if p else np.arange(1920)[None, :]
            bgr = np.broadcast_to(
                (row // 8).astype(np.uint8)[:, :, None], (1080, 1920, 3)
            ).copy()
            frames.return_value = [bgr] * 16
            m, stack = read_take("take", cal, 0.25)
            self.assertEqual(stack.dtype, np.uint8)
            self.assertEqual(stack.shape, (16, 192, 464))
            self.assertEqual(frames.call_args.args[-2:], (54, 16))
            np.testing.assert_array_equal(
                stack[0, 0], (np.arange(464) + m["offset"][0]) // 4
            )
            np.testing.assert_array_equal(stack[0, 0], stack[-1, -1])
