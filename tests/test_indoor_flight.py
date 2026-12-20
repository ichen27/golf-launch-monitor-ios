"""Exercise the optical trigger independently of the address classifier."""

import unittest

import numpy as np

from vision.indoor_flight import track

ORIGIN = (74, 170)
SPARE = (222, 148)
DEPART = 8


def mark(image, center, radii=(5, 5)):
    x, y = center
    j, i = np.ogrid[: image.shape[0], : image.shape[1]]
    image[((i - x) / radii[0]) ** 2 + ((j - y) / radii[1]) ** 2 <= 1] = 232


def clip(velocity=None, length=7, radii=(5, 5), offset=(0, 0)):
    frames = np.full((22, 200, 270), 89, np.uint8)
    for t, frame in enumerate(frames):
        mark(frame, SPARE)
        if t < DEPART:
            mark(frame, ORIGIN)
        elif velocity and t - DEPART < length:
            center = np.add(ORIGIN, offset) + np.multiply(velocity, t - DEPART + 1)
            mark(frame, center, radii)
    return frames


def check(frames, view="behind"):
    return track(iter(frames), view, {"test": ORIGIN})["test"]


class DepartureTests(unittest.TestCase):
    def test_tracks_are_relative_to_first_frame_and_all_observed(self):
        for view, velocity, radii in [
            ("behind", (-4, -20), (4, 5)),
            ("trail", (6, -21), (5, 7)),
            ("lead", (25, -9), (10, 5)),
        ]:
            with self.subTest(view=view):
                film = clip(velocity, radii=radii)
                result = check(film[2:], view)
                self.assertEqual(result["frame"], DEPART - 2)
                self.assertEqual(result["reason"], "outgoing_path")
                self.assertGreaterEqual(len(result["path"]), 3)
                for i, x, y in result["path"]:
                    self.assertEqual(film[i + 2, round(y), round(x)], 232)
                    pos = np.add(ORIGIN, np.multiply(velocity, i + 3 - DEPART))
                    np.testing.assert_allclose([x, y], pos, atol=0.5)

    def test_one_decoding_multiple_arms_spare_and_missing(self):
        points = {
            "hit": ORIGIN,
            "offset": [76, 170],
            "spare": SPARE,
            "same": ORIGIN,
            "miss": None,
        }
        result = track(iter(clip((6, -19))), "trail", points)
        self.assertEqual(result["hit"], result["same"])
        self.assertIsNot(result["hit"]["path"], result["same"]["path"])
        self.assertEqual(result["offset"]["frame"], DEPART)
        self.assertIsNone(result["spare"]["frame"])
        self.assertEqual(
            result["miss"], {"path": [], "reason": "no_address", "frame": None}
        )

    def test_partial_occlusion_can_shift_a_visible_center(self):
        # Lead flight overlaps the stationary spare at observation six.
        film = clip((25, -4), radii=(10, 5))
        evidence = check(film, "lead")
        self.assertEqual(evidence["frame"], DEPART)
        for i, x, y in evidence["path"]:
            expected = np.add(ORIGIN, np.multiply((25, -4), i + 1 - DEPART))
            np.testing.assert_allclose([x, y], expected, atol=2.0)
            self.assertEqual(film[i, round(y), round(x)], 232)

    def test_no_invented_centers_on_skipped_observation(self):
        film = clip((3, -18))
        film[DEPART + 2].fill(90)
        result = check(film)
        ticks = [i for i, _, _ in result["path"]]
        self.assertIn(DEPART + 1, ticks)
        self.assertIn(DEPART + 3, ticks)
        self.assertNotIn(DEPART + 2, ticks)

    def test_reject_disappearance_and_brief_occlusion(self):
        blank = clip()
        self.assertEqual(check(blank)["reason"], "no_outgoing_path")
        occlusion = clip((5, -22))
        for frame in occlusion[DEPART + 4 :]:
            mark(frame, ORIGIN)
        self.assertEqual(check(occlusion)["reason"], "no_sustained_loss")

    def test_reject_flash_shaft_rolling_pickup_and_wrong_origin(self):
        for name, movie in {
            "two glimpses": clip((3, -19), length=2),
            "thin glint": clip((5, -19), radii=(10, 2)),
            "rolling": clip((13, 0)),
            "slow pickup": clip((0, -3)),
            "wrong origin": clip((0, -19), offset=(25, 0)),
            "coming down": clip((0, 8)),
        }.items():
            with self.subTest(name=name):
                self.assertIsNone(check(movie)["frame"])

    def test_missing_context_is_an_abstention(self):
        film = clip((4, -20))
        self.assertIsNone(check(film[: DEPART + 4])["frame"])
        self.assertEqual(check([])["reason"], "insufficient_frames")
        self.assertEqual(
            track(film, "trail", {"edge": [1, 1]})["edge"]["reason"], "invalid_address"
        )

    def test_discontinuous_flashes(self):
        film = clip()
        for t, (x, y) in enumerate(
            [(74, 150), (74, 128), (58, 101), (112, 83), (100, 66)]
        ):
            mark(film[t + DEPART], (x, y))
        self.assertIsNone(check(film)["frame"])

    def test_reused_decode_buffer(self):
        def decode():
            buffer = np.empty((200, 270), np.uint8)
            for frame in clip((0, -16)):
                buffer[:] = frame
                yield buffer

        self.assertEqual(check(decode())["frame"], DEPART)

    def test_reject_malformed_frames_and_inputs(self):
        with self.assertRaises(ValueError):
            check(clip(), "overhead")
        with self.assertRaises(ValueError):
            track([], "lead", {"bad": [np.nan, 1]})
        with self.assertRaises(ValueError):
            check(np.empty((10, 64, 64), float))
        with self.assertRaises(ValueError):
            check([np.empty((40, 40), np.uint8), np.empty((41, 40), np.uint8)])


if __name__ == "__main__":
    unittest.main()
