import hashlib
import json
import shutil
import subprocess
import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from vision import strike_panel

if find_spec("sklearn"):
    from vision import contact_transfer as transfer


class StrikePanelTests(unittest.TestCase):
    def test_matched_deliveries_and_disjoint_seeds(self):
        reserved = set()
        for split, (first, count) in strike_panel.SPLITS.items():
            data = strike_panel.panel(split, 32)
            np.testing.assert_array_equal(data["seed"], first + np.arange(32))
            self.assertTrue(reserved.isdisjoint(range(first, first + count)))
            reserved.update(range(first, first + count))
            for key in ("centered", "challenge"):
                np.testing.assert_array_equal(
                    data["original"][:, 3:6], data[key][:, 3:6]
                )
                self.assertFalse(
                    np.array_equal(data["original"][:, 6:8], data[key][:, 6:8])
                )
            for invalid in (0, count + 1):
                with self.assertRaises(ValueError):
                    strike_panel.panel(split, invalid)

    def test_output_is_immutable_and_checksummed(self):
        with TemporaryDirectory() as d:
            desc = strike_panel.write(d, "dev", 12)
            path = Path(d) / "dev.npz"
            hashes = hashlib.sha256(path.read_bytes()).hexdigest()
            self.assertEqual(desc["sha256"], hashes)
            self.assertEqual(
                json.loads(path.with_suffix(".json").read_text())["count"], 12
            )
            with self.assertRaises(FileExistsError):
                strike_panel.write(d, "dev", 16)
            self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(), hashes)


@unittest.skipUnless(find_spec("sklearn"), "requires scikit-learn")
class SpinTransferTests(unittest.TestCase):
    def test_signs_and_rotation_components(self):
        x = np.array(
            [[114, 18, 5, 82, -4, 1, 13, -9], [114, 18, -5, 82, -4, -1, -13, -9]]
        )
        f = transfer.features(x)
        np.testing.assert_array_equal(f[:, :8], x)
        self.assertGreater(f[0, 10], 0)
        self.assertAlmostEqual(f[1, 10], -f[0, 10])
        p = transfer.prior(x)
        self.assertGreater(p[0, 1], 0)
        np.testing.assert_allclose(p[1], p[0] * [1, -1])
        y = np.array([[5000, 90], [2700, -90], [3500, 179.9]])
        v = transfer.components(y)
        np.testing.assert_allclose(v[:2], [[0, 5000], [0, -2700]], atol=1e-8)
        np.testing.assert_allclose(transfer.polar(v), y, atol=1e-8)

    def test_signed_bias_wrap_and_strict_thresholds(self):
        y = np.array([[3100.0, 179.9], [4000.0, -179.9], [5100.0, 0]])
        p = np.array([[3060.0, -179.9], [4100.0, 179.9], [5100.0, -1]])
        scores = transfer.measure(p, y)
        self.assertEqual(scores["passes"], 1)
        self.assertEqual(scores["mae"], [46.6667, 0.4667])
        self.assertEqual(scores["bias"], [20.0, -0.3333])
        p[0, 1] = np.nan
        with self.assertRaises(ValueError):
            transfer.measure(p, y)

    def test_components_average_across_the_wrap(self):
        x = np.tile([108.0, 20.0, 1.0, 80.0, -3.0, 1.0, 0.0, 0.0], (16, 1))
        y = np.tile([[4000, 179.9], [4000, -179.9]], (8, 1))
        result = transfer.SpinModel("linear").fit(x, y).predict(x[:1])
        self.assertAlmostEqual(abs(result[0, 1]), 180)
        self.assertAlmostEqual(result[0, 0], 4000, delta=0.01)
        for bad in (x[:, :7], np.c_[x, y], x * np.nan, x * [1, 1, 1, 0, 1, 1, 1, 1]):
            with self.assertRaises(ValueError):
                transfer.features(bad)
        for bad in (y[:4], -y, y * np.nan):
            with self.assertRaises(ValueError):
                transfer.SpinModel("linear").fit(x, bad)


@unittest.skipUnless(
    shutil.which("node") and find_spec("sklearn"), "needs Node and scikit-learn"
)
class PairedExportTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        for split in strike_panel.SPLITS:
            strike_panel.write(self.root / "joint", split, 8)
        script = Path(__file__).resolve().parents[1] / "course/contact_data.js"
        subprocess.run(
            ["node", str(script), "--out", str(self.root / "data"), "--smoke"],
            check=True,
            stdout=subprocess.PIPE,
        )

    def test_smoke_roundtrip_matches_each_solver_and_noise(self):
        panels = transfer.panels(self.root, "dev")
        csv = np.loadtxt(self.root / "data/dev.csv", delimiter=",", skiprows=1)
        self.assertEqual(set(panels), set(transfer.SOURCES))
        for key, start in (("free", 9), ("range", 14)):
            table = panels[key]
            np.testing.assert_array_equal(table[:, :3], csv[:, start : start + 3])
            np.testing.assert_array_equal(table[:, 3:8], csv[:, [2, 4, 6, 7, 8]])
            np.testing.assert_array_equal(table[:, 8:], csv[:, start + 3 : start + 5])
        a, b = [transfer.perturb(panels[key], 61) for key in ("free", "range")]
        np.testing.assert_allclose(
            a - panels["free"][:, :8], b - panels["range"][:, :8], atol=1e-10
        )
        phone = self.root / "phone.npz"
        np.savez(phone, x=a[:2])
        results = transfer.run(self.root, "linear", "free", phone=phone)
        self.assertEqual(results["count"], 8)
        self.assertEqual(np.shape(results["predictions"]), (2, 2))
        for split in ("dev", "test"):
            for key in transfer.SOURCES:
                self.assertEqual(results[split][key]["n"], 8)
        json.dumps(results, allow_nan=False)

    def test_rejects_corruption_in_either_archive(self):
        for name in ("data/train.csv", "joint/dev.npz"):
            path = self.root / name
            path.write_bytes(path.read_bytes() + b"x")
            with self.assertRaisesRegex(ValueError, "Checksum"):
                transfer.panels(self.root, path.stem)

    def test_rejects_wrong_seed_even_with_matching_checksum(self):
        path = self.root / "data/test.csv"
        lines = path.read_text().splitlines()
        lines[1] = (
            str(transfer.CONTACT_SEEDS["train"]) + "," + lines[1].split(",", 1)[1]
        )
        path.write_text("\n".join(lines) + "\n")
        manifest = path.with_name("manifest.json")
        info = json.loads(manifest.read_text())
        info["splits"]["test"]["sha256"] = hashlib.sha256(path.read_bytes()).hexdigest()
        manifest.write_text(json.dumps(info))
        with self.assertRaisesRegex(ValueError, "seed"):
            transfer.panels(self.root, "test")
