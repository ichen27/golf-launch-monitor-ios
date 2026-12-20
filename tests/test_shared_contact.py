import shutil
import unittest

import numpy as np

from vision.shared_contact import forward


class SharedContactTests(unittest.TestCase):
    def test_shape_and_empty_batch(self):
        self.assertEqual(forward([], np.empty((0, 7))).shape, (0, 5))
        for clubs, delivery in [
            ("Driver", [[102, 3, 2, 2, 14, 8, 7]]),
            (["Driver"], np.empty((2, 7))),
            (["Driver"], np.empty((1, 6))),
            (["Driver"], np.empty((1, 8))),
        ]:
            with self.assertRaises(ValueError):
                forward(clubs, delivery)

    @unittest.skipUnless(shutil.which("swiftc"), "requires Swift")
    def test_dry_contact_matches_independent_mechanics_fixtures(self):
        # Same synthetic course/engine/mechanics.js examples as the iOS
        # inverse tests. Forward prediction receives no launch observations.
        clubs = np.array(["Driver", "7 iron", "Driver"])
        delivery = np.array(
            [
                [102, 3, 2, 2, 14, 8, 7],
                [82, 4, -5, 1, 26, -9, 3],
                [102, 3, 2, 2, 14, 8, -7],
            ]
        )
        prediction = forward(clubs, delivery)
        np.testing.assert_allclose(
            prediction[:, :3],
            [
                [145.347091, 13.914711, 3.792082],
                [107.209931, 21.412763, 1.3538],
                [146.987955, 10.832108, 3.796088],
            ],
            rtol=0,
            atol=1e-6,
        )
        np.testing.assert_allclose(
            prediction[[0, 2], 3:],
            [[1694.504, -13.107], [2536.982, -9.020]],
            rtol=0,
            atol=0.001,
        )
        # Mirror path, face and toe. Only direction and axis should reverse.
        mirror = forward(clubs, delivery * [1, -1, 1, -1, 1, -1, 1])
        np.testing.assert_allclose(mirror, prediction * [1, 1, -1, 1, -1])

    @unittest.skipUnless(shutil.which("swiftc"), "requires Swift")
    def test_missing_and_unsupported_rows_stay_aligned(self):
        delivery = np.tile([72.0, 1, -5, 1, 45, -2, -3], (13, 1))
        clubs = ["PW 44°"] * len(delivery)
        clubs[1] = "2 iron"
        delivery[2, 5:] = [30, 13]  # Outside the supported face ellipse.
        delivery[3, 0] = np.inf
        delivery[4, 2] = -16
        delivery[5:12][np.diag_indices(7)] = np.nan
        result = forward(clubs, delivery)
        self.assertTrue(np.isnan(result[1:-1]).all())
        self.assertTrue(np.isfinite(result[0]).all())
        np.testing.assert_array_equal(result[-1], result[0])
