import unittest
from importlib.util import find_spec
from types import SimpleNamespace
from unittest.mock import MagicMock

import numpy as np

from flight import RADIUS
from vision.scene import Camera
from vision.trail_scene import render


class TrailSceneTests(unittest.TestCase):
    def test_bursts_have_separate_seeds_and_both_clubs(self):
        renderer = SimpleNamespace(detailed=True, size=(960, 540))
        seeds = set()
        for split in ("train", "dev", "test"):
            for i in (0, 1, 24, 25, 9999):
                fov, tilt, x, y, _, t = render(i, renderer, split)
                self.assertNotIn(t["seed"], seeds)
                seeds.add(t["seed"])
                self.assertEqual(t["club"], "7i" if i % 2 else "Driver")
                self.assertEqual(t["miss"], i % 26 >= 24)
                self.assertEqual(t["shot"] == [0] * 5, t["miss"])
                self.assertLess(abs(t["impact"] * 240 - 34.5), 0.5)
                self.assertAlmostEqual(t["exposure"], 1 / 6000)
                self.assertAlmostEqual(tilt, 52.38, delta=3)
                self.assertAlmostEqual(t["yaw"], 19.12, delta=4)
                cam = Camera(
                    np.array(t["eye"]),
                    np.array(t["aim"]),
                    480 / np.tan(np.radians(fov / 2)),
                )
                self.assertTrue(np.all(np.abs(cam.eye - [-0.10, 0.75, 1.20]) <= 0.02))
                u, v, _ = cam.project([0, 0, RADIUS + t["tee"]])
                self.assertLessEqual(max(abs(u - x), abs(v - y)), 3)
                self.assertEqual(render(i, renderer, split)[-1], t)
        for index, split in [(-1, "test"), (10_000, "train"), (0, "unknown")]:
            with self.assertRaises(ValueError):
                render(index, renderer, split)

    @unittest.skipUnless(find_spec("cv2"), "requires vision dependencies")
    def test_stationary_ball_does_not_return_after_impact(self):
        def image(cam, swing, t, inside, seed, exposure, samples, marking):
            self.assertEqual(marking, 6)
            ball = swing.pose(t)[0]
            intensity = 200 if np.allclose(ball, swing.origin) else 50
            return np.full((540, 960, 3), intensity, np.uint8), None

        renderer = MagicMock(detailed=True, size=(960, 540))
        renderer.frame.side_effect = image
        for i in [0, 25]:
            _, _, _, _, stream, truth = render(i, renderer)
            present = []
            for frame in stream:
                self.assertEqual(frame.shape, (540, 960))
                self.assertEqual(frame.dtype, np.uint8)
                present.append(frame[0, 0] > 120)
            self.assertEqual(len(present), 60)
            self.assertTrue(all(present[:35]))
            self.assertEqual(present[35:], [truth["miss"]] * 25)
