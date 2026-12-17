"""Check native confidence, inference, abstentions and Codable round trips."""

import argparse
import json
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from vision.shared_confidence import confidence, simulated_confidence  # noqa: E402
from vision.shared_contact import build_tool  # noqa: E402
from vision.shared_data import FIELDS, VIEWS, generate  # noqa: E402
from vision.shared_impact import load_model, predict  # noqa: E402


def encode(view, club, values, sigma, source, weights, quality):
    readings = {}
    for key, value, error, tag, weight in zip(
        FIELDS, values, sigma, source, weights, strict=True
    ):
        if tag == "missing" or not np.isfinite(value):
            continue
        item = dict(value=value, source=tag)
        if np.isfinite(error):
            item["errorScale"] = error
        if quality is None and np.isfinite(weight):
            item["confidence"] = weight
        readings[key] = item
    row = dict(view=view, club=club, readings=readings)
    if quality is not None:
        # Swift must independently derive the weights from these raw inputs.
        row["quality"] = {
            k: q for k, q in zip(FIELDS, quality, strict=True) if np.isfinite(q)
        }
    return json.dumps(row, allow_nan=False)


def probes():
    # Exercise Codable directly, including a malformed finite weight and a
    # high-confidence inferred field. Zero must survive as distinct from nil.
    launch = ["tracked"] * 3
    values = [145.0, 14, 3.8, 102, 3, 2, 2, 14, 8, 7]
    tags = launch + ["estimated"] * 7
    blank = np.full(10, np.nan)
    mixed = np.array([0, 1, np.nan, 0.3, -0.2, 1.2, 0.75, 1, 0, 0.4])
    for weights in (blank, mixed, np.ones(10), np.zeros(10)):
        yield "behind", "Driver", values, blank, tags, weights, None
    sources = launch + [
        "tracked",
        "tracked",
        "missing",
        "projected",
        "inferred",
        "projected",
        "missing",
    ]
    yield "lead", "Driver", values, blank, sources, mixed, None
    yield "close", "Driver", values, blank, launch + ["inferred"] * 7, mixed, None
    yield "trail", "Driver", values, blank, ["missing"] * 10, mixed, None

    # Check all nominal weights and then combine measured errors, bad
    # qualities, missing measurements, projections and dependent estimates.
    errors = np.array([3, 0, -1, 8, 1, 2, 5, np.nan, 4, 1])
    for view in VIEWS:
        for source, sigma, quality in ((tags, blank, blank), (sources, errors, mixed)):
            weights = confidence([view], [source], [sigma], [quality])[0]
            yield view, "Driver", values, sigma, source, weights, quality


def cases(version, count):
    data = generate("dev3" if version == 2 else "dev", count)
    columns = data.view, data.club, data.values, data.sigma, data.source
    if version == 2:
        yield from zip(*columns, simulated_confidence(data), data.quality, strict=True)
    else:
        for row in zip(*columns, strict=True):
            yield *row, np.full(10, np.nan), None
    yield from probes()


def check(path, count):
    model = load_model(path)
    rows = list(cases(model["version"], count))
    view, club, values, sigma, source, weights = map(
        np.asarray, zip(*(row[:6] for row in rows), strict=True)
    )
    expected = predict(model, view, club, values, sigma, source, weights)
    stream = "".join(encode(*row) + "\n" for row in rows)
    with tempfile.TemporaryDirectory() as work:
        exe = build_tool(Path(work), audit=True)
        output = subprocess.run(
            [exe, path], text=True, input=stream, stdout=subprocess.PIPE, check=True
        ).stdout
    saved = [json.loads(line) for line in output.splitlines()]
    if len(saved) != len(expected):
        raise ValueError("Incomplete Swift response")
    actual = np.full_like(expected, np.nan)
    actual_weights = np.full_like(weights, np.nan)
    present = np.isfinite(values) & (source != "missing")
    complete = present[:, :3].all(axis=1)
    for i, shot in enumerate(saved):
        if (shot is not None) != complete[i]:
            raise ValueError(f"Incorrect saved launch state at row {i}")
        if shot is None:
            continue
        if (
            shot["modelID"] != model["modelID"]
            or shot["view"] != view[i]
            or shot["club"] != club[i]
        ):
            raise ValueError(f"Incorrect metadata at row {i}")
        actual_weights[i] = [
            shot["readings"].get(k, {}).get("confidence", np.nan) for k in FIELDS
        ]
        if result := shot.get("candidate"):
            actual[i] = [
                *(result["delivery"][k] for k in FIELDS[3:]),
                result["rpm"],
                result["axis"],
            ]
    valid = complete[:, None] & present & (source != "inferred")
    valid &= (weights >= 0) & (weights <= 1)
    np.testing.assert_allclose(
        np.where(valid, weights, np.nan),
        actual_weights,
        equal_nan=True,
        atol=1e-12,
        rtol=0,
    )
    np.testing.assert_allclose(expected, actual, equal_nan=True, atol=1e-7, rtol=0)
    print(
        f"v{model['version']}, {len(actual)} rows including probes, "
        f"{valid.sum()} confidence values, {np.isfinite(actual[:, 0]).sum()} predictions. "
        f"Maximum difference {np.nanmax(np.abs(expected - actual), initial=0):.3g}"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", type=Path)
    parser.add_argument("--events", type=int, default=1000)
    args = parser.parse_args()
    check(args.model, args.events)
