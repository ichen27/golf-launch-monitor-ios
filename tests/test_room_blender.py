"""Verify virtual room geometries independently of Blender or a GPU."""

import unittest

import numpy as np

from vision.matched_camera import apparent_diameter, project
from vision.range_views import cameras
from vision.room_blender import (
    BALL_DIAMETER,
    MAT,
    REVIEW_FRAMES,
    TRAIL,
    approach,
    stations,
)
from vision.swing_stage import BALL_RADIUS


def dimple_camera(params, width=960, height=540):
    """Translate the look-at notation back to right, up and forward Dimple rows."""
    eye, target, focal, style = params
    f = np.subtract(target, eye)
    f /= np.linalg.norm(f)
    right = np.cross(f, [0, 0, 1])
    right /= np.linalg.norm(right)
    basis = np.array([right, np.cross(right, f), f])
    origin = [0, 0, 0.0105 if style != "wood" else 0]
    return dict(
        eye=(np.subtract(eye, origin)[[1, 0, 2]]).tolist(),
        matrix=basis[:, [1, 0, 2]].tolist(),
        focal=focal * width / 960,
        width=width,
        height=height,
    )


class RoomTests(unittest.TestCase):
    def test_indoor_and_range_views_agree_at_ball_height(self):
        views = cameras()
        self.assertEqual({name.lower() for name, _ in stations()}, set(views))
        self.assertEqual(BALL_DIAMETER, 2 * BALL_RADIUS)
        for name, params in stations():
            with self.subTest(view=name):
                ref = views[name.lower()]
                current = dimple_camera(params, ref["width"], ref["height"])
                for key in ("eye", "matrix", "focal"):
                    np.testing.assert_allclose(current[key], ref[key], atol=1e-8)
                xyz = [[0, 0, BALL_RADIUS], [0.63, -0.12, 0.33]]
                np.testing.assert_allclose(project(current, xyz), project(ref, xyz))

    def test_approach_uses_a_fixed_lens_and_keeps_the_ball_visible(self):
        scales = []
        poses = [approach(t) for t in np.linspace(0, 1, REVIEW_FRAMES)]
        self.assertEqual(len({p[2] for p in poses}), 1)
        self.assertGreater(poses[0][0][0], 0)
        self.assertLess(poses[-1][0][0], 0)
        for pose in poses:
            camera = dimple_camera(pose)
            self.assertGreater(camera["eye"][2], 0.045)
            center = project(camera, [0, 0, BALL_RADIUS])
            depth = np.dot(
                np.subtract([0, 0, BALL_RADIUS], camera["eye"]), camera["matrix"][2]
            )
            diameter = apparent_diameter([960, 540], center, camera["focal"], depth)
            scales.append(diameter)
            self.assertLess(abs(center[0] - 479.5), 1e-5)
            self.assertTrue(
                (center > diameter / 2).all()
                and (center + diameter / 2 < [960, 540]).all()
            )
        self.assertTrue((np.diff(scales) > 0).all())
        self.assertGreater(scales[-1], 10 * scales[0])
        with self.assertRaises(ValueError):
            approach(-0.01)

    def test_bank_covers_wood_and_mats_with_room_for_jitter(self):
        self.assertEqual({p[3] for p in TRAIL}, {"wood", "green", "cream"})
        self.assertEqual(len({p[0] for p in TRAIL}), len(TRAIL))
        left, right, near, far = MAT
        for params in TRAIL:
            with self.subTest(pose=params):
                cam = dimple_camera(params)
                center = project(cam, [0, 0, BALL_RADIUS])
                depth = np.dot(
                    np.subtract([0, 0, BALL_RADIUS], cam["eye"]), cam["matrix"][2]
                )
                size = [960, 540]
                diameter = apparent_diameter(size, center, cam["focal"], depth)
                self.assertTrue(14 < diameter < 21)
                self.assertTrue(430 < center[0] < 585 and 360 < center[1] < 475)
                if params[-1] != "wood":
                    corners = project(
                        cam, [[y, x, 0] for x in (left, right) for y in (near, far)]
                    )
                    self.assertTrue((corners > 0).all() and (corners < size).all())
                    # Corners in order around the mat. Measure to edges, since
                    # perspective can project a far corner above the ball.
                    polygon = corners[[0, 2, 3, 1]]
                    edges = np.roll(polygon, -1, axis=0) - polygon
                    normals = (
                        edges[:, [1, 0]]
                        * [1, -1]
                        / np.linalg.norm(edges, axis=1)[:, None]
                    )
                    clearance = ((center - polygon) * normals).sum(axis=1)
                    self.assertTrue((clearance > 3 * diameter).all())
