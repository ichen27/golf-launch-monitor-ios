"""Validate the bag, sample transport and the exact study artifacts."""

import hashlib
import json
import tempfile
import unittest
import zipfile
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision.omni_equipment import club_spec
from vision.omni_phone import process_folder
from vision.omni_render import build_scene, plan_hash, save_sharp
from vision.omni_stage import pose_transforms
from vision.omni_venue import MAPS

ROOT = Path(__file__).resolve().parents[1] / "examples/omniverse/fidelity"


def load_plan(index):
    with zipfile.ZipFile(ROOT / "plans.zip") as z:
        return json.loads(z.read(f"row-{index:03}.json"))


class Fidelity(unittest.TestCase):
    def test_reference_bag(self):
        rows = json.loads((ROOT / "ground-audit.json").read_text())["rows"]
        specs = {r["club"]: club_spec(r["club"]) for r in rows}
        self.assertEqual(len(specs), 13)
        self.assertAlmostEqual(specs["7i"]["playing_m"], 0.9398)
        self.assertEqual(specs["7i"]["loft_deg"], 30)
        self.assertEqual(specs["SW"]["bounce_deg"], 12)
        self.assertEqual(specs["5W"]["lie_deg"], 57.5)
        for s in specs.values():
            self.assertLess(s["shaft_span_m"], s["playing_m"])
            self.assertGreater(s["shaft_span_m"], 0.84)

    def test_maps_and_ground_checks(self):
        lines = (ROOT / "maps/SHA256SUMS").read_text().splitlines()
        self.assertEqual({line.split()[1] for line in lines}, set(MAPS))
        for line in lines:
            digest, file = line.split()
            self.assertEqual(
                hashlib.sha256((ROOT / "maps" / file).read_bytes()).hexdigest(), digest
            )
        report = json.loads((ROOT / "ground-audit.json").read_text())
        rows = report["rows"]
        self.assertEqual(sum(r["ground_ok"] for r in rows), 125)
        self.assertEqual(
            sum(r["ground_ok"] and r["split"] == "train" for r in rows), 84
        )
        checks = json.loads((ROOT / "stage-checks.json").read_text())
        for k in (0, 25, 71, 72, 80, 89):
            row = rows[k]
            self.assertTrue(row["ground_ok"])
            self.assertEqual(row["split"], "train")
            p = load_plan(k)
            self.assertFalse(
                {"delivery", "launch", "control", "event", "split"} & p.keys()
            )
            self.assertEqual(p["interaction"]["kind"], row["response"])
            self.assertEqual(p["equipment"], club_spec(row["club"]))
            self.assertEqual(checks[f"{k}/impact.usdc"]["plan_hash"], plan_hash(p))
            self.assertEqual((len(p["frames"]), len(p["frames"][0])), (16, 8))
            self.assertEqual(p["phone"]["focal_px"], p["camera"]["focal"])
            sample = p["frames"][6][3]
            matrix = pose_transforms(sample, k in (0, 80))[2]
            np.testing.assert_allclose(
                matrix[3, :3], np.array([1, -1, 1]) * sample["socket"]
            )
            for name in ("ball", "head", "shaft", "socket"):
                self.assertTrue(np.isfinite(sample[name]).all())

    @unittest.skipUnless(find_spec("cv2"), "optional OpenCV")
    def test_sharp_rgb_and_excluded_ground(self):
        import cv2

        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            rgba = np.arange(4 * 11 * 13, dtype=np.uint8).reshape(11, 13, 4)
            rgb = rgba[:, :, :3]
            save_sharp(folder, 1, 2, rgb)
            got = cv2.imread(str(folder / "sharp-001-02.png"))
            np.testing.assert_array_equal(got[:, :, ::-1], rgb)
            with self.assertRaises(FileExistsError):
                save_sharp(folder, 1, 2, rgb)
            (folder / "plan.json").write_text(
                json.dumps({"interaction": {"training_ok": False}})
            )
            with self.assertRaisesRegex(ValueError, "Ground screen failed"):
                process_folder(folder, folder / "out")
            self.assertFalse((folder / "out").exists())

    @unittest.skipUnless(find_spec("pxr"), "optional OpenUSD")
    def test_volume_independent_of_tessellation_formula(self):
        from pxr import Usd

        stage = Usd.Stage.CreateInMemory()
        plan = load_plan(0)
        update = build_scene(stage, plan)
        update(plan["frames"][6][3])
        # Independently integrate tetrahedra on the capped crown's triangles.
        # The striking plane lies at x=0 and contributes no signed volume.
        prim = stage.GetPrimAtPath("/World/Head/Crown")
        points = np.array(prim.GetAttribute("points").Get(), dtype=np.float64)
        faces = np.array(prim.GetAttribute("faceVertexIndices").Get())
        offset = volume = 0
        for n in prim.GetAttribute("faceVertexCounts").Get():
            poly = points[faces[offset : offset + n]]
            volume += np.sum(np.cross(poly[1:-1], poly[2:]) @ poly[0]) / 6
            offset += n
        self.assertAlmostEqual(abs(volume) * 1e6, 460, places=3)
        self.assertIsNotNone(stage.GetAttributeAtPath("/World/Apparel.points").Get())
        self.assertTrue(stage.GetPrimAtPath("/World/Head/Scuffs"))
        self.assertTrue(stage.GetPrimAtPath("/World/Head/Weight"))

    @unittest.skipUnless(find_spec("pxr"), "optional OpenUSD")
    def test_bundle_opens_without_external_files(self):
        from pxr import Usd, UsdUtils

        with tempfile.TemporaryDirectory() as folder:
            with zipfile.ZipFile(ROOT / "course-swing.zip") as z:
                self.assertEqual(
                    set(z.namelist()),
                    {"course-swing.usdc", "SOURCES.md"}
                    | {
                        "maps/" + n
                        for n in json.loads((ROOT / "stage-checks.json").read_text())[
                            "71/motion.usdc"
                        ]["maps"]
                    },
                )
                z.extractall(folder)
            path = str(Path(folder) / "course-swing.usdc")
            stage = Usd.Stage.Open(path)
            self.assertEqual(stage.GetEndTimeCode(), 720)
            self.assertEqual(stage.GetTimeCodesPerSecond(), 240)
            self.assertEqual(
                stage.GetAttributeAtPath("/World/Golfer.points").GetNumTimeSamples(),
                199,
            )
            self.assertFalse(UsdUtils.ComputeAllDependencies(path)[2])
