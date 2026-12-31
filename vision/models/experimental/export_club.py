"""Export only the selected club delivery network. Check native Core ML parity."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from pathlib import Path

import numpy as np
import torch

from vision.models.experimental.club_study import data, load_club


def export(out):
    import coremltools as ct

    club = load_club(out)
    x = data(12, 74501)[0]
    model = ct.convert(
        torch.jit.trace(club, x[:1]),
        inputs=[ct.TensorType(name="track", shape=x[:1].shape)],
        outputs=[ct.TensorType(name="delivery")],
        convert_to="neuralnetwork",
        minimum_deployment_target=ct.target.iOS14,
        compute_units=ct.ComputeUnit.CPU_ONLY,
    )
    actual = np.array(
        [model.predict(dict(track=row[None].numpy()))["delivery"].ravel() for row in x]
    )
    np.testing.assert_allclose(actual, club(x).detach().numpy(), atol=0.001, rtol=0.001)
    (out / "Delivery.bin").write_bytes(model.get_spec().SerializeToString())


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    export(p.parse_args().out)
