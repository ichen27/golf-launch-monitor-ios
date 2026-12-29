import unittest

from vision.face_outline import classify_strike


class FaceOutlineTests(unittest.TestCase):
    def setUp(self):
        self.outline = dict(
            head_id="fixture-a",
            source="synthetic perimeter",
            vertices_mm=[[-20, -10], [40, -10], [40, 20], [-20, 20]],
            uncertainty_mm=1,
        )

    def classify(self, x, y, **changes):
        return classify_strike(
            x, y, head_id="fixture-a", outline=self.outline | changes
        )

    def test_no_matching_measurement(self):
        self.assertEqual(classify_strike(0, 0, head_id="fixture-a"), "unknown")
        self.assertEqual(classify_strike(0, 0, outline=self.outline), "unknown")
        self.assertEqual(self.classify(0, 0, head_id="other"), "unknown")
        self.assertEqual(self.classify(None, 0), "unknown")
        self.assertEqual(self.classify(0, None), "unknown")

    def test_head_specific_asymmetric_bounds(self):
        self.assertEqual(self.classify(36, 0), "inside")
        self.assertEqual(self.classify(-23, 0), "outside")
        self.assertEqual(self.classify(0, 15), "inside")
        self.assertEqual(self.classify(0, -15), "outside")

    def test_uncertainty_near_edges_and_corners(self):
        for x in (39, 40, 41):
            self.assertEqual(self.classify(x, 0), "edge")
        self.assertEqual(self.classify(40.5, 20.5), "edge")
        self.assertEqual(self.classify(41, 21), "outside")
        self.assertEqual(self.classify(40, 20, uncertainty_mm=0), "edge")

    def test_concavity_either_winding_and_sloped_edges(self):
        vertices = [[0, 0], [10, 0], [10, 10], [5, 5], [0, 10], [0, 0]]
        for v in (vertices, vertices[::-1]):
            self.assertEqual(self.classify(2, 5, vertices_mm=v), "inside")
            self.assertEqual(self.classify(5, 8, vertices_mm=v), "outside")
            self.assertEqual(self.classify(7, 6, vertices_mm=v), "edge")

    def test_invalid_inputs(self):
        for key in self.outline:
            with self.subTest(key=key), self.assertRaises(ValueError):
                self.classify(0, 0, **{key: None})
        for bad in (-1, True, float("nan"), float("inf")):
            with self.assertRaises(ValueError):
                self.classify(0, 0, uncertainty_mm=bad)
        with self.assertRaises(ValueError):
            self.classify(float("nan"), 0)
        for v in (
            [[1, 2], [2, 3]],
            [[0, 0], [1, 1], [2, 2]],
            [[0, 0], [2, 2], [2, 0], [0, 2]],
            [[0, 0], [2, 0], [1, 0], [1, 4]],
            [[0, 0], [2, 0], [0, 0], [0, 3]],
            [[0, 0], [0, 1], [float("inf"), 3]],
        ):
            with self.subTest(vertices=v), self.assertRaises(ValueError):
                self.classify(0, 0, vertices_mm=v)
