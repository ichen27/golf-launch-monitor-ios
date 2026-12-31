"""Export the local BallNet detector for optional use by the Swift app."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from pathlib import Path

import numpy as np
import torch
from torch import nn

from vision.detect import load


def export(weights, directory):
    import coremltools as ct

    directory.mkdir(parents=True, exist_ok=True)
    detector = load(weights)
    # The app supplies channel-first RGB bytes converted to floats.
    net = nn.Sequential(detector.layers).eval()
    x = torch.rand(1, 3, 32, 32) * 255

    class Normalized(nn.Module):
        def __init__(self):
            super().__init__()
            self.net = net

        def forward(self, x):
            return self.net(x / 255.0 - 0.5)

    wrapped = Normalized().eval()
    traced = torch.jit.trace(wrapped, x)
    core = ct.convert(
        traced,
        inputs=[ct.TensorType(name="patch", shape=x.shape)],
        outputs=[ct.TensorType(name="result")],
        convert_to="neuralnetwork",
        minimum_deployment_target=ct.target.iOS14,
        compute_units=ct.ComputeUnit.CPU_ONLY,
    )
    original = detector(x.permute(0, 2, 3, 1)).detach().numpy()
    converted = core.predict({"patch": x.numpy()})["result"]
    np.testing.assert_allclose(converted.reshape(1, 4), original, atol=0.001)
    # Bundle the protobuf as data, compiling locally when present. Source builds
    # without private weights can still collect and export recordings.
    (directory / "BallNet.bin").write_bytes(core.get_spec().SerializeToString())


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("weights", type=Path)
    p.add_argument("directory", type=Path)
    a = p.parse_args()
    export(a.weights, a.directory)
