"""Post-export measurements use composed USD geometry, never solver predictions."""

import io
import json
import tempfile
import unittest
from contextlib import redirect_stdout
from importlib.util import find_spec
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision.swing_audit import _runs, audit, main


class Timing(unittest.TestCase):
    def test_inclusive_ranges_and_relative_milliseconds(self):
        self.assertEqual(_runs([], 20, 200), [])
        runs = _runs([23, 17, 21, 20, 20], 20, 200)
        self.assertEqual([r["keys"] for r in runs], [1, 2, 1])
        self.assertEqual(runs[0]["first"], {"key": 17, "ms": -15})
        self.assertEqual(runs[1]["last"], {"key": 21, "ms": 5})


@unittest.skipUnless(find_spec("pxr"), "requires OpenUSD")
class ExportedStudy(unittest.TestCase):
    def setUp(self):
        from pxr import Usd, UsdGeom

        from vision.video_club_assets import make_character
        from vision.video_club_export import write
        from vision.video_swing_rig import _positions

        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)
        model = self.folder / "body.usdc"
        make_character(model, "blue", False)
        tool = self.folder / "test.usdc"
        stage = Usd.Stage.CreateNew(str(tool))
        stage.SetDefaultPrim(UsdGeom.Xform.Define(stage, "/Equipment").GetPrim())

        # A vertical face at local X=0, centred 800 mm down the shaft.
        for path, z in [
            ("Head/Face", -0.8),
            ("Shaft/Hosel", -0.8),
            ("Shaft/Butt", 0.1),
        ]:
            mesh = UsdGeom.Mesh.Define(stage, "/Equipment/" + path)
            mesh.CreatePointsAttr(
                [(0, -0.06, z - 0.08), (0, 0.06, z - 0.08), (0, 0, z + 0.08)]
            )
            mesh.CreateFaceVertexCountsAttr([3])
            mesh.CreateFaceVertexIndicesAttr([0, 1, 2])
        stage.GetRootLayer().Save()

        n = 29
        root = np.tile([0.0, 0.94, 0.0], (n, 1))
        root[-1, 0] = 0.01
        world = np.tile(np.eye(3), (n, 21, 1, 1))
        body = _positions(root, world)
        center = np.tile([2.7, 0.8, 0.9], (n, 1))
        # Hit both sides of the 24-key batch boundary. The collision is intentional.
        center[23:25] = [0.005, 1.23, 0.30]
        center[13] = [0.098, 0.55, 0.30]
        center[26:] = [3.0, 0.41, 0.9]
        write(
            self.folder / "animated/Iron.usdc",
            model,
            tool,
            240,
            body,
            world,
            center,
            world[:, 0],
        )
        self.shot = dict(
            fps=240,
            impact=26,
            ball_m=[3.021335, 0.41, 0.1],
            velocity_mps=[36.0, 12.8, 0.0],
        )
        (self.folder / "shot.json").write_text(json.dumps(self.shot))

    def test_nonblocking_geometry_report_and_signed_contact(self):
        with (
            patch("sys.argv", ["swing_audit", str(self.folder)]),
            redirect_stdout(io.StringIO()) as out,
        ):
            main()
        report = json.loads((self.folder / "audit.json").read_text())
        self.assertEqual(report, json.loads(out.getvalue()))
        self.assertEqual(report["keys"], 29)
        shaft = report["shaft"]
        self.assertEqual(shaft["exposed"]["keys"], 3)
        self.assertEqual(shaft["by_region"]["torso"]["exposed"][0]["keys"], 2)
        self.assertEqual(shaft["by_region"]["legs"]["exposed"][0]["first"]["key"], 13)
        self.assertGreater(report["wrist_offset"]["lead"]["max"]["mm"], 1000)
        shoe = report["feet"]["lead"]
        self.assertAlmostEqual(shoe["ankle_drift"]["max"]["mm"], 10.0, places=3)
        self.assertAlmostEqual(
            shoe["toe_tip_horizontal_drift"]["finish"]["mm"], 10.0, places=3
        )
        self.assertAlmostEqual(report["club_sole_floor"]["min"]["mm"], 350.0, places=3)
        self.assertEqual(report["club_sole_floor"]["min"]["key"], 26)
        ball = report["contact"]
        self.assertTrue(ball["tangent_at_strike"])
        self.assertAlmostEqual(ball["strike_gap_mm"], 0, places=5)
        self.assertGreater(ball["before_min_mm"], 0)
        self.assertGreater(ball["after_min_mm"], 0)
        self.assertEqual(ball["overlaps"], [])

    def test_invalid_timebase_is_a_structural_error(self):
        self.shot["fps"] = 30
        (self.folder / "shot.json").write_text(json.dumps(self.shot))
        with self.assertRaisesRegex(ValueError, "timing"):
            audit(self.folder)
