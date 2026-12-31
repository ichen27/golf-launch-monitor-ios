"""Only current scene exports may cross the Xcode build boundary."""

import hashlib
import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from iOS.Tools import stage_current as staging
from vision import model_source, omni_eval


class CurrentStagingTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.app = self.root / "Dimple.app"
        self.fixtures = self.root / "Fixtures"
        self.fixtures.mkdir()
        self.stage({})

    def stage(self, env):
        staging.stage(self.root, self.app, env)

    def test_swift_receipt_pins_match_the_checked_release(self):
        path = Path(staging.__file__).parents[1] / "Core/FlightDetector.swift"
        swift = path.read_text().split("struct FlightDetector {")[0]
        for value in (
            model_source.SOURCE,
            omni_eval.RELEASE,
            omni_eval.RIG_ID,
            omni_eval.EXPANSION_PLAN,
            *omni_eval.BAG_OFFSETS,
            *omni_eval.PINNED.values(),
        ):
            self.assertIn(f'"{value}"', swift)

    def test_prevent_reusing_old_packs_or_weights(self):
        paths = [
            "Experimental/Strike/club.json",
            "Portrait/PortraitZone.bin",
            "RTX/joint.bin",
            "FlightDetector.json",
            "LeadTemporal.json",
            "Fixtures/SpinModels.json",
            "Fixtures/BallNet.bin",
            "Fixtures/DenseBall.bin",
            "Fixtures/PrecisionNet.bin",
            "Fixtures/FoamModel.json",
            "Fixtures/FoamExtended.json",
            "fit.json",
            "flight-detector-receipt.json",
        ]
        for name in paths:
            target = self.app / name
            target.parent.mkdir(exist_ok=True, parents=True)
            target.write_bytes(b"deprecated")
        self.stage({"DIMPLE_STUDY": "NO", "SWINGSCOPE_EXPERIMENTS": "NO"})
        self.assertFalse(any((self.app / name).exists() for name in paths))
        for key in (*staging.DEPRECATED, "DIMPLE_STUDY", "SWINGSCOPE_EXPERIMENTS"):
            with (
                self.subTest(key=key),
                self.assertRaisesRegex(ValueError, "Deprecated"),
            ):
                self.stage({key: "YES"})

    def test_model_cannot_enter_through_fixture_folder(self):
        for name in (
            "SpinModels.json",
            "BallNet.bin",
            "FoamModel.json",
            "LeadTemporal.json",
        ):
            path = self.fixtures / name
            path.write_bytes(b"old")
            with self.assertRaisesRegex(ValueError, "fixture"):
                self.stage({})
            path.unlink()

    def test_private_exports_must_be_verified_together(self):
        model = self.root / "FlightDetector.json"
        model.write_text(
            json.dumps(dict(schema=model_source.NATIVE, detector=[1], refinement=[1]))
        )
        env = {"DIMPLE_FLIGHT_DETECTOR": str(model)}
        with self.assertRaisesRegex(ValueError, "receipt"):
            self.stage(env)
        receipt = dict(
            **model_source.provenance([omni_eval.EXPANSION_PLAN]),
            detector=hashlib.sha256(model.read_bytes()).hexdigest(),
            schema=model_source.NATIVE,
            manifests=["a" * 64],
            bridge="b" * 64,
            trainer="c" * 64,
            components=40,
            matched=13,
            sweep_components=0,
            private_metadata="never ship",
        )
        name = "flight-detector-receipt.json"
        (self.root / name).write_text(json.dumps(receipt))
        self.stage(env)
        self.assertEqual((self.app / model.name).read_bytes(), model.read_bytes())
        stamp = json.loads((self.app / name).read_bytes())
        self.assertEqual(set(stamp), {"training_source", "scene", "detector", "plans"})
        for other in ("DIMPLE_LEAD_TEMPORAL", "DIMPLE_SPIN_MODEL"):
            with self.assertRaises(ValueError):
                self.stage(dict(env, **{other: str(model)}))
            self.assertFalse((self.app / model.name).exists())
        model.write_bytes(model.read_bytes() + b" ")
        with self.assertRaisesRegex(ValueError, "receipt"):
            self.stage(env)

    def test_camera_host_without_training_checkout_can_stage_replays(self):
        tools = self.root / "Tools"
        tools.mkdir()
        for script in ("stage-models.sh", "stage_current.py"):
            (tools / script).write_bytes(
                Path(staging.__file__).with_name(script).read_bytes()
            )
        profile = self.fixtures / "FlightProfile.json"
        profile.write_text("[1,2,3,4,5]")
        voice = self.root / "audio"
        voice.mkdir()
        (voice / "state.ready.mp3").write_bytes(b"prompt")
        (voice / "log.json").write_text("{}")
        subprocess.run(
            ["bash", str(tools / "stage-models.sh")],
            check=True,
            env=dict(
                PATH=os.environ["PATH"],
                SRCROOT=str(self.root),
                TARGET_BUILD_DIR=str(self.root),
                UNLOCALIZED_RESOURCES_FOLDER_PATH=self.app.name,
                DIMPLE_VOICE_DIR=str(voice),
            ),
        )
        self.assertEqual(
            (self.app / "Fixtures" / profile.name).read_bytes(), profile.read_bytes()
        )
        self.assertEqual(
            [x.name for x in (self.app / "DimpleVoice").iterdir()], ["state.ready.mp3"]
        )
