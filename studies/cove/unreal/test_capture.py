"""Check the camera conversion and component scale without starting an editor."""

import json
import math
import tempfile
import unittest
from pathlib import Path
from zipfile import ZipFile

import numpy as np

try:
    from pxr import Usd, UsdGeom
except ImportError as missing:
    raise unittest.SkipTest("Requires usd-core") from missing

from studies.cove.native_geometry import _placement

MEDIA = Path(__file__).resolve().parents[1] / "media"


class MatchedCameras(unittest.TestCase):
    def test_archive_views(self):
        with tempfile.TemporaryDirectory() as tmp:
            with ZipFile(MEDIA / "Cove.zip") as archive:
                for name in ("Cove/Cove.usda", "Cove/Components.usdc"):
                    archive.extract(name, tmp)
            stage = Usd.Stage.Open(str(Path(tmp) / "Cove" / "Cove.usda"))
            drive = json.loads((MEDIA / "frames.json").read_text())
            details = json.loads((MEDIA / "stills.json").read_text())
            self.assertEqual((len(drive), len(details)), (264, 4))
            for i, pose in enumerate(drive):
                self.verify(stage, "/Cove/Drive/Follow", pose, i)
            for name, pose in zip(
                ("tee", "bunker", "green", "water"), details, strict=True
            ):
                self.verify(
                    stage, "/Cove/Inspect/" + name, pose, Usd.TimeCode.Default()
                )
            del stage

    def verify(self, stage, location, pose, time):
        camera = UsdGeom.Camera.Get(stage, location)
        view = np.array(camera.GetLocalTransformation(time))
        eye = np.array(pose["eye"])[[0, 2, 1]] * 91.44
        look = np.array(pose["aim"])[[0, 2, 1]] * 91.44 - eye
        np.testing.assert_allclose(view[3, :3], eye, atol=1e-7)
        np.testing.assert_allclose(-view[2, :3], look / np.linalg.norm(look), atol=1e-7)
        horizontal = 2 * math.atan(16 / 9 * math.tan(math.radians(pose["fov"] / 2)))
        lens = camera.GetFocalLengthAttr().Get(time)
        film = camera.GetHorizontalApertureAttr().Get(time)
        self.assertAlmostEqual(2 * math.atan(film / (2 * lens)), horizontal, places=6)

    def test_instanced_prop_scale_and_axes(self):
        matrix = np.array([[0, 2, 0, 0], [-3, 0, 0, 0], [0, 0, 4, 0], [10, 20, 30, 1]])
        position, yaw, scale = _placement(matrix)
        self.assertEqual(position, [20, 10, 30])
        self.assertAlmostEqual(yaw, -90)
        self.assertEqual(scale, [3, 2, 4])
        matrix[0, 0] = 1
        with self.assertRaises(ValueError):
            _placement(matrix)
