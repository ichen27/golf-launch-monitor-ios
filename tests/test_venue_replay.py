import os
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision.venue_replay import (
    FINISH,
    IMPACT,
    project,
    series,
    sphere,
    trace,
    unobstructed,
)


class ReplayTests(unittest.TestCase):
    def test_subpixel_ball_keeps_coverage_local_and_fades_with_distance(self):
        light = []
        for radius in (0.9, 0.25):
            frame = np.zeros((20, 20, 3), dtype=np.uint8)
            sphere(frame, (10.0, 10.0), radius, "Fairway")
            self.assertFalse(frame[:9].any())
            self.assertFalse(frame[:, 12:].any())
            light.append(frame.sum())
        self.assertGreater(light[0], light[1])
        self.assertGreater(light[1], 0)

    @unittest.skipUnless(find_spec("cv2"), "Requires OpenCV")
    def test_tracer_does_not_bridge_occlusion(self):
        frame = np.zeros((30, 70, 3), dtype=np.uint8)
        xy = np.zeros((IMPACT + 5, 2))
        xy[-5:] = [[5, 15], [15, 15], [31, 15], [45, 15], [55, 15]]
        visible = np.ones(len(xy), dtype=bool)
        visible[-3] = False
        trace(frame, xy, visible, IMPACT + 4, False)
        self.assertTrue(frame[:, :20].any())
        self.assertTrue(frame[:, 40:].any())
        self.assertFalse(frame[:, 25:35].any())

    @unittest.skipUnless(
        os.environ.get("COUPLED_SCENES") and find_spec("pxr"),
        "Requires the private coupled release and OpenUSD",
    )
    def test_fixed_behind_sees_outdoor_landing(self):
        from pxr import Usd

        root = Path(os.environ["COUPLED_SCENES"])
        for venue, landing in (("Range", 1190), ("Fairway", 1160)):
            with self.subTest(venue=venue):
                stage = Usd.Stage.Open(str(root / venue / "Views.usda"))
                path = np.asarray(series(root, stage, venue)["positions_m"])
                _, radii, inside = project(stage, "Behind", path, (540, 960))
                self.assertTrue(inside[IMPACT : landing + 1].all())
                self.assertLess(radii[landing], 0.5)
                self.assertLessEqual(path[landing, 2], path[landing - 1, 2])
                self.assertGreater(path[landing + 1, 2], path[landing, 2])
                # The raised range turf masks the centre for three ticks.
                # It must reappear on the first bounce without moving the camera.
                visible = unobstructed(stage, "Behind", path[FINISH + 1 : landing + 6])
                hidden = np.flatnonzero(~visible) + FINISH + 1
                expected = [1190, 1191, 1192] if venue == "Range" else []
                np.testing.assert_array_equal(hidden, expected)
