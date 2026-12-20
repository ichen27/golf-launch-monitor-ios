"""Projected shaft cylinder screen on synthetic head triangles."""

import unittest

import numpy as np

from vision.swing_audit import _head_clearance


class HeadClearance(unittest.TestCase):
    def test_inside_edge_vertex_degenerate_and_z_exclusion(self):
        xy = np.array(
            [
                [[-1, -1], [1, -1], [0, 1]],
                [[-1, -1], [0, 1], [1, -1]],
                [[-1, 0.2], [1, 0.2], [0, 1]],
                [[0.3, 0.4], [1, 0.4], [0.3, 1]],
                [[-1, 0.2], [1, 0.2], [1, 0.2]],
                [[1, 1], [1, 1], [1, 1]],
                [[-1, -1], [1, -1], [0, 1]],
            ]
        )
        xyz = np.dstack([xy, np.zeros((len(xy), 3))])
        xyz[-1, :, 2] = -2
        club = np.tile(np.eye(4), (len(xy), 1, 1))
        d = _head_clearance(xyz, np.array([[0, 1, 2]]), club, (-1, 0), 0.05)
        np.testing.assert_allclose(
            d, [-0.05, -0.05, 0.15, 0.45, 0.15, 2**0.5 - 0.05, np.inf]
        )

    def test_local_frame_and_conservative_partial_overlap(self):
        club = np.array(
            [[[0, 0, -1, 0], [0, 1, 0, 0], [1, 0, 0, 0], [5, 2, 6, 1]]], float
        )
        xyz = np.array([[[4.5, 1, 7], [4.5, 1, 5], [6, 3, 6]]])
        d = _head_clearance(xyz, np.array([[0, 1, 2]]), club, (-0.6, -0.4), 0.015)
        np.testing.assert_allclose(d, [-0.015])
        none = _head_clearance(xyz, np.array([[0, 1, 2]]), club, (-2, -1), 0.015)
        self.assertTrue(np.isposinf(none[0]))
