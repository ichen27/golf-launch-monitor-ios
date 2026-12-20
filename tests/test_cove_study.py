"""Check the published range study on ordinary CI runners without an editor."""

import io
import json
import unittest
from pathlib import Path
from zipfile import ZipFile

import numpy as np

from studies.cove.terrain import height

ROOT = Path(__file__).resolve().parents[1]
MEDIA = ROOT / "studies/cove/media"


class CoveStudy(unittest.TestCase):
    def test_shot_matches_archived_carry_and_surface(self):
        frames = json.loads((MEDIA / "frames.json").read_text())
        self.assertEqual(len(frames), 264)
        drive = json.loads((MEDIA.parent / "Unity/driver.json").read_text())
        self.assertEqual(
            (drive["club"], drive["power"], drive["speed"]), ("Driver", 100, 158)
        )
        self.assertAlmostEqual(drive["carry"], 235.51135, places=4)
        x, y, z = np.array([f["ball"] for f in frames]).T
        clearance = y - height(x, z) - 0.04267 / (2 * 0.9144)
        self.assertGreaterEqual(clearance.min(), -1e-6)
        self.assertAlmostEqual(z[180], drive["carry"], places=4)
        self.assertLess(abs(clearance[180]), 1e-4)
        self.assertGreater(max(clearance[181:]), 0.2)
        self.assertTrue(np.allclose(clearance[240:], 0, atol=1e-4))
        self.assertTrue(np.allclose(z[240:], z[240]))
        self.assertGreater(z[240], z[180])
        for p in frames:
            eye, aim, ball = (np.array(p[k]) for k in ("eye", "aim", "ball"))
            front = aim - eye
            front /= np.linalg.norm(front)
            right = np.cross([0, 1, 0], front)
            right /= np.linalg.norm(right)
            up = np.cross(front, right)
            delta = ball - eye
            limit = np.dot(delta, front) * np.tan(np.radians(p["fov"] * 0.5))
            self.assertGreater(limit, abs(delta @ up))
            self.assertGreater(limit * 16 / 9, abs(delta @ right))

    def test_portable_study(self):
        report = json.loads((MEDIA / "review.json").read_text())
        self.assertEqual(len(set(report["pieces"])), 35)
        self.assertEqual(report["pieces"], report["accepted"])
        with ZipFile(MEDIA / "Components.zip") as components:
            self.assertIsNone(components.testzip())
            self.assertEqual(
                json.loads(components.read("Components/review.json")), report
            )
            for name in report["accepted"]:
                for angle in range(2):
                    path = f"Components/Views/{name}-{angle}.jpg"
                    self.assertGreater(components.getinfo(path).file_size, 1000)
        with ZipFile(MEDIA / "Cove.zip") as z:
            self.assertIsNone(z.testzip())
            self.assertTrue(
                all(
                    s.startswith("Cove/") and ".." not in Path(s).parts
                    for s in z.namelist()
                )
            )
            for entry in [
                "Cove.uproject",
                "Cove.usda",
                "Components.usdc",
                "frames.json",
                "Ryegrass.png",
                "Capture/native_geometry.py",
                "Capture/capture.py",
                "Capture/finishes.py",
                "Capture/render_cove.py",
                "Ground.jpg",
                "Sky.jpg",
            ]:
                self.assertGreater(z.getinfo("Cove/" + entry).file_size, 100)
            self.assertNotIn(b"SecurityToken", z.read("Cove/Config/DefaultEngine.ini"))
            self.assertEqual(
                json.loads(z.read("Cove/frames.json")),
                json.loads((MEDIA / "frames.json").read_text()),
            )
            for file in (
                "capture.py",
                "finishes.py",
                "render_cove.py",
                "native_geometry.py",
            ):
                root = (
                    MEDIA.parent
                    if file == "native_geometry.py"
                    else MEDIA.parent / "unreal"
                )
                self.assertEqual(
                    z.read("Cove/Capture/" + file), (root / file).read_bytes()
                )
            with ZipFile(io.BytesIO(z.read("Cove/CoveMeshes.zip"))) as geometry:
                manifest = json.loads(geometry.read("manifest.json"))
                self.assertEqual(len({m["name"] for m in manifest}), 33)
                self.assertEqual(sum(len(m["poses"]) for m in manifest), 1849)
                self.assertEqual(sum(m["surface"] == "ground" for m in manifest), 19)
                for m in manifest:
                    self.assertGreater(
                        geometry.getinfo(m["name"] + ".vertices").file_size, 0
                    )
                    self.assertGreater(
                        geometry.getinfo(m["name"] + ".indices").file_size, 0
                    )
            scene = z.read("Cove/Cove.usda").decode()
            self.assertIn("endTimeCode = 263", scene)
            self.assertIn("timeCodesPerSecond = 24", scene)
            self.assertIn("metersPerUnit = 0.01", scene)
            self.assertNotIn("/Volumes/", scene)
            self.assertNotIn("/Users/", scene)
            self.assertEqual(
                list(json.loads(z.read("Cove/Details.json")).values()),
                json.loads((MEDIA / "stills.json").read_text()),
            )
        for file in (
            "Drive.mp4",
            "index.html",
            "tee.jpg",
            "address.jpg",
            "climb.jpg",
            "flight.jpg",
            "landing.jpg",
            "finish.jpg",
            "bunker.jpg",
            "green.jpg",
            "pond.jpg",
            "specimens.jpg",
            "surfaces.jpg",
            "bunkers.jpg",
        ):
            self.assertGreater((MEDIA / file).stat().st_size, 1000)
