import unittest

import numpy as np

from vision.turf_debris import simulate


def flat(x, y):
    return 0.0


def launch(times, **changes):
    kwargs = dict(
        birth=0.0,
        xyz=[[0.0, 0.0, 0.005]],
        velocity=[[1.0, 0.0, 1.0]],
        mass=0.001,
        area=0.0001,
        radius=0.005,
        ground=flat,
    )
    return simulate(times, **{**kwargs, **changes})


class TurfDebrisTests(unittest.TestCase):
    def test_ballistic_and_delayed_birth(self):
        times = np.array([-0.02, 0, 0.046, 0.047, 0.09, 0.12])
        xyz = np.array([[0, 0, 0.005], [1, 2, 0.005]])
        velocity = np.array([[1, 0, 1], [0, -2, 1.5]])
        result = launch(times, birth=[0, 0.046], xyz=xyz, velocity=velocity, drag=0)
        for j, start in enumerate([0.0, 0.046]):
            dt = np.maximum(0, times - start)
            predicted = xyz[j] + dt[:, None] * velocity[j]
            predicted[:, 2] -= 4.905 * dt**2
            np.testing.assert_allclose(result[:, j], predicted, atol=1e-12)
        self.assertEqual(result.shape, (6, 2, 3))
        np.testing.assert_array_equal(xyz[1], [1, 2, 0.005])

    def test_drag_integral_and_mass_dependence(self):
        result = launch(
            [0.2],
            xyz=[[0, 0, 1]] * 2,
            velocity=[[7, 0, 0]] * 2,
            mass=[0.001, 0.002],
            gravity=0,
        )
        resistance = 0.5 * 1.225 * 0.9 * 0.0001 / np.array([0.001, 0.002])
        expected = np.log1p(7 * 0.2 * resistance) / resistance
        np.testing.assert_allclose(result[0, :, 0], expected, atol=1e-12)
        self.assertLess(result[0, 0, 0], result[0, 1, 0])
        self.assertLess(result[0, 1, 0], 1.4)

    def test_bounce_friction_and_settling(self):
        t = np.linspace(0, 1, 201)
        xyz = launch(t, drag=0)[:, 0]
        self.assertGreaterEqual(xyz[:, 2].min(), 0.005)
        rebound = xyz[t > 0.205, 2].max() - 0.005
        self.assertGreater(rebound, 0)
        self.assertLess(rebound, 0.003)
        np.testing.assert_allclose(xyz[-1], xyz[-30], atol=1e-12)
        self.assertAlmostEqual(xyz[-1, 2], 0.005)
        self.assertLess(xyz[-1, 0], 0.35)
        free = launch(t, drag=0, friction=0)
        self.assertAlmostEqual(free[-1, 0, 0], 1.0)

    def test_slope_and_prebirth(self):
        def slope(x, y):
            return 0.08 * x - 0.04 * y + 0.02

        times = np.linspace(-0.1, 1, 111)
        pos = launch(times, birth=0.05, ground=slope)[:, 0]
        np.testing.assert_allclose(pos[0], [0, 0, 0.005])
        height = pos[:, 2] - slope(*pos[:, :2].T)
        self.assertTrue((height[times >= 0.05] >= 0.005 - 1e-12).all())
        self.assertAlmostEqual(height[-1], 0.005)
        np.testing.assert_allclose(pos[-1], pos[-20], atol=1e-12)

    def test_no_fragments(self):
        result = launch([0, 0.1], xyz=np.empty((0, 3)), velocity=np.empty((0, 3)))
        self.assertEqual(result.shape, (2, 0, 3))

    def test_reject_invalid_inputs(self):
        with self.assertRaises(ValueError):
            launch([0, 0.2, 0.1])
        for invalid in (
            dict(mass=0),
            dict(radius=-1),
            dict(step=0.1),
            dict(restitution=2),
            dict(velocity=[[0, 0, np.nan]]),
            dict(ground=lambda x, y: np.nan),
            dict(area=[1, 2]),
            dict(velocity=[0, 1, 2]),
            dict(step=0),
        ):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                launch([0.0], **invalid)
