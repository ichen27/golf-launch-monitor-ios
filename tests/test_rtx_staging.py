"""Exercise the optional iOS build phase using only generated signature fixtures."""

import json
import os
import struct
import subprocess
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from iOS.Tools import stage_rtx as rtx
from iOS.Tools.shared_schema import fingerprint

STAGE = Path(__file__).resolve().parents[1] / "tests/archived-stage-fixtures.sh"


def fixtures(folder):
    def put(name, data):
        path = folder / name
        path.parent.mkdir(exist_ok=True, parents=True)
        path.write_bytes(data)

    def layers(widths):
        return [
            dict(weights=[[0] * n] * m, bias=[0] * m)
            for n, m in zip(widths, widths[1:])
        ]

    networks = dict(
        delivery=layers([57, 64, 48, 7]), correction=layers([69, 64, 48, 2])
    )
    model = dict(version=1, modelID=fingerprint(networks), **networks)
    put("SharedImpact.json", json.dumps(model).encode())
    for key, signature in rtx.SHAPES.items():
        put(key, b"".join(signature) + b"result")
    for i, view in enumerate(rtx.VIEWS):
        header = json.dumps(dict(view=view)).encode()
        put(
            f"metrics/{view}.bin",
            b"RTXMEAS1" + struct.pack("<I", len(header)) + header + b"tree",
        )
        put(
            f"temporal/{view}-register.bin",
            struct.pack("<4sI", b"RTR1", i) + bytes(1000),
        )
        for arm, width in (("single", 33), ("temporal", 429)):
            put(
                f"temporal/{view}-{arm}.bin",
                struct.pack("<4sIII", b"RTG1", i, width, 48) + b"tree",
            )


class RTXStageTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.pack = self.root / "Model Exports"
        self.resources = self.root / "Dimple.app"
        self.resources.mkdir()
        (self.root / "Fixtures").mkdir()
        fixtures(self.pack)

    def build(self, requested):
        subprocess.run(
            ["bash", str(STAGE)],
            env=dict(
                PATH=os.environ["PATH"],
                TARGET_BUILD_DIR=str(self.root),
                UNLOCALIZED_RESOURCES_FOLDER_PATH=self.resources.name,
                SRCROOT=str(self.root),
                DIMPLE_RTX_DIR=str(self.pack) if requested else "",
            ),
            check=True,
        )

    def test_round_trip_and_incremental_opt_out(self):
        rtx.seal(self.pack)
        self.build(True)
        target = self.resources / "RTX"
        self.assertEqual(len(rtx.FILES), 32)
        for key in [*rtx.FILES, rtx.MANIFEST]:
            self.assertEqual(
                (target / key).read_bytes(), (self.pack / key).read_bytes()
            )
        (target / "stale").touch()
        self.build(True)
        self.assertFalse((target / "stale").exists())
        self.build(False)
        self.assertFalse(target.exists())
        self.assertTrue((self.pack / rtx.MANIFEST).exists())

    def test_missing_header_and_replaced_checkpoint(self):
        rtx.seal(self.pack)
        file = self.pack / "joint.bin"
        file.write_bytes(file.read_bytes() + b"changed")
        with self.assertRaisesRegex(ValueError, "Changed sealed"):
            rtx.stage(self.resources, self.pack)
        file.unlink()
        with self.assertRaisesRegex(ValueError, "Missing"):
            rtx.stage(self.resources, self.pack)
        self.assertFalse((self.resources / "RTX").exists())

    def test_unexpected_file_and_link_rejected(self):
        hidden = self.pack / "run.txt"
        hidden.touch()
        with self.assertRaisesRegex(ValueError, "Unexpected"):
            rtx.seal(self.pack)
        hidden.unlink()
        file = self.pack / "joint.bin"
        file.unlink()
        file.symlink_to(self.pack / "ball/trail/DenseBall.bin")
        with self.assertRaisesRegex(ValueError, "Linked"):
            rtx.seal(self.pack)

    def test_camera_positions_cannot_be_swapped_before_sealing(self):
        wrong = self.pack / "temporal/trail-single.bin"
        wrong.write_bytes((self.pack / "temporal/lead-single.bin").read_bytes())
        with self.assertRaisesRegex(ValueError, "Wrong position"):
            rtx.seal(self.pack)

    def test_manifest_does_not_authorize_arbitrary_paths(self):
        rtx.seal(self.pack)
        path = self.pack / rtx.MANIFEST
        data = json.loads(path.read_text())
        data["files"]["../private"] = "000"
        path.write_text(json.dumps(data))
        with self.assertRaisesRegex(ValueError, "manifest"):
            rtx.stage(self.resources, self.pack)

    def test_unknown_manifest_version_rejected(self):
        rtx.seal(self.pack)
        path = self.pack / rtx.MANIFEST
        data = json.loads(path.read_text())
        data["version"] = True
        path.write_text(json.dumps(data))
        with self.assertRaisesRegex(ValueError, "manifest"):
            rtx.stage(self.resources, self.pack)
