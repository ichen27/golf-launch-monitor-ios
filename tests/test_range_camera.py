"""Geometry, subframe timing and the boundaries of the capture plan."""

import unittest

import numpy as np

from vision.range_camera import check_ball, plan_for, row_weights, verify_capture
from vision.range_capture import camera_pose, half_size, requests
from vision.range_labels import project
from vision.swing_stage import TO_STAGE


def sample():
    return dict(
        camera=dict(
            eye=[-2, 0.13, 0.9],
            focal=669,
            width=960,
            height=540,
            matrix=[[0, 1, 0], [0, 0, 1], [1, 0, 0]],
            fake_id="private",
        ),
        phone=dict(fps=240, focal_px=669, exposure_s=0.001),
        other="omit",
    )


class CameraStudy(unittest.TestCase):
    def setUp(self):
        self.plan = plan_for(sample())
        self.shot = dict(impact=324, fps=240, ball_m=[0.03, 0.021335, 0.72])

    def test_no_metadata_leakage_and_no_reflected_camera(self):
        self.assertEqual(
            set(self.plan["camera"]), {"width", "height", "matrix", "eye", "focal"}
        )
        self.assertNotIn("other", self.plan)
        data = sample()
        data["camera"]["matrix"][0][1] = -1
        with self.assertRaises(ValueError):
            plan_for(data)
        data = sample()
        data["phone"]["exposure_s"] = 0.004
        with self.assertRaises(ValueError):
            plan_for(data)

    def test_timing_and_reuse(self):
        samples = requests(self.plan, self.shot)
        keys = np.array([k for _, k in samples])
        self.assertEqual(len(samples), 200)
        self.assertEqual(len(set(name for name, _ in samples)), 200)
        self.assertTrue(np.all(np.diff(keys) > 0))
        np.testing.assert_allclose(keys.reshape(-1, 8).mean(1), np.arange(312, 337))
        self.assertEqual(len(self.plan["shutter"]) * len(self.plan["lights"]), 20)
        self.assertEqual(
            [k for _, k in requests(self.plan, self.shot, True)], [312, 324, 329]
        )
        with self.assertRaises(ValueError):
            requests(dict(self.plan, offsets_s=[0] * 8), self.shot)

    def test_only_matching_sharp_samples_can_be_integrated(self):
        capture = dict(
            shot=self.shot,
            plan=self.plan,
            probe=False,
            renderer="PathTracing",
            width=1920,
            height=1080,
            records=[
                dict(light="sun", sample=s, key=k, overview=False)
                for s, k in requests(self.plan, self.shot)
            ],
        )
        verify_capture(self.plan, capture, "sun")
        for change in [
            dict(plan={}),
            dict(probe=True),
            dict(renderer="RayTracedLighting"),
            dict(records=capture["records"][:-1]),
        ]:
            with self.assertRaises(ValueError):
                verify_capture(self.plan, dict(capture, **change), "sun")
        capture["records"][2]["key"] += 0.25
        with self.assertRaises(ValueError):
            verify_capture(self.plan, capture, "sun")

    def test_exposure_integration_and_readout_sign(self):
        o = np.array(self.plan["offsets_s"])
        for name, n in [("short", 2), ("baseline", 4), ("long", 8)]:
            weights = row_weights(o, 540, self.plan["shutter"][name]["exposure_s"], 0.0)
            mid = np.zeros(8)
            mid[4 - n // 2 : 4 + n // 2] = 1 / n
            np.testing.assert_allclose(
                weights, np.broadcast_to(mid, weights.shape), atol=1e-7
            )
        moving = row_weights(o, 540, 0.001, 0.001)
        np.testing.assert_allclose(moving.sum(1), 1)
        np.testing.assert_allclose(
            moving @ o, 0.001 * ((np.arange(540) + 0.5) / 540 - 0.5), atol=1e-9
        )
        np.testing.assert_allclose(
            moving, row_weights(o, 540, 0.001, -0.001)[::-1], atol=1e-14
        )
        with self.assertRaises(ValueError):
            row_weights(o, 540, 0.001, 0.003)

    def test_label_projection_matches_stage(self):
        camera = self.plan["camera"]
        world = np.array([[0, 0, 0.021335], [0.2, -0.1, 0.4], [1, 0.3, 1.2]])
        matrix, fl = camera_pose(camera, self.shot)
        self.assertAlmostEqual(np.linalg.det(matrix), 1)
        pts = (world[:, [0, 2, 1]] + [0.03, 0, 0.72]) @ TO_STAGE
        xyz = (pts - matrix[3, :3]) @ matrix[:3, :3].T
        check = xyz[:, :2] / xyz[:, 2:] * [-1, 1] * 960 * fl / 36 + [479.5, 269.5]
        expected, depth = project(camera, world)
        np.testing.assert_allclose(expected, check)
        np.testing.assert_allclose(depth, -xyz[:, 2])

    def test_reject_stale_ball_transform_even_with_correct_manifest(self):
        shot = dict(self.shot, velocity_mps=[36, 12, 2])
        img = np.zeros((540, 960, 3), np.uint8)
        camera = dict(self.plan["camera"], eye=[-2, 0.13, 0.58])
        px, _ = project(camera, [0, 0, shot["ball_m"][1]])
        x, y = np.rint(px).astype(int)
        img[y - 5 : y + 6, x - 5 : x + 6, 0] = 245
        self.assertLess(check_ball(img, camera, shot, 312), 1)
        with self.assertRaisesRegex(ValueError, "No orange ball"):
            check_ball(img, camera, shot, 329)
        with self.assertRaisesRegex(ValueError, "Ball and pose"):
            check_ball(np.roll(img, 4, axis=1), camera, shot, 312)

    def test_raster_box_filter_ignores_alpha_and_avoids_overflow(self):
        rgba = np.full((4, 6, 4), 255, dtype=np.uint8)
        rgba[0, 0] = 0
        small = half_size(rgba[:, :, :3])
        self.assertEqual(small.shape, (2, 3, 3))
        np.testing.assert_array_equal(small[0, 0], [191] * 3)
        self.assertTrue((small[1] == 255).all())
