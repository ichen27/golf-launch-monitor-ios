"""Check the comparison contract without building either engine."""

import json
import unittest
from pathlib import Path

import numpy as np
from capture_web import course
from cove_camera import CONTACT, COUNT, LAUNCH, RADIUS, REST, height, stills, timeline


class ComparisonTrack(unittest.TestCase):
    def setUp(self):
        self.frames = timeline()
        self.balls = np.array([p["ball"] for p in self.frames])

    def test_driver_clock_and_contacts(self):
        self.assertEqual(len(self.frames), 11 * 24)
        self.assertEqual((LAUNCH, CONTACT, REST), (36, 180, 240))
        self.assertAlmostEqual(self.balls[CONTACT, 2], 235.51135, places=4)
        np.testing.assert_allclose(self.balls[: LAUNCH + 1, 2], 0)
        self.assertTrue(np.all(np.diff(self.balls[LAUNCH : REST + 1, 2]) > 0))
        np.testing.assert_allclose(np.diff(self.balls[REST:], axis=0), 0)
        gap = self.balls[:, 1] - height(0, self.balls[:, 2]) - RADIUS
        self.assertGreaterEqual(min(gap), -1e-7)
        self.assertLess(gap[CONTACT], 1e-4)
        self.assertGreater(max(gap[CONTACT:]), 0.2)
        self.assertLess(gap[REST], 1e-4)

    def test_published_track(self):
        media = Path(__file__).resolve().parents[1] / "media"
        published = json.loads((media / "frames.json").read_text())
        for generated, saved in zip(self.frames, published, strict=True):
            for key in ("ball", "eye", "aim", "fov"):
                np.testing.assert_allclose(
                    generated[key], saved[key], atol=1e-7, rtol=0
                )

    def test_webgl_pose(self):
        view = course(self.frames[0])
        self.assertEqual(view["map"], "range")
        self.assertAlmostEqual(view["east"], 91.44)
        self.assertAlmostEqual(view["south"], 347.15 * 0.9144)
        self.assertAlmostEqual(view["height"], 2.68 * 0.9144)
        self.assertAlmostEqual(view["pitch"], -9.7)
        for pose in self.frames + stills():
            self.assertGreaterEqual(course(pose)["height"], 1.7)

    def test_camera_framing(self):
        for i, pose in enumerate(self.frames + stills()):
            eye, aim, ball = (np.array(pose[k]) for k in ("eye", "aim", "ball"))
            self.assertGreater(eye[1] - max(-9, height(eye[0], eye[2])), 0.6)
            if i >= COUNT + 1:  # Only the low tee still should contain the ball.
                continue
            d = aim - eye
            d /= np.linalg.norm(d)
            x = np.cross([0, 1, 0], d)
            x /= np.linalg.norm(x)
            y = np.cross(d, x)
            view = ball - eye
            half = np.dot(view, d) * np.tan(np.deg2rad(pose["fov"] / 2))
            self.assertGreater(half, 0)
            self.assertLess(abs(np.dot(view, x)) / (half * 16 / 9), 0.9)
            self.assertLess(abs(np.dot(view, y)) / half, 0.9)


if __name__ == "__main__":
    unittest.main()
