import unittest
from importlib.util import find_spec

import numpy as np

from vision import omni_fairway, range_venue, turf_cut, turf_surface


@unittest.skipUnless(find_spec("pxr"), "OpenUSD required")
class SurfaceTests(unittest.TestCase):
    def setUp(self):
        from pxr import Usd

        self.stage = Usd.Stage.CreateInMemory()
        ground = range_venue._material(
            self.stage, "/Fairway/Looks/CutAway", (0.2, 0.3, 0.1)
        )
        p, faces = range_venue._grid([-0.2, 0, 0.2, 0.4], [0, 0.25], lambda x, y: x * 0)
        self.terrain = range_venue._mesh(
            self.stage, "/Fairway/Terrain/CutAway", p, faces, ground
        )
        blade = np.array(
            [[-0.001, 0.1, -0.0005], [0.001, 0.1, -0.0005], [0, 0.1, 0.005]]
        )
        for i in range(3):
            mat = range_venue._material(
                self.stage, f"/Fairway/Looks/Tip{i}", (0.1, 0.2, 0.1)
            )
            range_venue._mesh(
                self.stage,
                f"/Fairway/Turf/Blades{i}",
                np.vstack([blade, blade + [0.3, 0, 0]]),
                np.arange(6).reshape(-1, 3),
                mat,
            )

    def _mesh(self, name):
        from pxr import UsdGeom

        return UsdGeom.Mesh.Get(self.stage, "/Fairway/Response/" + name)

    def test_native_patch_and_release(self):
        field = turf_cut.cut(
            [(0, np.array([[0, 0.05, 0.013]])), (0.002, np.array([[0, 0.1, 0.004]]))]
        )
        c = turf_cut.fragments(field)
        turf_surface.apply(self.stage, field, c, 324, 240)
        self.assertEqual(len(self.terrain.GetFaceVertexCountsAttr().Get()), 1)
        sod = self._mesh("Sod").GetPointsAttr()
        old = np.asarray(sod.Get(320))
        new = np.asarray(sod.Get(330))
        np.testing.assert_allclose(
            old[:, 2] - new[:, 2], field.depth.ravel(), atol=1e-8
        )
        boundary = (abs(new[:, 0]) == 0.2) | (new[:, 1] == 0) | (new[:, 1] == 0.25)
        self.assertTrue((new[boundary, 2] == 0).all())
        soil = self._mesh("Soil").GetPointsAttr()
        self.assertLess(np.asarray(soil.Get(320))[:, 2].max(), 0.010)
        mid = np.asarray(soil.Get(330))
        self.assertGreater(
            mid[np.argmin(np.linalg.norm(mid[:, :2] - [0, 0.1], axis=1)), 2], 0.00465
        )
        for i in range(3):
            grass = self._mesh(f"Grass{i}").GetPointsAttr()
            self.assertAlmostEqual(np.asarray(grass.Get(320))[:, 2].max(), 0.015)
            self.assertLess(np.asarray(grass.Get(330))[:, 2].max(), 0.00465)
        for name in ("Earth", "Caps"):
            mesh = self._mesh(name)
            points = mesh.GetPointsAttr()
            times = points.GetTimeSamples()
            self.assertEqual(times, mesh.GetExtentAttr().GetTimeSamples())
            self.assertEqual(times[-1], 592)
            birth = 324 + c["birth"][0] * 240
            self.assertIn(birth, times)
            before = np.asarray(points.Get(birth - 0.0001))
            self.assertTrue((np.ptp(before, axis=0) == 0).all())
            after = np.asarray(points.Get(birth + 0.25))
            self.assertTrue((np.ptp(after, axis=0) > 0).all())
            self.assertGreater(after[:, 1].mean(), before[:, 1].mean())
        with self.assertRaisesRegex(ValueError, "intact Fairway"):
            turf_surface.apply(self.stage, field, c, 324, 240)

    def test_landing_follows_course_grade_beyond_patch(self):
        field = turf_cut.cut(
            [(0, np.array([[0, 0.05, 0.013]])), (0.002, np.array([[0, 0.1, 0.004]]))]
        )
        c = turf_cut.fragments(field)
        # Isolate the landing of a fragment already downrange.
        c["xyz"][:] = [0, 4, 0.02]
        c["velocity"][:] = 0
        turf_surface.apply(self.stage, field, c, 324, 240)
        end = np.asarray(self._mesh("Earth").GetPointsAttr().Get(592))
        ground = omni_fairway._height(*end[:, :2].T)
        self.assertLess(ground.max(), -0.01)
        self.assertLess(np.min(end[:, 2] - ground), c["radius"][0])
        self.assertGreater(np.min(end[:, 2] - ground), -0.0001)

    def test_raised_and_level_unstruck_lies(self):
        poses = [
            (0, np.array([[0, 0.05, 0.013]])),
            (0.002, np.array([[0, 0.1, 0.013]])),
        ]
        turf_surface.apply(self.stage, turf_cut.cut(poses, rise=0), None, 324, 240)
        self.assertFalse(self._mesh("Sod"))
        self.assertEqual(len(self.terrain.GetFaceVertexCountsAttr().Get()), 3)
        turf_surface.apply(self.stage, turf_cut.cut(poses), None, 324, 240)
        self.assertAlmostEqual(
            np.asarray(self._mesh("Sod").GetPointsAttr().Get(324))[:, 2].max(), 0.01
        )
        self.assertFalse(self._mesh("Earth"))
        self.assertFalse(self._mesh("Soil"))
