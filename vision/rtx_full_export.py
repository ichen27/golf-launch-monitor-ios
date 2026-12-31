"""Export the frozen Behind and Trail networks for Dimple's native image sizes."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import tempfile
from pathlib import Path

import numpy as np

from vision.rtx_ball_export import checkpoints, reference, wrapper

# Filename, camera, checkpoint, native Core ML input name and channel-first shape.
ADAPTERS = (
    ("PortraitSetup", "behind", "Setup", "pixels", (1, 1, 32, 32)),
    ("PortraitDense", "behind", "DenseBall", "pixels", (1, 2, 96, 232)),
    ("PortraitPrecision", "behind", "PrecisionNet", "pixels", (1, 2, 32, 32)),
    ("BallNet", "trail", "BallNet", "patch", (1, 3, 32, 32)),
    ("DenseBall", "trail", "DenseBall", "pair", (1, 6, 270, 480)),
    ("PrecisionNet", "trail", "PrecisionNet", "pair", (1, 6, 32, 32)),
)


def adapt(net, view, name):
    import torch
    from torch import nn

    base = wrapper(net, name)
    if view != "behind" or name == "Setup":
        return base

    class GrayscalePair(nn.Module):
        def __init__(self):
            super().__init__()
            self.detector = base

        def forward(self, images):
            current, address = images[:, :1], images[:, 1:]
            return self.detector(
                torch.cat([current, current, current, address, address, address], dim=1)
            )

    return GrayscalePair().eval()


def verify(model, key, net, name, pixels):
    # Independently expand each grayscale plane for the native PyTorch forward pass.
    pair = pixels.repeat_interleave(3, 1) if pixels.shape[1] == 2 else pixels
    expected = reference(net, name, pair).numpy()
    result = model.predict({key: pixels.numpy()})["result"]
    if name == "PrecisionNet":
        result[:, 3:] = np.clip(result[:, 3:], -4.5, 2)
    np.testing.assert_allclose(result, expected, atol=1e-3, rtol=1e-5)


def export(root, dest):
    import coremltools as ct
    import torch

    from vision.models.active.ball import BallNet, DenseBall, PrecisionNet

    torch.manual_seed(3778)
    torch.set_num_threads(2)
    paths = checkpoints(root)
    classes = {
        "Setup": BallNet,
        "BallNet": BallNet,
        "DenseBall": DenseBall,
        "PrecisionNet": PrecisionNet,
    }
    dest.mkdir(exist_ok=True, parents=True)
    target = dest / "native"
    if target.exists():
        raise FileExistsError(f"Export to an unused folder: {target}")
    with tempfile.TemporaryDirectory(dir=dest) as work:
        directory = Path(work) / "native"
        directory.mkdir()
        for file, view, name, key, shape in ADAPTERS:
            net = classes[name]()
            weights = torch.load(
                paths[view, name], map_location="cpu", weights_only=True
            )
            net.load_state_dict(weights)
            net.eval()
            pixels = torch.randint(0, 256, shape).float()
            model = ct.convert(
                torch.jit.trace(adapt(net, view, name), pixels),
                inputs=[ct.TensorType(name=key, shape=shape)],
                outputs=[ct.TensorType(name="result")],
                convert_to="neuralnetwork",
                minimum_deployment_target=ct.target.iOS14,
                compute_units=ct.ComputeUnit.CPU_ONLY,
            )
            with torch.no_grad():
                for data in (pixels, torch.full_like(pixels, 96)):
                    verify(model, key, net, name, data)
            (directory / f"{file}.bin").write_bytes(
                model.get_spec().SerializeToString()
            )
            print(file, key, shape, "Core ML parity OK", flush=True)
        directory.rename(target)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("dest", type=Path)
    export(**vars(parser.parse_args()))
