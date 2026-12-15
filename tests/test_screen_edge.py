import unittest
from importlib.util import find_spec
from unittest.mock import patch

import numpy as np

from vision.burst_replay import replay
from vision.readout_profile import READOUTS, profile
from vision.screen_check import geometry, heading, neutral_camera, score
from vision.screen_edge import propose_screen


def camera():
    pitch = np.deg2rad(20)
    return neutral_camera(700, [0, np.cos(pitch), -np.sin(pitch)], 0.9, 0.001)


@unittest.skipUnless(find_spec("cv2"), "Requires vision dependencies")
class ScreenTest(unittest.TestCase):
    def test_hem_excludes_projection_and_foreground(self):
        im = np.full((540, 960, 3), 33, np.uint8)
        im[:230, 105:903] = 105
        im[:224, 105:903] = 242
        im[:, 415:462] = 0
        im[335:475] = 213
        for frame in (im, np.repeat(np.repeat(im, 2, axis=0), 2, axis=1)):
            edge = propose_screen(frame, [500, 315])
            np.testing.assert_allclose(np.array(edge)[:, 1], 230, atol=2)
            np.testing.assert_allclose(
                heading(frame, camera(), [500, 315]), camera().rotation[0], atol=1e-5
            )

    def test_weak_competing_foreground_and_bad_inputs_abstain(self):
        im = np.zeros((540, 960, 3), np.uint8)
        self.assertIsNone(heading(im, camera(), [450, 411]))
        im[:310] = 172
        self.assertIsNone(heading(im, camera(), [400, 300]))
        im[180:230] = 0
        with self.assertRaisesRegex(ValueError, "Competing"):
            propose_screen(im, [400, 410])
        for img, center in [(im, [np.nan, 0]), (im, [-1, 20]), (im[:290], [50, 70])]:
            with self.assertRaises(ValueError):
                propose_screen(img, center)

    def test_oblique_heading(self):
        im = np.full((540, 960, 3), 20, np.uint8)
        y, x = np.indices(im.shape[:2])
        im[y < 210 + x * 0.08] = 190
        cam = camera()
        expected = cam.transverse((0, 210), (900, 282))[0]
        direction = heading(im, cam, [420, 360])
        np.testing.assert_allclose(direction, expected, atol=0.004)

    def test_no_track_stays_a_no_read(self):
        with patch("vision.burst_replay.observe", return_value=(None, [], [], [])):
            self.assertIsNone(
                replay(None, None, camera(), [450, 350], None, 0, profile_readout=True)
            )


class ScreenStudyTest(unittest.TestCase):
    def test_sign_is_retained_and_profile_cannot_change_camera(self):
        cam = camera()
        with patch(
            "vision.readout_profile.estimate",
            side_effect=lambda c, *args: c.readout if c.readout else None,
        ):
            results = profile(cam, [440, 340], [], [])
        self.assertEqual(cam.readout, 0.001)
        self.assertEqual(len(READOUTS), 19)
        self.assertAlmostEqual(results[0]["launch"], -1 / 240)
        self.assertIsNone(results[9]["launch"])
        self.assertAlmostEqual(results[-1]["ms"], 1000 / 240)
        with self.assertRaises(ValueError):
            neutral_camera(700, [0, 0, 1], 0.9, 0)

    def test_known_heading_and_misses(self):
        cfg = dict(eye=[-2.1, 0.5, 0.9], aim=[0.6, 0.1, 0.4], focal=700)
        cam = geometry(cfg)
        settings = {n: {"camera": cfg} for n in "ab"}
        labels = {n: {"environment": "indoor", "group": "foam"} for n in settings}
        angle = np.deg2rad(-1.2)
        vec = cam.matrix @ [np.cos(angle), np.sin(angle), 0]
        report = score({"a": None, "b": vec}, settings, labels)["indoor_foam"]
        self.assertEqual(
            (report["clips"], report["reads"], report["within_1_5"]), (2, 1, 1)
        )
        self.assertAlmostEqual(report["mean_deg"], 1.2)
        for bad in (
            {"a": None},
            {"a": None, "b": [0, 0, 0]},
            {"a": None, "b": cam.matrix[:, 2]},
        ):
            with self.assertRaises(ValueError):
                score(bad, settings, labels)
