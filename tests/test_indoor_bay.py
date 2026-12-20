"""Check indoor study geometry separately from the optional rasterizer."""

import unittest
from importlib.util import find_spec

import numpy as np

from vision.indoor_bay import R, _station, render
from vision.matched_camera import project


class CameraTests(unittest.TestCase):
    def test_metric_ball_and_distinct_views(self):
        self.assertAlmostEqual(2 * R, 0.04267)
        rng = np.random.default_rng(19)
        for view in ("behind", "trail", "lead"):
            points = []
            for _ in range(30):
                c = _station(view, rng)
                eye = c["eye"]
                if view == "lead":
                    self.assertGreater(eye[0], 0)
                    self.assertAlmostEqual(np.degrees(np.arctan2(eye[2], eye[1])), 58)
                elif view == "trail":
                    self.assertGreater(eye[1], 0)
                    self.assertLess(eye[0], -1.5)
                else:
                    self.assertLess(eye[1], 0)
                    self.assertLess(eye[0], -2)
                right = c["matrix"][0]
                ball = np.array([0, 0, R])
                center = project(c, ball)
                diameter = np.linalg.norm(
                    project(c, ball - R * right) - project(c, ball + R * right)
                )
                self.assertLess(6, diameter)
                self.assertGreater(24, diameter)
                self.assertTrue((center >= 20).all())
                self.assertTrue((center < [c["width"] - 20, c["height"] - 20]).all())
                points.append(center)
            self.assertTrue((np.ptp(points, axis=0) > 25).all())

    def test_unknown_view(self):
        with self.assertRaises(ValueError):
            _station("unknown", np.random.default_rng(21))


@unittest.skipUnless(find_spec("cv2"), "Optional OpenCV study renderer")
class IndoorTests(unittest.TestCase):
    def test_stress_pairs_preserve_projection(self):
        for view in ("behind", "trail", "lead"):
            shape = (960, 540, 3) if view == "behind" else (540, 960, 3)
            clean, point = render(view, 5, False)
            scene, hard_point = render(view, 5)
            self.assertEqual(scene.shape, shape)
            self.assertEqual(scene.dtype, np.uint8)
            self.assertEqual(point, hard_point)
            self.assertFalse(np.array_equal(clean, scene))
            self.assertIsNotNone(point)
            np.testing.assert_array_equal(scene, render(view, 5)[0])

    def test_no_target_keeps_other_objects(self):
        # The no-target control removes the active ball and its shadow only.
        scene, xy = render("trail", 8)
        control, missing = render("trail", 8, present=False)
        self.assertIsNone(missing)
        x, y = xy
        v, u = np.where((control != scene).any(axis=-1))
        self.assertGreater(len(u), 5)
        self.assertLess(np.max(np.hypot(x - u, y - v)), 55)

    def test_color_and_impact_window(self):
        def color(seed):
            pixels, (x, y) = render("trail", seed, False)
            return pixels[round(y), round(x)].astype(float)

        white, orange, yellow = map(color, (5, 2, 10))
        self.assertLess(np.ptp(white), 45)
        self.assertGreater(orange[0] - orange[1], 60)
        self.assertGreater(yellow[1] - yellow[2], 70)
        before = render("lead", 10, seconds=-0.01)[1]
        at = render("lead", 10, seconds=0)[1]
        after = render("lead", 10, seconds=0.005)[1]
        self.assertEqual(before, at)
        self.assertGreater(after[0] - at[0], 30)
        with self.assertRaises(ValueError):
            render("lead", 10, seconds=0.1)


if __name__ == "__main__":
    unittest.main()
