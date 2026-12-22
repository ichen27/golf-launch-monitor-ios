"""Export the twelve frozen, camera-specific CNNs for Dimple's 192 px analysis zone."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
import tempfile
from pathlib import Path

import numpy as np

VIEWS = ("behind", "trail", "lead")
# Core ML reads channel-first, unscaled pixels. Pairs contain the current RGB
# image and the RGB reference at address, in that order.
SHAPES = {
    "Setup": (1, 1, 32, 32),
    "BallNet": (1, 3, 32, 32),
    "DenseBall": (1, 6, 96, 96),
    "PrecisionNet": (1, 6, 32, 32),
}


def checkpoints(root):
    """Reject missing or mismatched per-view weights before any deserialization."""
    assets = json.loads((root / "frozen.json").read_bytes())["assets"]
    paths = {}
    for view in VIEWS:
        for name in SHAPES:
            setup = name == "Setup"
            arm = "setup" if setup else "ball"
            file = f"{view}.pt" if setup else f"{view}-{name}.pt"
            trained = json.loads((root / arm / "training.json").read_bytes())
            path = root / arm / file
            expected = trained["models"][view if setup else file]["sha256"]
            digest = hashlib.sha256(path.read_bytes()).hexdigest()
            if digest != expected or digest != assets.get(f"{arm}/{file}"):
                raise ValueError(f"Changed {view} {name} weights")
            paths[view, name] = path
    return paths


def wrapper(net, name):
    import torch
    from torch import nn

    class ChannelFirst(nn.Module):
        def __init__(self):
            super().__init__()
            self.net = net

        def forward(self, pixels):
            x = pixels / 255.0 - 0.5
            if name == "Setup":
                return self.net.layers(torch.cat([x, x, x], dim=1))
            if name == "BallNet":
                return self.net.layers(x)
            frame = x[:, :3]
            encoded = self.net.encoder(torch.cat([frame, frame - x[:, 3:]], dim=1))
            if name == "DenseBall":
                return self.net.head(encoded)
            # Swift bounds the last three log scales to the same range as PyTorch.
            return encoded

    return ChannelFirst().eval()


def reference(net, name, pixels):
    import torch

    x = pixels.permute(0, 2, 3, 1)
    if name == "Setup":
        return net(x.repeat(1, 1, 1, 3))
    if name == "PrecisionNet":
        return torch.cat(net(x), dim=1)
    if name == "DenseBall":
        return net(x).permute(0, 3, 1, 2)
    return net(x)


def export(root, dest):
    import coremltools as ct
    import torch

    from vision.models.active.ball import BallNet, DenseBall, PrecisionNet

    torch.manual_seed(921)
    torch.set_num_threads(2)
    types = dict(
        Setup=BallNet, BallNet=BallNet, DenseBall=DenseBall, PrecisionNet=PrecisionNet
    )
    paths = checkpoints(root)
    dest.mkdir(parents=True, exist_ok=True)
    target = dest / "ball"
    if target.exists():
        raise FileExistsError(f"Export to an unused folder: {target}")
    with tempfile.TemporaryDirectory(dir=dest) as work:
        for (view, name), path in paths.items():
            net = types[name]()
            net.load_state_dict(torch.load(path, map_location="cpu", weights_only=True))
            net.eval()
            pixels = torch.randint(0, 256, SHAPES[name]).float()
            model = ct.convert(
                torch.jit.trace(wrapper(net, name), pixels),
                inputs=[ct.TensorType(name="pixels", shape=pixels.shape)],
                outputs=[ct.TensorType(name="result")],
                convert_to="neuralnetwork",
                minimum_deployment_target=ct.target.iOS14,
                compute_units=ct.ComputeUnit.CPU_ONLY,
            )
            with torch.no_grad():
                for x in (pixels, torch.full_like(pixels, 80)):
                    result = model.predict({"pixels": x.numpy()})["result"]
                    if name == "PrecisionNet":
                        result[:, 3:] = np.clip(result[:, 3:], -4.5, 2)
                    np.testing.assert_allclose(
                        result, reference(net, name, x).numpy(), atol=1e-3
                    )
            out = Path(work) / "ball" / view / (name + ".bin")
            out.parent.mkdir(parents=True, exist_ok=True)
            out.write_bytes(model.get_spec().SerializeToString())
            print(view, name, "Core ML parity OK", flush=True)
        (Path(work) / "ball").rename(target)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("dest", type=Path)
    export(**vars(parser.parse_args()))
