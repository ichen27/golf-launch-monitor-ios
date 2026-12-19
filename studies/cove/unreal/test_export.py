"""Run from the repository root with python -m unittest studies.cove.unreal.test_export."""

import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

try:
    from PIL import Image
    from pxr import Gf, Usd, UsdGeom, UsdShade
except ImportError as missing:
    raise unittest.SkipTest("Requires Pillow and usd-core") from missing

from studies.cove.unreal.export import CM, _part, export


class PortableDrive(unittest.TestCase):
    def test_relocated_stage(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            image = root / "source.jpg"
            Image.new("RGB", (8, 4), "white").save(image)
            xyz = np.array([[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]])
            triangle = xyz, np.array([[0, 1, 2]]), np.full((3, 3), 0.6)
            parts = {
                k: triangle for k in ("ground", "water", "ocean", "ball", "thorn-2")
            }
            transform = np.eye(4)
            transform[:3, 3] = (1, 2, 3)
            instances = [(k, transform) for k in parts] + [("thorn-2", np.eye(4))]
            frames = [
                dict(
                    eye=[0.0, 1.0, -1.0],
                    aim=[0.0, 1.0, 0.0],
                    ball=[0.0, 2.0, max(0, i - 35.0)],
                    fov=60 - i / 4,
                )
                for i in range(41)
            ]
            out = root / "export"
            views = dict(zip(["tee", "water", "bunker", "green"], frames))
            export(out, parts, instances, frames, image, image, views=views)
            image.unlink()
            new = out.rename(root / "moved")
            stage = Usd.Stage.Open(str(new / "Cove.usda"))
            for key in views:
                camera = UsdGeom.Camera.Get(stage, "/Cove/Inspect/" + key)
                self.assertTrue(camera)
                self.assertFalse(camera.GetFocalLengthAttr().ValueMightBeTimeVarying())
            for key in ("water", "ocean"):
                water = stage.GetPrimAtPath(f"/Cove/Course/{key}_0001/Finish/Surface")
                self.assertEqual(
                    water.GetAttribute("inputs:useSpecularWorkflow").Get(), 1
                )
                self.assertAlmostEqual(
                    water.GetAttribute("inputs:roughness").Get(), 0.27
                )
            ground = stage.GetPrimAtPath("/Cove/Course/ground_0001")
            self.assertTrue(ground.IsInstance())
            m = UsdGeom.Xform(ground).GetLocalTransformation()
            self.assertTrue(
                Gf.IsClose(m.ExtractTranslation(), (91.44, 274.32, 182.88), 0.0005)
            )
            mesh = UsdGeom.Mesh(ground.GetChild("Geometry"))
            points = mesh.GetPointsAttr().Get()
            p, q, r = [points[i] for i in mesh.GetFaceVertexIndicesAttr().Get()]
            self.assertGreater(Gf.Cross(q - p, r - p)[2], 0)
            uv = UsdGeom.PrimvarsAPI(mesh).GetPrimvar("st").Get()
            np.testing.assert_allclose(uv[1], [0.5, 21 / 360])
            mat, _ = UsdShade.MaterialBindingAPI(mesh).ComputeBoundMaterial()
            texture = mat.GetPrim().GetChild("Turf").GetAttribute("inputs:file").Get()
            self.assertEqual(Path(texture.resolvedPath), new / "Ground.jpg")
            trace = UsdGeom.Mesh.Get(stage, "/Cove/Drive/Trace/Segment_0036")
            self.assertEqual(trace.ComputeVisibility(35), "invisible")
            self.assertEqual(trace.ComputeVisibility(36), "inherited")

    def test_editable_course_has_no_cracks_or_missing_faces(self):
        # A two-yard lattice exercises the real range masks on a small in-memory stage.
        folder = str(Path(__file__).resolve().parents[1])
        with patch.object(sys, "path", [folder, *sys.path]):
            from course import lattice

            x, z = np.meshgrid(np.linspace(-100, 100, 101), np.linspace(-20, 340, 181))
            data = lattice(x, 0.001 * (x * x + z * z), z, "719157")
            stage = Usd.Stage.CreateInMemory()
            names = _part(stage, "/Ground", "ground", data)
        self.assertEqual(len(names), 19)
        self.assertIn("Green_05", names)
        self.assertIn("Sand_11", names)
        points, triangles, _ = data
        normals = np.zeros_like(points)
        seen = np.zeros(len(points), dtype=int)
        restored = []
        for name in names:
            mesh = UsdGeom.Mesh.Get(stage, f"/Ground/{name}/Geometry")
            xyz = np.asarray(mesh.GetPointsAttr().Get())
            i = np.rint((xyz[:, 0] / CM + 100) / 2).astype(int)
            j = np.rint((xyz[:, 1] / CM + 20) / 2).astype(int)
            src = j * 101 + i
            np.testing.assert_array_equal(xyz, points[src][:, [0, 2, 1]] * CM)
            uv = UsdGeom.PrimvarsAPI(mesh).GetPrimvar("st").Get()
            np.testing.assert_allclose(uv, np.column_stack((i / 100, j / 180)))
            n = np.asarray(mesh.GetNormalsAttr().Get())
            overlap = seen[src] != 0
            np.testing.assert_array_equal(n[overlap], normals[src[overlap]])
            normals[src] = n
            seen[src] += 1
            faces = np.asarray(mesh.GetFaceVertexIndicesAttr().Get()).reshape(-1, 3)
            restored.append(src[faces[:, [0, 2, 1]]])
        self.assertGreater(seen.max(), 1)
        np.testing.assert_allclose(np.linalg.norm(normals, axis=1), 1, atol=1e-6)

        def sorted_faces(f):
            return f[np.lexsort(f.T)]

        np.testing.assert_array_equal(
            sorted_faces(np.vstack(restored)), sorted_faces(triangles)
        )
