"""Export private paired grayscale detectors for upright 464 × 192 impact crops."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
import tempfile
from pathlib import Path

import numpy as np


def checkpoints(root, mode):
    """Require the frozen detector and refiner from the same camera station."""
    folder = root / mode / "models"
    manifest = json.loads((folder / "frozen.json").read_text())
    station = {"portrait": "trailArm", "horizontal": "rear"}[mode]
    if (
        manifest.get("version") != 1
        or manifest.get("mode") != mode
        or manifest.get("station", "rear") != station
    ):
        raise ValueError(f"Wrong frozen camera mode or station for {mode}")
    pair = []
    for name in ("ball/dense-15.pt", "ball/precision.pt"):
        path = folder / name
        dg = hashlib.sha256(path.read_bytes()).hexdigest()
        if dg != manifest["sha256"][name]:
            raise ValueError(f"Changed {mode} checkpoint: {name}")
        pair.append((path, dg))
    return pair


def export(root, output):
    import coremltools as ct
    import torch

    from vision.ios_trajectory import CameraPair
    from vision.models.active.ball import DenseBall, PrecisionNet

    if output.exists():
        raise ValueError("Use a fresh directory for the four camera exports")
    sources = {m: checkpoints(root, m) for m in ("portrait", "horizontal")}
    torch.manual_seed(58201)
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        for mode, paths in sources.items():
            pair_id = hashlib.sha256("".join(d for _, d in paths).encode()).hexdigest()
            for (path, _), (net, h, w) in zip(
                paths, [(DenseBall(), 96, 232), (PrecisionNet(), 32, 32)], strict=True
            ):
                net.load_state_dict(
                    torch.load(path, map_location="cpu", weights_only=True)
                )
                model = CameraPair(net).eval()
                pair = torch.randint(256, (1, 2, h, w)).float().repeat_interleave(3, 1)
                core = ct.convert(
                    torch.jit.trace(model, pair),
                    inputs=[ct.TensorType(name="pair", shape=pair.shape)],
                    outputs=[ct.TensorType(name="result")],
                    convert_to="neuralnetwork",
                    minimum_deployment_target=ct.target.iOS14,
                    compute_units=ct.ComputeUnit.CPU_ONLY,
                )
                with torch.no_grad():
                    predicted = net(pair.permute(0, 2, 3, 1))
                    result = core.predict({"pair": pair.numpy()})["result"]
                    if isinstance(net, DenseBall):
                        original = predicted.permute(0, 3, 1, 2).numpy()
                    else:
                        # The Swift reader applies the original log-scale bounds.
                        original = torch.cat(predicted, dim=1).numpy()
                        result = result.reshape(1, 6)
                        result[:, 3:] = np.clip(result[:, 3:], -4.5, 2)
                    np.testing.assert_allclose(result, original, atol=0.001)
                net_name = type(net).__name__
                spec = core.get_spec()
                spec.description.metadata.userDefined.update(
                    studyMode=mode, studyNetwork=net_name, studyPair=pair_id
                )
                target = Path(tmp) / f"{mode.title()}{net_name}.bin"
                target.write_bytes(spec.SerializeToString())
                target.chmod(0o600)
                print(target.name, target.stat().st_size, "bytes, parity passed")
        Path(tmp).rename(output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, help="Root with portrait and horizontal")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    export(args.root, args.output)
