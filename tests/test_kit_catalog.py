"""The offline gallery and editable asset inventory must match the Unity project."""

import argparse
import copy
import json
import unittest

from examples.kit import pack


class CatalogTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.spec = json.loads((pack.ROOT / "catalog.json").read_text())
        cls.entries = pack.build(cls.spec)

    def test_browser_inventory_matches_project(self):
        self.assertTrue(
            pack.script(self.entries) == pack.DATA.read_text(),
            "Refresh the asset library with python3 examples/kit/pack.py --update",
        )
        html = (pack.ROOT / "index.html").read_text()
        self.assertEqual(html.count(pack.SCRIPT), 1)
        self.assertEqual(html.count("const images = {};"), 1)

    def test_real_prefab_dependencies_are_resolved(self):
        tree = next(e for e in self.entries if e["name"] == "Wind Cypress")
        self.assertIn("CoastalKit/Grove.shader", tree["dependencies"])
        self.assertIn(
            "CoastalKit/Generated/Textures/Cypress sprig.png", tree["dependencies"]
        )
        self.assertEqual(len(tree["previous"]), 2)
        refs = pack.unity_index(pack.ASSETS)
        with self.assertRaisesRegex(ValueError, "missing kit asset"):
            pack.dependencies(
                tree["source"],
                pack.ASSETS,
                {k: v for k, v in refs.items() if not v.endswith(".mat")},
            )

    def test_shared_turf_systems_have_reuse_cards(self):
        for source in ("TurfSurface.cs", "CloseGrass.cs"):
            with self.subTest(source=source):
                spec = copy.deepcopy(self.spec)
                spec["components"] = [
                    e for e in spec["components"] if e["source"] != source
                ]
                with self.assertRaisesRegex(ValueError, "Unlisted rendering component"):
                    pack.build(spec)

    def test_packed_gallery_can_pin_project_and_source_links(self):
        ref = "0123456789abcdef" * 2 + "01234567"
        html = pack.offline([], ref)
        self.assertIn(f'const sourceRef = "{ref}";', html)
        self.assertNotIn(pack.SOURCE_REF, html)
        self.assertIn(pack.SOURCE_REF, pack.offline([]))
        with self.assertRaises(argparse.ArgumentTypeError):
            pack.offline([], 'main";')

    def test_comparison_requires_both_original_views(self):
        spec = copy.deepcopy(self.spec)
        item = next(e for e in spec["components"] if e.get("previous"))
        item["previous"].pop()
        with self.assertRaisesRegex(ValueError, "Two distinct previous images"):
            pack.build(spec)

    def test_missing_entry_and_duplicate_are_rejected(self):
        spec = copy.deepcopy(self.spec)
        item = spec["prefabs"].pop()
        with self.assertRaisesRegex(ValueError, "Prefab catalog mismatch"):
            pack.build(spec)
        spec["prefabs"].extend([item, item])
        with self.assertRaisesRegex(ValueError, "Duplicate entry"):
            pack.build(spec)

    def test_no_missing_or_external_previews(self):
        for invalid in ("missing.jpg", "../README.md"):
            with self.subTest(invalid=invalid):
                spec = copy.deepcopy(self.spec)
                spec["components"][0]["views"][0] = invalid
                with self.assertRaisesRegex(ValueError, "invalid library file"):
                    pack.build(spec)
