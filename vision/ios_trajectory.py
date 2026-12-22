"""Export the two synthetic trajectory checkpoints as optional Core ML assets."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
from pathlib import Path

import numpy as np
import torch
from torch import nn

from vision.trajectory_net import DenseBall
from vision.trajectory_precision import PrecisionNet


class CameraPair(nn.Module):
    """Swift provides channel-first RGB with byte values stored as floats."""

    def __init__(self, net):
        super().__init__()
        self.net = net

    def forward(self, pair):
        current = pair[:, :3] / 255 - 0.5
        reference = pair[:, 3:] / 255 - 0.5
        features = self.net.encoder(torch.cat([current, current - reference], dim=1))
        if isinstance(self.net, DenseBall):
            return self.net.head(features)
        return features


def export(root, directory):
    import coremltools as ct

    hashes = Path("examples/trajectory/SHA256SUMS").read_text().splitlines()
    expected = {line.split()[1]: line.split()[0] for line in hashes}
    torch.manual_seed(124)
    directory.mkdir(parents=True, exist_ok=True)
    for name, net, h, w in [
        ("dense-15.pt", DenseBall(), 270, 480),
        ("precision.pt", PrecisionNet(), 32, 32),
    ]:
        path = root / name
        if hashlib.sha256(path.read_bytes()).hexdigest() != expected[name]:
            raise ValueError(f"Wrong trajectory-v0.1.0 checkpoint: {name}")
        net.load_state_dict(torch.load(path, map_location="cpu", weights_only=True))
        model = CameraPair(net).eval()
        pair = torch.randint(256, (1, 6, h, w)).float()
        core = ct.convert(
            torch.jit.trace(model, pair),
            inputs=[ct.TensorType(name="pair", shape=pair.shape)],
            outputs=[ct.TensorType(name="result")],
            convert_to="neuralnetwork",
            minimum_deployment_target=ct.target.iOS14,
            compute_units=ct.ComputeUnit.CPU_ONLY,
        )
        with torch.no_grad():
            prediction = net(pair.permute(0, 2, 3, 1))
            converted = core.predict({"pair": pair.numpy()})["result"]
            if isinstance(net, DenseBall):
                original = prediction.permute(0, 3, 1, 2).numpy()
            else:
                # Core ML exports the six raw logits. Compare them before clamping
                # so saturated log-error outputs cannot conceal a conversion bug.
                original = model(pair).numpy()
                converted = converted.reshape(1, 6)
                np.testing.assert_allclose(
                    np.clip(converted[:, 3:], -4.5, 2),
                    prediction[1].numpy(),
                    atol=0.001,
                )
            np.testing.assert_allclose(converted, original, atol=0.001)
        target = directory / (type(net).__name__ + ".bin")
        target.write_bytes(core.get_spec().SerializeToString())
        print(target.name, target.stat().st_size, "bytes, parity passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("weights", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    export(args.weights, args.output)
