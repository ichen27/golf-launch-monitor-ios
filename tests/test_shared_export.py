"""Exercise both shared impact export layouts with small synthetic weights."""

import importlib.util
import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from iOS.Tools.shared_schema import fingerprint
from vision.shared_coreml import export

STAGE = Path(__file__).resolve().parents[1] / "tests/archived-stage-fixtures.sh"


def fixture(version):
    def layers(width, outputs):
        shape = [width, 64, 48, outputs]
        result = []
        for n, m in zip(shape, shape[1:]):
            weights = [[0] * n for _ in range(m)]
            # The final channels, including v2 confidence, must affect the result.
            weights[0] = [(i + 1) / (10 * n) for i in range(n)]
            result.append(dict(weights=weights, bias=[0] * m))
        return result

    width = 57 if version == 1 else 67
    pair = dict(delivery=layers(width, 7), correction=layers(width + 12, 2))
    return dict(version=version, modelID=fingerprint(pair), **pair)


class SharedExportTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        (self.root / "Fixtures").mkdir()
        self.source = self.root / "SharedImpact.json"
        self.staged = self.root / "app/Experimental/SharedImpact.json"

    def stage(self):
        return subprocess.run(
            ["bash", str(STAGE)],
            env=dict(
                PATH=os.environ["PATH"],
                TARGET_BUILD_DIR=str(self.root),
                SRCROOT=str(self.root),
                UNLOCALIZED_RESOURCES_FOLDER_PATH="app",
                DIMPLE_SHARED_IMPACT=str(self.source),
            ),
            capture_output=True,
            text=True,
        )

    def test_confidence_upgrade_and_rollback(self):
        for version in (1, 2, 1):
            self.source.write_text(json.dumps(fixture(version)))
            staged = self.stage()
            self.assertEqual(staged.returncode, 0, staged.stderr)
            self.assertEqual(self.staged.read_bytes(), self.source.read_bytes())

    def test_incompatible_networks_rejected_before_publication(self):
        self.source.write_text(json.dumps(fixture(2)))
        self.assertEqual(self.stage().returncode, 0)
        original = self.staged.read_bytes()
        for version, delivery, correction in [
            (2, 1, 2),
            (2, 2, 1),
            (1, 2, 2),
            (3, 2, 2),
        ]:
            with self.subTest(
                version=version, delivery=delivery, correction=correction
            ):
                pair = dict(
                    delivery=fixture(delivery)["delivery"],
                    correction=fixture(correction)["correction"],
                )
                # A valid digest must not mask the wrong input width.
                model = dict(version=version, modelID=fingerprint(pair), **pair)
                self.source.write_text(json.dumps(model))
                result = self.stage()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("SharedImpact.json", result.stderr)
                self.assertEqual(self.staged.read_bytes(), original)
                target = self.root / "coreml"
                with self.assertRaises(ValueError):
                    export(self.source, target)
                self.assertFalse(target.exists())

    @unittest.skipUnless(importlib.util.find_spec("coremltools"), "needs coremltools")
    def test_serialized_pair_keeps_feature_widths_and_version(self):
        import coremltools as ct

        for version, width in ((1, 57), (2, 67)):
            model = fixture(version)
            self.source.write_text(json.dumps(model))
            target = self.root / f"models-{version}"
            export(self.source, target)
            for name, size in (("delivery", width), ("correction", width + 12)):
                spec = ct.utils.load_spec(str(target / f"{name}.mlmodel"))
                metadata = spec.description.metadata.userDefined
                self.assertEqual(metadata["impactVersion"], str(version))
                self.assertEqual(metadata["modelID"], model["modelID"])
                self.assertEqual(metadata["network"], name)
                self.assertEqual(
                    list(spec.description.input[0].type.multiArrayType.shape), [size]
                )
