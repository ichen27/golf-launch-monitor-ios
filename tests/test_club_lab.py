import importlib.util
import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision import foam
from vision.models.deprecated import foam as deprecated

ROOT = Path(__file__).resolve().parents[1]


class ModelBoundary(unittest.TestCase):
    def test_legacy_foam_pairs_unchanged(self):
        self.assertIs(foam.pairs, deprecated.pairs)
        original = foam.pairs(64, 71234, extended=True)
        labeled = foam.pairs(64, 71234, extended=True, return_delivery=True)
        self.assertEqual(len(original), 5)
        for a, b in zip(original, labeled, strict=False):
            np.testing.assert_array_equal(a, b)
        self.assertEqual(labeled[-1].shape, (64, 3))

    def test_experiments_are_opt_in_and_never_stage_checkpoints(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fixtures = root / "Fixtures"
            fixtures.mkdir()
            for name in ("Fusion.json", "tcn.pt"):
                (root / name).write_text(name)
            (root / "Delivery.bin").write_bytes(b"\x08\x04track\x01\x0c\x09delivery")

            def run(value):
                return subprocess.run(
                    ["bash", str(ROOT / "tests/archived-stage-fixtures.sh")],
                    env={
                        **os.environ,
                        "TARGET_BUILD_DIR": tmp,
                        "SRCROOT": tmp,
                        "UNLOCALIZED_RESOURCES_FOLDER_PATH": "App",
                        "CLUB_MODEL_DIR": tmp,
                        "SWINGSCOPE_EXPERIMENTS": value,
                    },
                    capture_output=True,
                )

            target = root / "App/Experimental"
            bundle = root / "App/Fixtures"
            bundle.mkdir(parents=True)
            for name in ("FoamModel.json", "FoamExtended.json"):
                (bundle / name).write_text("stale")
            profile = [0.21, 0.18, 0.1, 1.6, 3.0]
            old = fixtures / "FoamModel.json"
            old.write_text(json.dumps({"coefficients": profile, "layers": ["retired"]}))
            target.mkdir(parents=True)
            (target / "Fusion.json").write_text("stale")
            self.assertEqual(run("YES").returncode, 0)
            self.assertEqual({p.name for p in bundle.iterdir()}, {"FlightProfile.json"})
            self.assertEqual(
                json.loads((bundle / "FlightProfile.json").read_text()), profile
            )
            old.unlink()
            (root / "Fusion.json").unlink()
            self.assertEqual(run("YES").returncode, 0)
            self.assertEqual({p.name for p in target.iterdir()}, {"Delivery.bin"})
            self.assertEqual(run("NO").returncode, 0)
            self.assertEqual(list(target.iterdir()), [])
            self.assertEqual(list(bundle.iterdir()), [])
            (fixtures / "experiment.pt").touch()
            self.assertNotEqual(run("NO").returncode, 0)
            (fixtures / "experiment.pt").unlink()
            (root / "Delivery.bin").unlink()
            self.assertNotEqual(run("YES").returncode, 0)

    @unittest.skipUnless(importlib.util.find_spec("torch"), "needs vision dependencies")
    def test_two_heads_receive_identical_preimpact_features(self):
        import torch

        from vision.models.experimental.club_study import data
        from vision.models.experimental.delivery import DeliveryNet

        x, y, _ = data(128, 71402)
        self.assertEqual(tuple(x.shape), (128, 12, 9))
        self.assertTrue(torch.equal(x, data(128, 71402)[0]))
        self.assertTrue((x[:, :, 4][x[:, :, 8] > 0] < 0).all())
        self.assertTrue((x[x[:, :, 8] == 0] == 0).all())
        self.assertTrue((x[:, :, 8].sum(1) >= 5).all())
        for kind in ("tcn", "transformer"):
            pred = DeliveryNet(kind)(x)
            self.assertEqual(pred.shape, (len(y), 6))
            self.assertTrue(torch.isfinite(pred).all())
            self.assertTrue((pred[:, 3:] > 0).all())

    @unittest.skipUnless(importlib.util.find_spec("torch"), "needs vision dependencies")
    def test_delivery_splits_enforce_short_game(self):
        import numpy as np

        from vision.curriculum import PAIRS
        from vision.models.experimental.club_study import validate_short_game
        from vision.models.experimental.delivery_audit import groups
        from vision.paired_impact import generate

        for name in ("delivery-train", "delivery-dev", "delivery-test"):
            n, seed, _ = PAIRS[name]
            a = generate(n, seed, extended=True, short_game=True)
            validate_short_game(a)
            panels = dict(groups(a, np.zeros(n)))
            woods = panels["woods-tee"] | panels["woods-ground"]
            self.assertEqual(set(a["club"][woods]), {f"{i}W" for i in range(3, 10)})
            self.assertTrue((a["backswing"] <= 1).all())
            for club in ("Driver", "6W", "8W"):
                tee = a["tee"].copy()
                tee[a["club"] == club] = 0.01
                with self.assertRaisesRegex(ValueError, "tee heights"):
                    validate_short_game(a | {"tee": tee})
            a["speed"][a["kind"] == "chip"] = 24
            with self.assertRaisesRegex(ValueError, "chip speeds"):
                validate_short_game(a)
            panels = dict(groups(a, np.zeros(n)))
            woods = panels["woods-tee"] | panels["woods-ground"]
            self.assertEqual(set(a["club"][woods]), {f"{i}W" for i in range(3, 10)})
