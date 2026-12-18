"""Geometry and skin checks for the neutral motion-study golfer."""

import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision.swing_mannequin import build, distance, rings
from vision.swing_orbit import meshes


class GarmentSections(unittest.TestCase):
    def test_interpolated_rings_follow_the_implicit_surface(self):
        stations = [(0, 21, 17, 1, 3), (44, 31, 22, -1, 4), (72, 25, 19, 6, 4)]
        x, y, z = rings(stations).T
        np.testing.assert_allclose(distance(stations, y, x, z), 0, atol=1e-10)
        self.assertLess(distance(stations, np.array(44.0), 4, -1), 0)
        self.assertGreater(distance(stations, np.array(80.0), 4, -1), 0)


@unittest.skipUnless(
    find_spec("pxr") and find_spec("skimage"), "requires OpenUSD and scikit-image"
)
class NeutralGolfer(unittest.TestCase):
    def test_suit_has_closed_panels_and_no_face_or_texture_dependencies(self):
        from pxr import Usd, UsdGeom, UsdSkel, UsdUtils

        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "player.usdc"
            build(path)
            layers, assets, unresolved = UsdUtils.ComputeAllDependencies(str(path))
            self.assertEqual([len(layers), len(assets), len(unresolved)], [1, 0, 0])
            stage = Usd.Stage.Open(str(path))
            self.assertEqual(UsdGeom.GetStageMetersPerUnit(stage), 1)
            shapes = {row["name"].split("/")[-1] for row in meshes(stage)}
            self.assertTrue({"Jersey", "Trousers", "Mask", "Cap", "Rubber"} <= shapes)
            self.assertFalse({"Skin", "Iris", "Hair", "Polo"} & shapes)
            for name, expected in [
                ("Jersey", {0, 2, 6, 7, 10, 11}),
                ("Trousers", {0, 13, 14, 15, 17, 18, 19}),
            ]:
                mesh = UsdGeom.Mesh.Get(stage, "/Golfer/" + name)
                pos = np.array(mesh.GetPointsAttr().Get())
                faces = np.array(mesh.GetFaceVertexIndicesAttr().Get()).reshape(-1, 3)
                edges = np.stack([faces, np.roll(faces, -1, axis=1)], axis=-1).reshape(
                    -1, 2
                )
                _, counts = np.unique(
                    np.sort(edges, axis=1), axis=0, return_counts=True
                )
                self.assertTrue(np.all(counts == 2))
                a, b, c = pos[faces].transpose(1, 0, 2)
                self.assertGreater((a * np.cross(b, c)).sum(), 0)
                skin = UsdSkel.BindingAPI(mesh.GetPrim())
                ids = np.asarray(skin.GetJointIndicesPrimvar().Get())
                weights = np.asarray(skin.GetJointWeightsPrimvar().Get())
                self.assertTrue(expected <= set(ids[weights > 0.1]))
                if name == "Jersey":
                    np.testing.assert_allclose(
                        [pos[:, 0].min(), pos[:, 0].max()], [-0.794, 0.794], atol=0.014
                    )
