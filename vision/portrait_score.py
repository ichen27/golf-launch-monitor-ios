"""Deprecated archive. Score native portrait windows, including misses, against a frozen video baseline."""

import argparse
import json
from pathlib import Path

import numpy as np

from vision.dual_data import METRICS
from vision.dual_study import dump, errors, keyed, passes
from vision.whole_flight import predict


def read_native(path, expected, profile):
    rows = {}
    with path.open() as stream:
        for line in stream:
            row = json.loads(line)
            key = row["id"]
            if key in rows or key not in expected:
                raise ValueError("Unknown or duplicate window")
            rows[key] = row
    if rows.keys() != expected.keys():
        raise ValueError("Include every whiff and no-read")
    native = {k: None for k in rows}
    hits = [k for k, row in rows.items() if row["values"] is not None]
    if hits:
        values = np.asarray([rows[k]["values"] for k in hits], dtype=float)
        if values.shape != (len(hits), 12) or not np.isfinite(values).all():
            raise ValueError("Malformed prediction")
        landing = predict(values[:, [0, 1, 2, 10, 11]], profile)
        for i, key in enumerate(hits):
            native[key] = values[i].tolist() + [
                v if np.isfinite(v) else None for v in landing[i]
            ]
    return native, rows


def panel(pred, truth):
    strikes = [k for k in truth if not truth[k]["miss"]]
    ids = [k for k in strikes if pred[k] is not None]
    passed = []
    delta = []
    for k in ids:
        p = np.array(pred[k], float)
        e = errors(p, truth[k]["values"])
        if passes(e):
            passed.append(k)
        delta.append(e)
    mae, p90 = {}, {}
    for name, column in zip(METRICS, zip(*delta, strict=True), strict=False):
        data = np.asarray(column)
        data = data[np.isfinite(data)]
        if len(data):
            mae[name] = float(np.mean(data))
            p90[name] = float(np.percentile(data, 90))
    return dict(
        attempts=len(strikes),
        reads=len(ids),
        passed=len(passed),
        noReads=len(strikes) - len(ids),
        whiffs=len(truth) - len(strikes),
        falseLaunches=sum(v["miss"] and pred[k] is not None for k, v in truth.items()),
        landings=sum(pred[k][-1] is not None for k in ids),
        mae=mae,
        p90=p90,
    ), set(passed)


def score(dataset, output, native, baseline, flight, *, native_baseline=False):
    truth = keyed(dataset / "answers/test")
    meta = keyed(dataset / "inputs/test")
    if not truth or set(truth) != set(meta):
        raise ValueError("Unpaired inputs")
    profile = json.loads(flight.read_text())
    pred, rows = read_native(native, truth, profile)
    # Use one still-air profile for both native runs.
    if native_baseline:
        control, _ = read_native(baseline, truth, profile)
    else:
        prior = json.loads(baseline.read_text())
        if set(truth) != set(prior):
            raise ValueError("Unpaired inputs")
        control = {
            k: v["values"][:12] + v["calibrated"] if v else None
            for k, v in prior.items()
        }
    previous, old = panel(control, truth)
    current, new = panel(pred, truth)
    strikes = sorted(k for k, v in truth.items() if not v["miss"])
    gains = np.array([int(k in new) - int(k in old) for k in strikes])
    samples = np.random.default_rng(193).choice(gains, size=(5000, len(gains)))
    result = dict(
        previous=previous,
        current=current,
        gains=len(new - old),
        losses=len(old - new),
        interval=np.percentile(samples.mean(axis=1), [2.5, 97.5]).tolist(),
        setup=sum(r["setupAccepted"] for r in rows.values()),
        latencyMs=np.percentile(
            [r["seconds"] * 1000 for r in rows.values()], [50, 95]
        ).tolist(),
    )
    for name, labels in [("club", meta), ("indoor", truth), ("shape", truth)]:
        result[name] = {}
        for group in sorted({v[name] for v in labels.values()}):
            subset = {k: v for k, v in truth.items() if labels[k][name] == group}
            result[name][str(group)] = panel(pred, subset)[0]
    dump(output, result)
    print(
        json.dumps(
            {k: v for k, v in result.items() if k not in ("club", "indoor", "shape")}
        )
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ["dataset", "output", "native", "baseline", "flight"]:
        parser.add_argument(arg, type=Path)
    parser.add_argument(
        "--native-baseline", action="store_true", help="Compare two native JSONL runs"
    )
    score(**vars(parser.parse_args()))
