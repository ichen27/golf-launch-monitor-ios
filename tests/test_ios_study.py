"""Private model staging must be explicit and reversible on incremental builds."""

import hashlib
import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from vision.ios_dual import checkpoints

STAGE = Path(__file__).resolve().parents[1] / "tests/archived-stage-fixtures.sh"


class StudyKitTests(unittest.TestCase):
    def test_stages_complete_kit_only_when_requested(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "Fixtures").mkdir()
            models = root / "kit"
            models.mkdir()
            target = root / "App/Experimental"
            files = {
                "StudySpin.json",
                "StudyFlight.json",
                "PortraitDenseBall.bin",
                "PortraitPrecisionNet.bin",
                "HorizontalDenseBall.bin",
                "HorizontalPrecisionNet.bin",
            }
            for name in files | {"dense.pt", "private.csv"}:
                (models / name).write_text(name)
            (models / "Delivery.bin").write_bytes(b"\x08\x04track\x01\x0c\x09delivery")

            def build(study, experiments="YES"):
                return subprocess.run(
                    ["bash", str(STAGE)],
                    env={
                        **os.environ,
                        "TARGET_BUILD_DIR": tmp,
                        "SRCROOT": tmp,
                        "UNLOCALIZED_RESOURCES_FOLDER_PATH": "App",
                        "CLUB_MODEL_DIR": str(models),
                        "SWINGSCOPE_EXPERIMENTS": experiments,
                        "DIMPLE_STUDY": study,
                        "DIMPLE_STUDY_DIR": str(models),
                    },
                    capture_output=True,
                )

            self.assertNotEqual(build("YES", "NO").returncode, 0)
            self.assertEqual(build("YES").returncode, 0)
            self.assertEqual(
                {p.name for p in target.iterdir()}, files | {"Delivery.bin"}
            )
            self.assertEqual(build("NO").returncode, 0)
            self.assertEqual({p.name for p in target.iterdir()}, {"Delivery.bin"})
            (models / "StudyFlight.json").unlink()
            self.assertNotEqual(build("YES").returncode, 0)
            self.assertEqual({p.name for p in target.iterdir()}, {"Delivery.bin"})

    def test_camera_export_checks_station_and_immutable_checkpoints(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            folder = root / "portrait/models"
            (folder / "ball").mkdir(parents=True)
            files = ["ball/dense-15.pt", "ball/precision.pt"]
            digests = {}
            for name in files:
                (folder / name).write_bytes(name.encode())
                digests[name] = hashlib.sha256(name.encode()).hexdigest()
            metadata = dict(version=1, mode="portrait", station="rear", sha256=digests)
            manifest = folder / "frozen.json"
            manifest.write_text(json.dumps(metadata))
            with self.assertRaisesRegex(ValueError, "Wrong frozen"):
                checkpoints(root, "portrait")
            metadata["station"] = "trailArm"
            manifest.write_text(json.dumps(metadata))
            self.assertEqual(len(checkpoints(root, "portrait")), 2)
            (folder / files[1]).write_bytes(b"wrong")
            with self.assertRaisesRegex(ValueError, "Changed portrait"):
                checkpoints(root, "portrait")
