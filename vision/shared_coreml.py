"""Export the two shared impact MLPs with optional coremltools.

Run python -m vision.shared_coreml MODEL_JSON NEW_OUT_DIR. The models consume
encoded feature vectors and emit raw residuals. Keep preprocessing, the Swift
collision calculation between networks and acceptance checks in the caller.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from vision.shared_impact import load_model, run


def _build(name, model):
    from coremltools.models import datatypes
    from coremltools.models.neural_network import NeuralNetworkBuilder

    layers = model[name]
    builder = NeuralNetworkBuilder(
        input_features=[("features", datatypes.Array(len(layers[0]["weights"][0])))],
        output_features=[("result", datatypes.Array(len(layers[-1]["bias"])))],
        disable_rank5_shape_mapping=True,
        use_float_arraytype=True,
    )
    metadata = builder.spec.description.metadata
    metadata.userDefined.update(
        {
            "modelID": model["modelID"],
            "network": name,
            "impactVersion": str(model["version"]),
        }
    )
    previous = "features"
    for i, layer in enumerate(layers):
        weights = np.asarray(layer["weights"], dtype=np.float32)
        last = i == len(layers) - 1
        output = "result" if last else f"linear{i}"
        builder.add_inner_product(
            name=f"dense{i}",
            W=weights,
            b=np.asarray(layer["bias"], dtype=np.float32),
            input_channels=weights.shape[1],
            output_channels=weights.shape[0],
            has_bias=True,
            input_name=previous,
            output_name=output,
        )
        if not last:
            previous = f"hidden{i}"
            builder.add_activation(
                name=f"relu{i}",
                non_linearity="RELU",
                input_name=output,
                output_name=previous,
            )
    return builder.spec.SerializeToString()


def _verify(path, model):
    import coremltools as ct

    spec = ct.utils.load_spec(str(path))
    name = path.stem
    layers = model[name]
    width = len(layers[0]["weights"][0])
    description = spec.description
    metadata = description.metadata.userDefined
    if (
        metadata.get("modelID") != model["modelID"]
        or metadata.get("network") != name
        or metadata.get("impactVersion") != str(model["version"])
    ):
        raise ValueError("Wrong shared impact network")
    for endpoint, key, size in [
        (description.input, "features", width),
        (description.output, "result", len(layers[-1]["bias"])),
    ]:
        (feature,) = endpoint
        vector = feature.type.multiArrayType
        if (
            feature.name != key
            or list(vector.shape) != [size]
            or vector.dataType != ct.proto.FeatureTypes_pb2.ArrayFeatureType.FLOAT32
        ):
            raise ValueError(f"Expected a float32 {key} vector of length {size}")

    # Exercise each feature and both signs of the ReLUs. Evaluate the reloaded
    # protobuf and compare with the original, full-precision JSON predictor.
    rng = np.random.default_rng(84)
    probes = np.vstack(
        [np.zeros(width), np.eye(width), -np.eye(width), rng.normal(size=(32, width))]
    ).astype(np.float32)
    expected = run(layers, probes)
    actual = probes
    previous = "features"
    operations = spec.neuralNetwork.layers
    if len(operations) != 2 * len(layers) - 1:
        raise ValueError("Wrong number of Core ML operations")
    for i, op in enumerate(operations):
        if list(op.input) != [previous] or len(op.output) != 1:
            raise ValueError("Disconnected network")
        previous = op.output[0]
        if i % 2:
            if not op.activation.HasField("ReLU"):
                raise ValueError("Expected a hidden ReLU")
            actual = np.maximum(actual, 0)
            continue
        fc = op.innerProduct
        if not fc.hasBias or not fc.inputChannels or not fc.outputChannels:
            raise ValueError("Expected a dense layer with bias")
        weights = np.asarray(fc.weights.floatValue, dtype=np.float32).reshape(
            fc.outputChannels, fc.inputChannels
        )
        bias = np.asarray(fc.bias.floatValue, dtype=np.float32)
        for key, data in [("weights", weights), ("bias", bias)]:
            np.testing.assert_array_equal(
                data, np.asarray(layers[i // 2][key], np.float32)
            )
        actual = actual @ weights.T + bias
    if previous != "result":
        raise ValueError("Missing network result")
    np.testing.assert_allclose(actual, expected, atol=2e-5, rtol=2e-5)
    error = np.max(np.abs(actual - expected))
    print(
        f"{name} passed {len(probes)} protobuf probes, max absolute error {error:.3g}"
    )
    if sys.platform == "darwin":
        native = ct.models.MLModel(str(path), compute_units=ct.ComputeUnit.CPU_ONLY)
        outputs = [native.predict({"features": row})["result"] for row in probes]
        np.testing.assert_allclose(outputs, expected, atol=2e-5, rtol=2e-5)
        print(f"{name} passed Core ML CPU parity")


def export(source, output):
    """Publish a matched pair only after both serialized networks pass parity."""
    output = Path(output)
    if output.exists():
        raise FileExistsError(output)
    model = load_model(source)
    output.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=output.parent) as scratch:
        pair = Path(scratch) / "models"
        pair.mkdir()
        for name in ("delivery", "correction"):
            path = pair / f"{name}.mlmodel"
            path.write_bytes(_build(name, model))
            _verify(path, model)
        pair.rename(output)
    if sys.platform != "darwin":
        print("Core ML runtime parity requires macOS and was skipped.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model_json", type=Path)
    parser.add_argument("new_out_dir", type=Path)
    args = parser.parse_args()
    export(args.model_json, args.new_out_dir)
