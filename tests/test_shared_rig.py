"""A room can move the entire golfer, but it cannot substitute a club."""

import hashlib
import json
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path
from unittest.mock import patch

from vision import shared_rig

SHOT = dict(ball_m=[0.038, 0.021335, 0.8], impact=324)


class SharedRigTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.src = Path(folder.name)
        self.output = self.src / "Rig"
        pins = {}
        for name in shared_rig.SOURCES:
            file = self.src / name if name == "shot.json" else self.src / "Scene" / name
            file.parent.mkdir(exist_ok=True, parents=True)
            file.write_text(json.dumps(SHOT) if name == "shot.json" else name)
            pins[name] = hashlib.sha256(file.read_bytes()).hexdigest()
        self.enterContext(patch.object(shared_rig, "SOURCES", pins))

    def export_fixture(self):
        with patch.object(shared_rig, "_audit"):
            return shared_rig.export(self.src, self.output)

    def test_relocation_does_not_change_identity(self):
        manifest = self.export_fixture()
        relocated = self.src / "moved"
        self.output.rename(relocated)
        self.assertEqual(shared_rig.verify(relocated), manifest)
        self.assertEqual(manifest["ball_center_m"], [0, 0, 0.021335])

    def test_reject_unapproved_source_before_writing(self):
        (self.src / "Scene/assets/7i_R.usdc").write_bytes(b"another club")
        with self.assertRaisesRegex(ValueError, "range source"):
            shared_rig.export(self.src, self.output)
        self.assertFalse(self.output.exists())

    def test_detect_substitution_even_with_recalculated_manifest(self):
        manifest = self.export_fixture()
        for name in manifest["files"]:
            with self.subTest(name=name):
                p = self.output / name
                orig = p.read_bytes()
                p.write_bytes(b"unverified data")
                manifest["files"][name] = hashlib.sha256(p.read_bytes()).hexdigest()
                (self.output / "manifest.json").write_text(json.dumps(manifest))
                with self.assertRaisesRegex(ValueError, "asset|layer"):
                    shared_rig.verify(self.output)
                p.write_bytes(orig)
        with self.assertRaisesRegex(ValueError, "manifest"):
            shared_rig.verify(self.output)

    @unittest.skipUnless(find_spec("pxr"), "Requires OpenUSD")
    def test_equipment_groups_are_typed_without_extra_transforms(self):
        from pxr import Sdf

        self.export_fixture()
        layer = Sdf.Layer.FindOrOpen(str(self.output / "Actor.usda"))
        for name in ("Hands", "Shaft", "Head"):
            spec = layer.GetPrimAtPath("/PlayerIron/Equipment/" + name)
            self.assertEqual(spec.typeName, "Xform")
            self.assertFalse(spec.attributes)

    @unittest.skipUnless(find_spec("pxr"), "Requires OpenUSD")
    def test_rigid_transform_uses_ground_under_ball_as_pivot(self):
        from pxr import Gf, Usd, UsdGeom

        self.export_fixture()
        # Isolate the parent transform from this fixture's placeholder references.
        stage = Usd.Stage.OpenMasked(
            str(self.output / "Actor.usda"),
            Usd.StagePopulationMask(["/PlayerIron/__pivot"]),
        )
        self.assertEqual(UsdGeom.GetStageUpAxis(stage), "Z")
        self.assertEqual(UsdGeom.GetStageMetersPerUnit(stage), 1)
        self.assertEqual(stage.GetTimeCodesPerSecond(), 240)
        self.assertEqual(stage.GetEndTimeCode(), 592)
        mat = UsdGeom.Xformable(stage.GetDefaultPrim()).ComputeLocalToWorldTransform(0)
        self.assertEqual(
            mat.Transform(Gf.Vec3d(*SHOT["ball_m"])), Gf.Vec3d(0, 0, 0.021335)
        )
        self.assertEqual(mat.TransformDir(Gf.Vec3d(1, 0, 0)), Gf.Vec3d(0, 1, 0))
        self.assertEqual(mat.GetDeterminant(), 1)

    @unittest.skipUnless(find_spec("pxr"), "Requires OpenUSD")
    def test_relocated_range_contains_one_rig_and_relative_venue_dependencies(self):
        from pxr import Gf, Sdf, Usd, UsdGeom, UsdUtils

        source = self.src / "Scene"
        (source / "venue").mkdir()
        (source / "venue/fixture.hdr").write_bytes(b"fixture")

        def new(file):
            path = source / file
            path.unlink(missing_ok=True)
            s = Usd.Stage.CreateNew(str(path))
            s.SetTimeCodesPerSecond(240)
            return s

        animation = new("animated/Iron.usdc")
        for name, asset in (("Golfer", "blue_R"), ("Equipment", "7i_R")):
            path = f"assets/{asset}.usdc"
            model = new(path)
            model.SetDefaultPrim(UsdGeom.Xform.Define(model, "/" + name).GetPrim())
            if name == "Equipment":
                for mesh in ("Hands/Lead", "Hands/Trail", "Head/Blade", "Shaft/Grip"):
                    UsdGeom.Mesh.Define(model, "/Equipment/" + mesh)
            model.GetRootLayer().Save()
            animation.DefinePrim("/" + name).GetReferences().AddReference("../" + path)
        op = UsdGeom.Xformable(animation.GetPrimAtPath("/Equipment")).AddTranslateOp()
        op.Set(Gf.Vec3d(0, 0, 0), 0)
        op.Set(Gf.Vec3d(0, 1, 0), 592)
        animation.GetRootLayer().Save()
        venue = new("daylight.usdc")
        player = UsdGeom.Xform.Define(venue, "/World/PlayerIron")
        player.AddRotateXOp().Set(90)
        for name in ("Golfer", "Equipment"):
            venue.DefinePrim("/World/PlayerIron/" + name).GetReferences().AddReference(
                "./animated/Iron.usdc", "/" + name
            )
        venue.GetPrimAtPath("/World").CreateAttribute(
            "map", Sdf.ValueTypeNames.Asset
        ).Set(Sdf.AssetPath("./venue/fixture.hdr"))
        venue.GetRootLayer().Save()
        stage = new("Views.usda")
        stage.GetRootLayer().subLayerPaths = ["./daylight.usdc"]
        stage.GetRootLayer().Save()
        for f in source.glob("*/*.usdc"):
            shared_rig.SOURCES[f.relative_to(source).as_posix()] = hashlib.sha256(
                f.read_bytes()
            ).hexdigest()
        package = self.src / "bundle"
        self.output = package / "Rig"
        self.export_fixture()
        with self.assertRaisesRegex(ValueError, "siblings"):
            shared_rig.assemble_range(self.src, self.output, self.src / "Range")
        shared_rig.assemble_range(self.src, self.output, package / "Range")
        moved = self.src / "moved"
        package.rename(moved)
        path = str(moved / "Range/Views.usda")
        layers, maps, missing = UsdUtils.ComputeAllDependencies(path)
        self.assertFalse(missing)
        self.assertEqual(len(layers), 6)
        self.assertEqual(len(maps), 1)
        stage = Usd.Stage.Open(path)
        self.assertTrue(
            UsdGeom.Mesh.Get(stage, "/World/PlayerIron/Actor/Equipment/Head/Blade")
        )
        self.assertFalse(stage.GetPrimAtPath("/World/PlayerIron/Equipment"))
