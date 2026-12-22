"""Verify build settings using temporary, synthetic export headers and JSON."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

STAGE = Path(__file__).resolve().parents[1] / "tests/archived-stage-fixtures.sh"


class HorizontalStagingTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.bundle = self.root / "Build/Dimple.app"
        self.fixtures = self.root / "Fixtures"
        self.fixtures.mkdir()
        self.pack = self.root / "Horizontal Exports"
        self.pack.mkdir()
        # These are portable signature fixtures only, not inference models.
        for name, header in {
            "BallNet": b"patch\x01\x03\x20\x20result",
            "DenseBall": b"pair\x01\x06\x8e\x02\xe0\x03result",
            "PrecisionNet": b"pair\x01\x06\x20\x20result",
            "Delivery": b"track\x01\x0c\x09delivery",
        }.items():
            (self.pack / f"{name}.bin").write_bytes(b"\x08\x04" + header)
        spin = dict(
            version=1,
            lower=[0] * 3,
            upper=[1] * 3,
            optical=dict(
                mean=[0] * 14,
                scale=[1] * 14,
                layers=[dict(weights=[[1] * n], bias=[0]) for n in [14, 1, 1]],
            ),
            trees=[[dict(feature=-2, threshold=0, left=-1, right=-1, back=1, side=0)]]
            * 120,
        )
        (self.pack / "SpinModels.json").write_text(json.dumps(spin))

    def build(self, error=None, **settings):
        result = subprocess.run(
            ["bash", str(STAGE)],
            env=dict(
                PATH=os.environ["PATH"],
                TARGET_BUILD_DIR=str(self.bundle.parent),
                UNLOCALIZED_RESOURCES_FOLDER_PATH=self.bundle.name,
                SRCROOT=str(self.root),
                **settings,
            ),
            capture_output=True,
            text=True,
        )
        if error:
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(error, result.stderr + result.stdout)
        else:
            self.assertEqual(result.returncode, 0, result.stderr + result.stdout)

    def test_production_exports_allowlist_and_incremental_cleanup(self):
        names = {p.name for p in self.pack.iterdir()}
        for name in ("secrets.csv", "StudySpin.json", "raw.pt", "Fusion.json"):
            (self.pack / name).write_text("do not ship")
        self.build(DIMPLE_HORIZONTAL_DIR=self.pack)
        files = [p for p in self.bundle.rglob("*") if p.is_file()]
        self.assertEqual({p.name for p in files}, names)
        self.assertTrue((self.bundle / "Experimental/Delivery.bin").is_file())
        self.assertEqual(
            {p.name for p in (self.bundle / "Fixtures").iterdir()},
            names - {"Delivery.bin"},
        )
        self.build()
        self.assertFalse(any(p.exists() for p in files))

    def test_split_pack_overrides_local_models_only_in_the_bundle(self):
        external = self.root / "Club Export"
        external.mkdir()
        (self.pack / "Delivery.bin").rename(external / "Delivery.bin")
        detector = self.fixtures / "BallNet.bin"
        detector.write_bytes((self.pack / "BallNet.bin").read_bytes() + b"legacy")
        self.build(
            DIMPLE_HORIZONTAL_DIR=self.pack,
            CLUB_MODEL_DIR=external,
            SWINGSCOPE_EXPERIMENTS="NO",
        )
        installed = self.bundle / "Fixtures/BallNet.bin"
        self.assertEqual(
            installed.read_bytes(), (self.pack / "BallNet.bin").read_bytes()
        )
        self.assertTrue((self.bundle / "Experimental/Delivery.bin").is_file())
        self.build()
        self.assertTrue(installed.read_bytes().endswith(b"legacy"))
        self.assertEqual(installed.read_bytes(), detector.read_bytes())

    def test_partial_or_incompatible_pack_aborts(self):
        for path in self.pack.iterdir():
            with self.subTest(asset=path.name):
                original = path.read_bytes()
                path.unlink()
                self.build(path.name, DIMPLE_HORIZONTAL_DIR=self.pack)
                path.write_text('{"version": 0}')
                self.build(path.name, DIMPLE_HORIZONTAL_DIR=self.pack)
                path.write_bytes(original)
        spin = self.pack / "SpinModels.json"
        prior = json.loads(spin.read_bytes())
        prior["trees"][0][0]["feature"] = 0  # Missing children on a branch.
        spin.write_text(json.dumps(prior))
        self.build("invalid prior tree", DIMPLE_HORIZONTAL_DIR=self.pack)
        dense = self.pack / "DenseBall.bin"
        dense.write_bytes((self.pack / "PrecisionNet.bin").read_bytes())
        self.build(dense.name, DIMPLE_HORIZONTAL_DIR=self.pack)

    def test_standalone_club_and_legacy_fixtures(self):
        staged = self.bundle / "Experimental/Delivery.bin"
        (self.pack / "BallNet.bin").rename(self.fixtures / "BallNet.bin")
        self.build(CLUB_MODEL_DIR=self.pack)
        self.assertTrue(staged.is_file())
        self.build(CLUB_MODEL_DIR=self.pack, SWINGSCOPE_EXPERIMENTS="NO")
        self.assertFalse(staged.exists())
        self.build("Delivery.bin", CLUB_MODEL_DIR=self.fixtures)
        (self.pack / "DenseBall.bin").rename(self.fixtures / "DenseBall.bin")
        self.build("PrecisionNet.bin")

    def test_lead_fit_and_companions(self):
        fit = self.pack / "StrikeFit.json"
        fit.write_text(
            json.dumps(
                dict(
                    version=1,
                    scaleWeights=[0] * 6,
                    clubWeights={},
                    branches=[dict(count=9, rpm=[0] * 9, axis=[0] * 9)],
                )
            )
        )
        self.build(STRIKE_FIT=fit)
        self.build("STRIKE_FIT", STRIKE_NETWORK_DIR=self.pack)
        settings = dict(STRIKE_FIT=fit, STRIKE_NETWORK_DIR=self.pack)
        for name, inputs, side, outputs in [
            ("ball", 784, 28, 4),
            ("club", 3072, 32, 7),
            ("optical", 13, 0, 1),
            ("approach", 28, 0, 6),
            ("launch", 8, 0, 1),
            ("spin", 19, 0, 2),
        ]:
            self.build(f"{name}.json" if name != "approach" else None, **settings)
            layer = dict(
                op="dense", weights=[0] * (inputs * outputs), bias=[0] * outputs
            )
            network = dict(
                version=1, inputs=inputs, side=side, outputs=outputs, layers=[layer]
            )
            if name == "spin":
                network["encoding"] = "vector"
            if name == "approach":
                network["encoding"] = "standard"
            (self.pack / f"{name}.json").write_text(json.dumps(network))
        self.build(**settings)
        (self.pack / "spin.json").write_text(
            json.dumps(dict(network, encoding="unknown"))
        )
        self.build("spin.json", **settings)
        (self.pack / "ball.json").write_text(json.dumps(network))
        self.build("ball.json", **settings)
        self.build()
        self.assertFalse(
            any(p.is_file() for p in (self.bundle / "Experimental").rglob("*"))
        )
