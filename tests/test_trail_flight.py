"""Independent RGB strike tests. No labels, model assets or codecs required."""

import unittest

import numpy as np

from vision.trail_flight import track

ORANGE = (230, 76, 31)
WHITE = (235, 235, 235)
ORIGIN = (100, 196)
SPARE = (167, 171)
DEPART = 8


def clip(color=ORANGE, motion=(4, -24), *, streak=None, radius=(5, 10), offset=0):
    film = np.full((20, 220, 220, 3), 105, np.uint8)
    j, i = np.ogrid[:220, :220]

    def draw(frame, center, mark, radii):
        x, y = center
        frame[((i - x) / radii[0]) ** 2 + ((j - y) / radii[1]) ** 2 <= 1] = mark

    for t, frame in enumerate(film):
        draw(frame, SPARE, WHITE, (7, 7))
        if t < DEPART:
            draw(frame, ORIGIN, color, (7, 7))
        elif motion:
            center = np.add(ORIGIN, np.multiply(motion, t - DEPART + 1))
            center[0] += offset
            draw(frame, center, streak or color, radius)
    return film


def check(film):
    return track(iter(film), {"arm": ORIGIN})["arm"]


class TrailFlightTests(unittest.TestCase):
    def test_slow_overlap_has_measured_centres(self):
        film = clip(motion=(1, -4), radius=(6, 6))
        r = track(film, {"a": ORIGIN}, slow=True)["a"]
        self.assertEqual(r["reason"], "compact_orange_path")
        self.assertEqual(r["frame"], DEPART)
        self.assertGreaterEqual(len(r["path"]), 4)
        for tick, u, v in r["path"]:
            self.assertAlmostEqual(u, ORIGIN[0] + tick - DEPART + 1)
            self.assertAlmostEqual(v, ORIGIN[1] - 4 * (tick - DEPART + 1))

    def test_no_slow_call_for_loss_or_sideways_motion(self):
        for motion in (None, (4, 0), (0, 4), (0, -1)):
            r = track(clip(motion=motion, radius=(6, 6)), {"a": ORIGIN}, slow=True)["a"]
            self.assertIsNone(r["frame"])

    def test_color_survives_low_luminance_and_bright_glare(self):
        # Low-contrast orange streak against gray, covered by a white club
        # at address. Its departure is invisible to a loss of brightness.
        film = clip(streak=(145, 90, 80))
        film[DEPART:, 189:204, 93:108] = WHITE
        answer = check(film[2:])
        self.assertEqual(answer["frame"], DEPART - 2)
        self.assertGreaterEqual(len(answer["path"]), 3)
        for tick, x, y in answer["path"]:
            expected = np.add(ORIGIN, np.multiply((4, -24), tick + 3 - DEPART))
            np.testing.assert_allclose([x, y], expected, atol=0.5)

    def test_one_stream_independent_addresses_and_writable_buffer(self):
        def decode():
            buffer = np.empty((220, 220, 3), np.uint8)
            for frame in clip(WHITE):
                buffer[:] = frame
                yield buffer

        arms = {"a": ORIGIN, "b": ORIGIN, "near": [102, 194], "c": SPARE, "d": None}
        answer = track(decode(), arms)
        self.assertEqual(answer["a"]["frame"], DEPART)
        self.assertEqual(answer["near"]["frame"], DEPART)
        self.assertEqual(answer["a"], answer["b"])
        self.assertIsNot(answer["a"]["path"], answer["b"]["path"])
        self.assertIsNone(answer["c"]["frame"])
        self.assertEqual(answer["d"]["reason"], "no_address")

    def test_no_interpolation_or_short_paths(self):
        film = clip()
        film[DEPART + 2] = 105
        result = check(film)
        ticks = [tick for tick, x, y in result["path"]]
        self.assertIn(DEPART + 1, ticks)
        self.assertIn(DEPART + 3, ticks)
        self.assertNotIn(DEPART + 2, ticks)
        film[DEPART + 3 :] = 105
        self.assertIsNone(check(film)["frame"])

    def test_absence_occlusion_and_unrelated_motion(self):
        occluded = clip()
        occluded[DEPART + 3 :] = occluded[0]
        for name, film in {
            "occlusion": occluded,
            "removal": clip(motion=None),
            "wrong start": clip(offset=28),
            "pickup": clip(motion=(0, -4)),
            "rolling": clip(motion=(18, 0)),
            "club": clip(streak=WHITE),
            "shaft": clip(WHITE, radius=(2, 10)),
        }.items():
            with self.subTest(name=name):
                self.assertIsNone(check(film)["frame"])

    def test_wide_motion_blur(self):
        self.assertEqual(check(clip(motion=(0, -44), radius=(17, 22)))["frame"], DEPART)

    def test_context_and_input_validation(self):
        self.assertEqual(check(clip()[:11])["reason"], "insufficient_frames")
        self.assertEqual(
            track(clip(), {"a": [-1, 1]})["a"]["reason"], "invalid_address"
        )
        with self.assertRaises(ValueError):
            track([], {"bad": [np.nan, 1]})
        with self.assertRaises(ValueError):
            check(clip()[:, :, :, 0])
        with self.assertRaises(ValueError):
            check(clip().astype(np.float32))
        with self.assertRaises(ValueError):
            check([clip()[0], clip()[0, 1:]])


if __name__ == "__main__":
    unittest.main()
