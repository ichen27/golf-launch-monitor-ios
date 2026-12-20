import hashlib
import json
import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from vision import rtx_ball_export as export


class ExportTests(unittest.TestCase):
    def test_both_frozen_and_training_checksums_are_required(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            assets = {}
            for group in ("setup", "ball"):
                folder = root / group
                folder.mkdir()
                models = {}
                for view in export.VIEWS:
                    for name in export.SHAPES:
                        if (group == "setup") != (name == "Setup"):
                            continue
                        fname = f"{view}.pt" if name == "Setup" else f"{view}-{name}.pt"
                        payload = fname.encode()
                        (folder / fname).write_bytes(payload)
                        digest = hashlib.sha256(payload).hexdigest()
                        assets[group + "/" + fname] = digest
                        models[view if group == "setup" else fname] = {"sha256": digest}
                (folder / "training.json").write_text(json.dumps(dict(models=models)))
            (root / "frozen.json").write_text(json.dumps(dict(assets=assets)))
            self.assertEqual(len(export.checkpoints(root)), 12)
            (root / "setup" / "behind.pt").write_bytes(b"wrong")
            with self.assertRaisesRegex(ValueError, "behind Setup"):
                export.checkpoints(root)

    @unittest.skipUnless(find_spec("torch"), "Requires Torch")
    def test_channel_layout_preserves_all_four_model_outputs(self):
        import torch

        from vision.models.active.ball import BallNet, DenseBall, PrecisionNet

        torch.set_num_threads(2)
        with torch.no_grad():
            for name, cls in (
                ("BallNet", BallNet),
                ("Setup", BallNet),
                ("DenseBall", DenseBall),
                ("PrecisionNet", PrecisionNet),
            ):
                model = cls().eval()
                pixels = torch.randint(0, 256, export.SHAPES[name]).float()
                out = export.wrapper(model, name)(pixels).numpy()
                if name == "PrecisionNet":
                    out[:, 3:] = np.clip(out[:, 3:], -4.5, 2)
                np.testing.assert_allclose(
                    out, export.reference(model, name, pixels).numpy(), atol=0.0001
                )
