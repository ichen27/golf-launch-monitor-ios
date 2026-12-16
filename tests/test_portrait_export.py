"""Check the native trail-arm export without private clips, weights or labels."""

import io
import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

import numpy as np

from flight import RADIUS
from vision.dual_data import crop_at, setup
from vision.dual_features import launch
from vision.dual_model import save
from vision.portrait_export import HEADS, export
from vision.portrait_native.run import predict, validate_models


def split(feature, threshold, left, right):
    return (
        np.array(
            [
                [feature, threshold, 1, 2, *left],
                [-2, -2, -1, -1, *left],
                [-2, -2, -1, -1, *right],
            ]
        ),
        np.array([0]),
    )


def fixture():
    values = [90, 20, 0, 70, 23, -1, 2, -3, 1, -2]
    models = {f"target{i}": split(13, 35, [v], [0]) for i, v in enumerate(values)}
    # First centroid, last brightness, estimated dynamic loft and face-to-path.
    models["target3"] = split(19, -1, [70], [85])
    models["target4"] = split(98, 0.8, [18], [23])
    models["contactRate"] = split(6, 20, [3400], [5400])
    models["contactAxis"] = split(13, 0, [0, 1], [-0.5, np.sqrt(0.75)])
    return models


class PortraitExportTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.folder = Path(directory.name)
        self.binary = self.folder / "PortraitSolver.bin"
        (self.folder / "ball").mkdir()
        for name in ("precision.pt", "dense-15.pt"):
            (self.folder / "ball" / name).write_bytes(b"fixture")
        self.blend = np.array([0.15, 0.2, 0.25])
        self.models = fixture()

    def freeze(self, mode="portrait"):
        save(self.folder, self.models, self.blend, mode, {})

    def test_layout_and_hash_check(self):
        self.freeze()
        export(self.folder, self.binary)
        data = self.binary.read_bytes()
        magic, *blend, count = struct.unpack_from("<8s3dI", data)
        self.assertEqual(magic, b"DTPS0001")
        np.testing.assert_array_equal(blend, self.blend)
        cursor = 36 + count * 32
        for name in HEADS:
            self.assertEqual(struct.unpack_from("<III", data, cursor), (1, 3, 0))
            cursor += 12
            stride = 24 if name == "contactAxis" else 16
            feature, right, threshold = struct.unpack_from("<iid", data, cursor)
            node = self.models[name][0][0]
            self.assertEqual((feature, right, threshold), (node[0], 2, node[1]))
            cursor += stride * 3
        self.assertEqual(cursor, len(data))
        (self.folder / "ball/precision.pt").write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "Changed model"):
            export(self.folder, self.binary)

    def test_wrong_station(self):
        self.freeze("horizontal")
        with self.assertRaisesRegex(ValueError, "Wrong camera"):
            export(self.folder, self.binary)

    def test_reject_cross_tree_jump_and_invalid_blend(self):
        self.models["target2"][0][0, 3] = 3
        self.freeze()
        with self.assertRaisesRegex(ValueError, "split"):
            export(self.folder, self.binary)
        self.assertFalse(self.binary.exists())
        manifest = self.folder / "frozen.json"
        data = json.loads(manifest.read_text())
        data["blend"] = [1.01, 0, 1]
        manifest.write_text(json.dumps(data))
        with self.assertRaisesRegex(ValueError, "blend"):
            export(self.folder, self.binary)

    def test_command_line_requires_the_full_model_set_and_rejects_wrong_headers(self):
        with self.assertRaisesRegex(ValueError, "Missing asset"):
            validate_models(self.folder)
        for name in ("Setup", "Dense", "Precision", "Solver"):
            (self.folder / f"Portrait{name}.bin").write_bytes(b"fixture")
        with self.assertRaisesRegex(ValueError, "solver"):
            validate_models(self.folder)
        self.freeze()
        export(self.folder, self.binary)
        validate_models(self.folder)

    def test_command_line_only_transmits_calibration_and_pixels(self):
        meta = dict(
            mode="portrait",
            station="trailArm",
            club="7i",
            eye=[1, 2, 3],
            matrix=np.eye(3).tolist(),
            focal=677,
            offset=[0, 0],
            address=[200, 100],
            scan=0.004,
            exposure=0.001,
            answer="withheld",
        )
        pixels = np.zeros((16, 192, 464), dtype=np.uint8)
        response = b'{"id":"window","values":null,"track":[]}\n'
        runner = SimpleNamespace(stdin=io.BytesIO(), stdout=io.BytesIO(response))
        with patch(
            "vision.portrait_native.run.read_window", return_value=(meta, pixels)
        ):
            path = Path("window.json")
            self.assertEqual(predict(runner, path), response)
            wire = runner.stdin.getvalue()
            size = struct.unpack("<I", wire[:4])[0]
            self.assertEqual(wire[4 + size :], pixels.tobytes())
            payload = json.loads(wire[4 : 4 + size])
            self.assertEqual(payload["id"], "window")
            self.assertNotIn("answer", payload)
            meta["station"] = "rear"
            with self.assertRaisesRegex(ValueError, "trail-arm"):
                predict(runner, path)

    @unittest.skipUnless(
        sys.platform == "darwin" and shutil.which("swiftc"), "Apple Swift"
    )
    def test_swift_solves_launch_silhouette_and_contact_then_vetoes_still_ball(self):
        self.freeze()
        export(self.folder, self.binary)
        cam = setup("portrait", np.random.default_rng(412), 0.0038)
        origin = np.array([0.0, 0.0, RADIUS])
        xy = cam.project(origin)[:2]
        offset = crop_at(cam, xy)
        address = (xy - offset).tolist()
        path = []
        for i in range(7, 12):
            x, y, d = cam.project(origin + np.array([42, -2, 15]) * (i - 6.1) / 240)
            path.append([i, x - offset[0], y - offset[1], d, 0.95])
        meta = dict(
            mode="portrait",
            club="7i",
            eye=cam.eye,
            matrix=cam.matrix,
            offset=offset,
            focal=cam.focal,
            scan=cam.readout,
        )
        geometry = launch(meta, np.array(path))[:3]
        expected = geometry + self.blend * (np.array([90, 20, 0]) - geometry)
        main = self.folder / "main.swift"
        main.write_text(
            f"""
import Foundation
var frames = Array(repeating: [UInt8](repeating: 0, count: 464 * 192), count: 16)
// Two equal-area blobs. The left one starts one line lower in the same
// 2 x 2 block row, so it wins the component tie despite the earlier right pixel.
for i in 2...9 {{
    for y in 134...142 {{
        for x in 250...260 {{ frames[i][464*y+x] = 255 }}
        for x in 350...360 {{ frames[i][464*(y-1)+x] = 128 }}
    }}
}}
let address: [Double] = {address}
var candidates = Array(repeating: [[Double]](), count: 16)
let path: [[Double]] = {json.dumps(path)}
for row in path {{ candidates[Int(row[0])] = [Array(row.dropFirst())] }}
func solve() throws -> [Double]? {{
    try PortraitSolver.solve(
        frames: frames, candidates: candidates, address: address,
        eye: {cam.eye.tolist()}, matrix: {cam.matrix.tolist()}, focal: {cam.focal},
        offset: {offset.tolist()}, scan: {cam.readout}, exposure: 0.001, club: "7i")?.values
}}
let values = try solve()
for i in 12...15 {{ candidates[i] = [address + [11, 0.9]] }}
let whiff = try solve()
for i in 12...15 {{ candidates[i] = [] }}
frames.removeLast()
let malformed = try solve()
frames.append([UInt8](repeating: 0, count: 464 * 192))
// A long high-confidence reflection moves into the follow-through.
// Make the real ball visible for only the shorter track.
func draw(_ frame: Int, _ x: Double, _ y: Double, _ d: Double) {{
    for j in Int(y)-6...Int(y)+6 {{
        for i in Int(x)-6...Int(x)+6 where hypot(Double(i)-x, Double(j)-y) < d/2 {{
            frames[frame][464*j+i] = 215
        }}
    }}
}}
draw(0, address[0], address[1], 11)
for row in path {{ draw(Int(row[0]), row[1], row[2], row[3]) }}
for i in 6...15 {{
    let step = Double(i-5)
    candidates[i].append([address[0]+7*step, address[1]-9*step, 10, 0.99])
    candidates[i].append([1e100, -1e100, 10, 1])
}}
let recovered = try solve()
candidates = Array(repeating: [], count: 16)
for row in path.prefix(2) {{ candidates[Int(row[0])] = [Array(row.dropFirst())] }}
let flash = try solve()
let results = [values, whiff, malformed, recovered, flash]
print(String(decoding: try JSONEncoder().encode(results), as: UTF8.self))
"""
        )
        solver = Path(__file__).resolve().parents[1] / "iOS/App/PortraitSolver.swift"
        exe = self.folder / "check"
        subprocess.run(["swiftc", str(solver), str(main), "-o", str(exe)], check=True)
        result = subprocess.check_output(
            [str(exe)], env={**os.environ, "DIMPLE_PORTRAIT_DIR": str(self.folder)}
        )
        values, whiff, malformed, recovered, flash = json.loads(result)
        np.testing.assert_allclose(recovered[:3], expected, atol=0.001)
        self.assertIsNone(flash)
        np.testing.assert_allclose(values[:3], expected, atol=0.001)
        np.testing.assert_allclose(values[3:], [70, 23, -1, 2, -3, 1, -2, 5400, -30])
        self.assertIsNone(whiff)
        self.assertIsNone(malformed)
