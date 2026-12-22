"""Export grayscale trail-arm models as Core ML data and check numerical parity."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
import tempfile
from pathlib import Path

import numpy as np
import torch
from torch import nn

from vision.models.active.ball import BallNet, DenseBall, PrecisionNet


class GrayInput(nn.Module):
    """Model reads either a single setup crop or a current/reference pair."""

    def __init__(self, net):
        super().__init__()
        self.net = net

    def forward(self, pixels):
        x = pixels / 255 - 0.5
        if isinstance(self.net, BallNet):
            return self.net.layers(torch.cat([x, x, x], 1))
        a = x[:, :1]
        b = a - x[:, 1:]
        y = self.net.encoder(torch.cat([a, a, a, b, b, b], 1))
        if isinstance(self.net, DenseBall):
            return self.net.head(y)
        return y


def reference(net, pixels):
    x = pixels.permute(0, 2, 3, 1).repeat_interleave(3, dim=3)
    if isinstance(net, PrecisionNet):
        delta, scale = net(x)
        return torch.cat([delta, scale], 1)
    if isinstance(net, DenseBall):
        return net(x).permute(0, 3, 1, 2)
    return net(x)


def export(models, directory):
    import coremltools as ct

    torch.manual_seed(844)
    torch.set_num_threads(2)
    directory.mkdir(parents=True, exist_ok=True)
    setup = json.loads((models / "setup/training.json").read_text())
    ball = json.loads((models / "ball/training.json").read_text())
    if (
        ball["mode"] != "portrait"
        or setup["ordered_ids_sha256"] != ball["ordered_ids_sha256"]
    ):
        raise ValueError(
            "Setup and flight networks must use the same portrait schedule"
        )
    with tempfile.TemporaryDirectory(dir=directory) as temp:
        for name, folder, filename, net, shape in (
            ("PortraitDense", "ball", "dense-15.pt", DenseBall(), (1, 2, 96, 232)),
            (
                "PortraitPrecision",
                "ball",
                "precision.pt",
                PrecisionNet(),
                (1, 2, 32, 32),
            ),
            ("PortraitSetup", "setup", "setup.pt", BallNet(), (1, 1, 32, 32)),
        ):
            checkpoint = models / folder / filename
            report = setup if folder == "setup" else ball["models"][filename]
            if hashlib.sha256(checkpoint.read_bytes()).hexdigest() != report["sha256"]:
                raise ValueError(f"Checkpoint changed since training: {name}")
            net.load_state_dict(
                torch.load(checkpoint, map_location="cpu", weights_only=True)
            )
            net.eval()
            x = torch.randint(0, 256, shape).float()
            model = ct.convert(
                torch.jit.trace(GrayInput(net).eval(), x),
                inputs=[ct.TensorType(name="pixels", shape=x.shape)],
                outputs=[ct.TensorType(name="result")],
                convert_to="neuralnetwork",
                minimum_deployment_target=ct.target.iOS14,
                compute_units=ct.ComputeUnit.CPU_ONLY,
            )
            with torch.no_grad():
                native = model.predict({"pixels": x.numpy()})["result"]
                if isinstance(net, PrecisionNet):
                    native[:, 3:] = np.clip(native[:, 3:], -4.5, 2)
                np.testing.assert_allclose(
                    native, reference(net, x).numpy(), atol=0.001
                )
            target = Path(temp) / (name + ".bin")
            target.write_bytes(model.get_spec().SerializeToString())
            print(
                name, hashlib.sha256(target.read_bytes()).hexdigest(), "parity passed"
            )
        for path in Path(temp).glob("*.bin"):
            path.replace(directory / path.name)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("models", type=Path)
    parser.add_argument("directory", type=Path)
    export(**vars(parser.parse_args()))
