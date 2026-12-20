"""Simulator checks for source aspect, fabric clearance and extra ball geometry."""

import math
import struct
import unittest
from itertools import combinations

import numpy as np

from vision import shared_bay as bay
from vision.matched_camera import project
from vision.range_views import cameras
from vision.swing_stage import BALL_RADIUS


class SharedBayTests(unittest.TestCase):
    def test_projected_range_has_native_aspect(self):
        with bay.COURSE.open("rb") as frame:
            self.assertEqual(frame.read(8), b"\x89PNG\r\n\x1a\n")
            frame.seek(16)
            width, height = struct.unpack(">II", frame.read(8))
        self.assertAlmostEqual(bay.WIDTH / bay.HEIGHT, width / height)

    def test_impact_screen_fits_its_frame(self):
        lower = bay.screen_point(0, 0)
        upper = bay.screen_point(1, 1)
        self.assertAlmostEqual(upper[0] - lower[0], bay.WIDTH)
        self.assertAlmostEqual(upper[2] - lower[2], bay.HEIGHT)
        self.assertGreater(lower[2], bay.FLOOR_Z)
        self.assertLess(upper[2], 3.0)
        for u in np.linspace(0, 1, 25):
            edge = [bay.screen_point(u, v)[1] for v in (0, 1)]
            np.testing.assert_allclose(edge, bay.SCREEN_Y)
            for v in np.linspace(0, 1, 12):
                self.assertLess(bay.screen_point(u, v)[1], 3.45)

    def test_spares_are_separate_and_in_view(self):
        locations = ((0, 0), *bay.SPARES)
        self.assertEqual(len(locations), 4)
        for a, b in combinations(locations, 2):
            self.assertGreater(math.dist(a, b), 2 * BALL_RADIUS)
        # Blender X points right and Y downrange. Dimple stores downrange first.
        centers = np.array([[y, x, bay.FLOOR_Z + BALL_RADIUS] for x, y in locations])
        for name, cam in cameras().items():
            with self.subTest(view=name):
                uv = project(cam, centers)
                self.assertTrue((uv > 16).all())
                self.assertTrue(
                    (uv < np.array([cam["width"], cam["height"]]) - 16).all()
                )
                self.assertGreater(np.linalg.norm(uv[1:] - uv[0], axis=1).min(), 100)
