"""Synthetic marked-ball geometry, rejection and on-device inference parity."""

import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision.portrait_optical import VERSION, candidates, predict
from vision.portrait_optical_train import metrics, render, split


def sample():
    # Independent short straight route. No private model or swing is required.
    event = {
        "family": "0",
        "club": "7i",
        "launch": dict(speed=75, loft=18, direction=-1, spin=3000, axis=-9),
        "config": {"settings": {"grade": 0, "crossGrade": 0}},
        "path": [[0, 0, 0, 0, 0], [0.05, 1.59, -0.028, 0.505, 0]],
    }
    return render(event)


def model():
    # Score the leading correlation, with a small contribution from each
    # other feature to exercise the entire Swift export contract.
    return dict(
        version=VERSION,
        weights=[1.0] + [i * 0.0001 for i in range(1, 27)],
        bias=0.0,
        threshold=0.5,
    )


class TestPortraitOptical(unittest.TestCase):
    def test_signed_rotation_and_feature_contract(self):
        frames, track, launch, scan = sample()
        coords, features = candidates(frames, track, launch, scan)
        self.assertEqual(features.shape, (len(coords), 27))
        self.assertTrue(np.isfinite(features).all())
        self.assertLessEqual(abs(coords[0, 0] - 3000), 100)
        self.assertLessEqual(abs(coords[0, 1] + 9), 3)
        # Launch speed is not a substitute for texture.
        launch[0] *= 0.6
        changed = candidates(frames, track, launch, scan)
        np.testing.assert_allclose(changed[1], features)
        self.assertIsNone(
            predict((coords, features), {**model(), "threshold": 0.99999})
        )

    def test_reject_invalid_or_weak_evidence(self):
        frames, track, launch, scan = sample()
        self.assertIsNone(candidates(frames[:14], track, launch, scan))
        self.assertIsNone(candidates(frames, track, launch, -0.003))
        self.assertIsNone(candidates(frames, track, launch, 1 / 120))
        self.assertIsNone(candidates(frames, track[:4], launch, scan))
        self.assertIsNone(candidates(frames, track[::-1], launch, scan))
        self.assertIsNone(candidates(frames, track, [80, np.nan, 0], scan))
        for col, value in enumerate([7.5, 453, 170, 5.8, 0.1]):
            bad = track.copy()
            bad[:, col] = value
            self.assertIsNone(candidates(frames, bad, launch, scan))
        frames.fill(135)
        self.assertIsNone(candidates(frames, track, launch, scan))
        self.assertIsNone(predict(None, model()))

    def test_coverage_counts_no_reads_and_control_returns(self):
        rows = [None, [0.9, 100.0, 4.0], [0.8, 400.0, 3.0], [0.4, 110.0, 1.0]]
        self.assertEqual(
            metrics(rows, 0.6, True),
            dict(attempts=4, reads=2, within=1, mae=[250.0, 3.5]),
        )
        self.assertEqual(metrics(rows, 0.6, False), dict(attempts=4, reads=2))

    def test_family_crossing_splits_fails(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            seen = set()
            for name in ["train", "dev"]:
                (root / (name + ".jsonl")).write_text(
                    json.dumps(dict(family="one", split=name))
                )
            self.assertEqual(len(list(split(root, "train", seen))), 1)
            with self.assertRaises(ValueError):
                list(split(root, "dev", seen))

    @unittest.skipUnless(
        sys.platform == "darwin" and shutil.which("swiftc"), "Apple Swift"
    )
    def test_native_output_and_flat_image_rejection(self):
        frames, track, launch, scan = sample()
        expected = predict(candidates(frames, track, launch, scan), model())
        self.assertIsNotNone(expected)
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "Portrait").mkdir()
            (root / "Portrait" / "Optical.json").write_text(json.dumps(model()))
            frames.tofile(root / "frames.raw")
            main = root / "main.swift"
            main.write_text(f"""
import Foundation
let data = try Data(contentsOf: Bundle.main.resourceURL!.appendingPathComponent("frames.raw"))
let size = 464*192
let frames = (0..<16).map {{ Array(data[($0*size)..<(($0+1)*size)]) }}
let track: [[Double]] = {json.dumps(track.tolist())}
let launch: [Double] = {json.dumps(launch.tolist())}
func read(_ images: [[UInt8]]) throws -> [Double]? {{
    try PortraitOptical.estimate(frames: images, track: track, launch: launch, scan: {scan})
}}
let result = try read(frames)
let blank = try read(Array(repeating: [UInt8](repeating: 127, count:size), count:16))
let short = try read(Array(frames.prefix(12)))
print(String(decoding: try JSONEncoder().encode([result, blank, short]), as: UTF8.self))
""")
            swift = (
                Path(__file__).resolve().parents[1] / "iOS/App/PortraitOptical.swift"
            )
            exe = root / "test"
            subprocess.run(
                ["swiftc", str(swift), str(main), "-o", str(exe)], check=True
            )
            result, blank, short = json.loads(subprocess.check_output([str(exe)]))
            np.testing.assert_allclose(result, expected, atol=1e-7)
            self.assertIsNone(blank)
            self.assertIsNone(short)
