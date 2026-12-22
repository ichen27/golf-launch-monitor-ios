import importlib.util
import unittest

import numpy as np

from vision.venue_depth import _intersections, range_ground, range_path, unobstructed


class TriangleTests(unittest.TestCase):
    def test_segment_hit_both_windings_and_parallel(self):
        face = np.array([[-1.0, -1.0, -2.0], [1.0, -1.0, -2.0], [0.0, 1.0, -2.0]])
        tri = np.stack((face, face[::-1], face + [4, 0, 0]))
        distances = _intersections(tri, np.zeros(3), np.array([0.0, 0.0, -4.0]))
        np.testing.assert_allclose(distances, [0.5, 0.5])
        self.assertEqual(
            _intersections(tri, np.zeros(3), np.array([1.0, 0.0, 0.0])).size, 0
        )


@unittest.skipUnless(importlib.util.find_spec("pxr"), "Requires OpenUSD")
class VenueDepthTests(unittest.TestCase):
    def setUp(self):
        from pxr import Usd, UsdGeom

        self.stage = Usd.Stage.CreateInMemory()
        UsdGeom.Camera.Define(self.stage, "/World/Behind")
        self.mesh = UsdGeom.Mesh.Define(self.stage, "/World/Venue/Set/Field/Turf0")
        self.mesh.CreatePointsAttr([(-1, -1, 0), (1, -1, 0), (1, 1, 0), (-1, 1, 0)])
        self.mesh.CreateFaceVertexIndicesAttr([0, 1, 2, 3])
        self.mesh.CreateFaceVertexCountsAttr([4])
        self.translate = self.mesh.AddTranslateOp()

    def test_hidden_mesh_and_obstruction_depth(self):
        self.translate.Set((0, 0, -2))
        points = np.array([[0, 0, -4], [0, 0, -1], [3, 0, -4], [0, 0, 1]])
        np.testing.assert_array_equal(
            unobstructed(self.stage, "Behind", points), [False, True, True, False]
        )
        self.mesh.MakeInvisible()
        np.testing.assert_array_equal(
            unobstructed(self.stage, "Behind", points), [True, True, True, False]
        )

    def test_cylinder_and_cube(self):
        from pxr import UsdGeom

        self.mesh.MakeInvisible()
        for shape in [UsdGeom.Cube, UsdGeom.Cylinder]:
            prop = shape.Define(self.stage, "/World/" + shape.__name__)
            prop.AddTranslateOp().Set((0, 0, -3))
            self.assertFalse(unobstructed(self.stage, "Behind", [[0, 0, -6]])[0])
            prop.MakeInvisible()

    def test_range_lands_on_raised_turf_and_retains_bounce(self):
        from pxr import UsdGeom

        self.translate.Set((0, 0, 0.3))
        ball = UsdGeom.Sphere.Define(self.stage, "/World/ShotBall")
        ball.CreateRadiusAttr(0.02)
        ball.AddTranslateOp().Set((0, 0, 0.02))
        level = dict(
            impact=0,
            fps=240,
            position_axes=["forward", "right", "up"],
            ground={"contacts": [{"t": 4 / 240}]},
            positions_m=[
                [i * 0.1, 0, z] for i, z in enumerate([0, 1, 0.5, 0.25, 0, 0.1, 0])
            ],
        )
        path = range_path(self.stage, level)
        np.testing.assert_allclose(path[:, 2], [0.02, 1.02, 0.52, 0.32, 0.42, 0.32])
        np.testing.assert_allclose(path[:, 0], np.arange(6) * 0.1)
        self.assertTrue(np.isnan(range_ground(self.stage, [[5, 0, 0]])[0]))
