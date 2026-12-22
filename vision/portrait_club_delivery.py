"""Fit and evaluate a club-only delivery model on frozen pre-impact tracks."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
from pathlib import Path

import numpy as np
from sklearn.neural_network import MLPRegressor
from sklearn.preprocessing import StandardScaler

from vision.engine_video import DELIVERY
from vision.portrait_club_score import rows


def features(m, trace):
    """Project five rays to the plane normal to the calibrated ball ray."""
    rotation = np.asarray(m["matrix"], float)
    eye = np.asarray(m["eye"], float)
    points = np.array([[p["x"], p["y"]] for p in trace["points"]], float)
    focal, scan, tee = m["focal"], m["scan"], m["teeMM"]
    if (
        rotation.shape != (3, 3)
        or not np.allclose(rotation.T @ rotation, np.eye(3), atol=1e-5)
        or eye.shape != (3,)
        or not np.isfinite(eye).all()
        or not 0 < focal < 1e5
        or not 0 <= scan <= 0.01
        or not 0 <= tee <= 102
        or points.shape != (5, 2)
        or np.shape(m["offset"]) != (2,)
        or np.shape(m["address"]) != (2,)
    ):
        raise ValueError("Expected a calibrated upright five-point trace")
    local = np.vstack((m["address"], points))
    pixels = local + m["offset"]
    if not (
        (local >= 0) & (local < [464, 256]) & (pixels >= 0) & (pixels < [540, 960])
    ).all():
        raise ValueError("Point outside upright image")
    rays = (
        np.column_stack(
            ((pixels[:, 0] - 269.5) / focal, (479.5 - pixels[:, 1]) / focal, np.ones(6))
        )
        @ rotation
    )
    view = rays[0] / np.linalg.norm(rays[0])
    right = np.cross([0, 0, 1], view)
    depth = rays[1:] @ view
    distance = np.linalg.norm(eye - [0, 0, tee / 1000 + 0.021335])
    if np.linalg.norm(right) < 1e-5 or min(depth) <= 0.2 or not 0.1 < distance < 10:
        raise ValueError("Invalid camera projection")
    right /= np.linalg.norm(right)
    up = np.cross(view, right)
    xy = distance * (rays[1:] @ np.array([right, up]).T) / depth[:, None]
    # Upright x is opposite to sensor row. Center times on the middle sample.
    time = np.arange(-2, 3) - 240 * scan * (pixels[1:, 0] - pixels[3, 0]) / 540
    if np.any(np.diff(time) <= 0):
        raise ValueError("Reversed sample timing")
    design = np.column_stack((time**2, time, np.ones(5)))
    coeff = np.linalg.lstsq(design, xy, rcond=None)[0]
    return np.r_[
        distance,
        view,
        tee,
        coeff.ravel(),
        np.linalg.norm(coeff, axis=1),
        np.linalg.norm(xy - design @ coeff),
        xy.ravel(),
    ]


def tracks(path):
    readings = rows(path)
    if not readings or not all(isinstance(k, str) and k for k in readings):
        raise ValueError("No traces or missing IDs")
    return {
        key: None if row["learned"] is None else features(row["m"], row["learned"])
        for key, row in readings.items()
    }


def labels(folder, keys, seen):
    answers = {p.stem: json.loads(p.read_text()) for p in folder.glob("*.json")}
    if set(answers) != set(keys):
        raise ValueError("Unmatched synthetic references")
    families = {r["family"] for r in answers.values()}
    if not all(families) or families & seen:
        raise ValueError("Missing family or overlap across splits")
    seen.update(families)
    for item in answers.values():
        y = item["delivery"]
        if item["miss"] != (y is None) or (
            y is not None
            and (np.shape(y) != (len(DELIVERY),) or not np.isfinite(y).all())
        ):
            raise ValueError("Invalid delivery reference")
    return answers


def examples(root, split, seen):
    rows = tracks(root / (split + ".jsonl"))
    truth = labels(root / "extended" / split / "answers", rows, seen)
    pairs = [
        (x, truth[k]["delivery"])
        for k, x in rows.items()
        if x is not None and not truth[k]["miss"]
    ]
    if len(pairs) < 20:
        raise ValueError("Insufficient qualified strikes")
    x, y = zip(*pairs)
    return np.array(x), np.array(y)


def predict(net, x):
    z = (np.asarray(x) - net["inputMean"]) / net["inputScale"]
    for i, (w, b) in enumerate(zip(net["weights"], net["biases"], strict=True)):
        z = z @ w + b
        if i < 2:
            z = np.maximum(z, 0)
    return z * net["outputScale"] + net["outputMean"]


def fit(root, destination):
    from vision.scene_policy import deprecated

    deprecated("portrait_club_delivery.fit")


def _fit_archived(root, destination):
    seen = set()
    x, y = examples(root, "train", seen)
    dx, dy = examples(root, "dev", seen)
    if set(json.loads((root / "cnn/fit.json").read_text())["families"]) != seen:
        raise ValueError("Locator and delivery training partitions disagree")
    xs, ys = StandardScaler().fit(x), StandardScaler().fit(y)
    regressor = MLPRegressor(
        hidden_layer_sizes=(48, 32), random_state=22, early_stopping=True, max_iter=250
    ).fit(xs.transform(x), ys.transform(y))
    net = dict(
        weights=[w.tolist() for w in regressor.coefs_],
        biases=[b.tolist() for b in regressor.intercepts_],
        inputMean=xs.mean_.tolist(),
        inputScale=xs.scale_.tolist(),
        outputMean=ys.mean_.tolist(),
        outputScale=ys.scale_.tolist(),
    )
    dev = predict(net, dx)
    np.testing.assert_allclose(
        dev, ys.inverse_transform(regressor.predict(xs.transform(dx)))
    )
    median = np.median(y, axis=0)
    report = dict(
        train=len(x),
        development=len(dx),
        epochs=regressor.n_iter_,
        fields=DELIVERY,
        median=median.tolist(),
        devMAE=np.mean(abs(dev - dy), axis=0).tolist(),
        medianMAE=np.mean(abs(median - dy), axis=0).tolist(),
    )
    destination.mkdir()
    with (destination / "ClubDelivery.json").open("x") as f:
        json.dump(net, f, allow_nan=False)
    report["sha256"] = hashlib.sha256(
        (destination / "ClubDelivery.json").read_bytes()
    ).hexdigest()
    with (destination / "fit.json").open("x") as f:
        json.dump(dict(report, families=sorted(seen)), f, allow_nan=False)
    print(json.dumps(report, indent=2))


def errors(reference, **methods):
    """Compute every MAE on the same per-field subset, preserving empty metrics."""
    truth = np.asarray(reference, float).reshape((-1, len(DELIVERY)))
    if np.isinf(truth).any():
        raise ValueError("Invalid reference")
    valid = np.isfinite(truth)
    result = {"reads": len(truth), "labels": valid.sum(axis=0).tolist()}
    for key, values in methods.items():
        x = np.asarray(values, float).reshape((-1, len(DELIVERY)))
        if x.shape != truth.shape or not np.isfinite(x).all():
            raise ValueError("Invalid delivery prediction")
        delta = np.abs(truth - x)
        result[key] = [
            float(col[mask].mean()) if mask.any() else None
            for col, mask in zip(delta.T, valid.T)
        ]
    return result


def synthetic(root, net, fit_info):
    # Freeze predictions before inspecting delivery labels or grouping by view.
    points = tracks(root / "test.jsonl")
    pred = {k: predict(net, x) for k, x in points.items() if x is not None}
    truth = labels(root / "extended/test/answers", points, set(fit_info["families"]))
    misses = [k for k, r in truth.items() if r["miss"]]
    result = dict(whiffs=len(misses), whiffTracks=sum(k in pred for k in misses))
    for view in sorted({r["view"] for r in truth.values()}):
        strikes = [k for k, r in truth.items() if not r["miss"] and r["view"] == view]
        common = [k for k in strikes if k in pred]
        result[view] = dict(
            attempts=len(strikes),
            **errors(
                [truth[k]["delivery"] for k in common],
                learned=[pred[k] for k in common],
                median=[fit_info["median"]] * len(common),
            ),
        )
    return result


def annotated(path):
    """Manual centers enter the diagnostic only after fitting and prediction."""
    import csv

    found = {}
    with path.open() as f:
        for row in csv.DictReader(f):
            frame = int(row["k"])
            group = found.setdefault(row["id"], {})
            if frame in group or row["extended_visible"] != "1":
                raise ValueError("Missing or duplicate manual center")
            group[frame] = dict(x=float(row["x"]), y=float(row["y"]))
    if not found or any(set(points) != set(range(5)) for points in found.values()):
        raise ValueError("Incomplete manual centers")
    return {
        k: dict(points=[points[i] for i in range(5)]) for k, points in found.items()
    }


def field(net, traces, answers, current, centers, controls, alternate=None):

    data = rows(traces)
    predicted = {
        k: predict(net, features(r["m"], r["learned"]))
        for k, r in data.items()
        if r["learned"] is not None
    }
    fallback = {
        k: predict(net, features(r["m"], r["legacy"]))
        for k, r in data.items()
        if k not in predicted and r["legacy"] is not None
    }
    combined = predicted | fallback
    other = {}
    if alternate:
        test = rows(alternate)
        if test.keys() != data.keys() or any(
            test[k]["m"] != data[k]["m"] for k in data
        ):
            raise ValueError("Comparison must use identical clips and cameras")
        other = {
            k: predict(net, features(r["m"], r["learned"]))
            for k, r in test.items()
            if r["learned"] is not None
        }
    original = rows(current)
    manual = annotated(centers)
    attempts = json.loads(answers.read_text())["shots"]
    truth = {}
    for shot in attempts:
        if shot["clip"] is None:
            continue
        key = f"{shot['clip']:02d}-0"
        if key in truth:
            raise ValueError("Repeated reference clip")
        truth[key] = [shot["ref"][field] for field in DELIVERY]
    extra = set(controls.read_text().splitlines())
    if (
        truth.keys() != original.keys()
        or truth.keys() != manual.keys()
        or truth.keys() & extra
        or truth.keys() | extra != data.keys()
    ):
        raise ValueError("Unmatched phone predictions, references or controls")
    hand = {k: predict(net, features(data[k]["m"], manual[k])) for k in truth}
    common = [k for k in truth if k in predicted]
    union = [k for k in truth if k in combined]

    def compare(keys, **methods):
        return errors(
            [truth[k] for k in keys],
            current=[original[k]["values"][3:10] for k in keys],
            annotated=[hand[k] for k in keys],
            **methods,
        )

    result = dict(
        attempts=len(attempts),
        missingClip=len(attempts) - len(truth),
        controls=len(extra),
        controlTracks=len(predicted.keys() & extra),
        combinedControlTracks=len(combined.keys() & extra),
        combined=compare(union, learnedFirst=[combined[k] for k in union]),
        matched=compare(truth),
        paired=compare(common, learned=[predicted[k] for k in common]),
    )
    if alternate:
        shared = [k for k in common if k in other]
        result["shared"] = compare(
            shared,
            learned=[predicted[k] for k in shared],
            alternate=[other[k] for k in shared],
        )
    return result


def score(root, destination, phone=None, alternate=None):
    info = json.loads((destination / "fit.json").read_text())
    payload = (destination / "ClubDelivery.json").read_bytes()
    if (
        hashlib.sha256(payload).hexdigest() != info["sha256"]
        or tuple(info["fields"]) != DELIVERY
    ):
        raise ValueError("Changed delivery model or output order")
    net = json.loads(payload)
    result = dict(fields=DELIVERY, synthetic=synthetic(root, net, info))
    if phone:
        result["phone"] = field(net, *phone, alternate=alternate)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", choices=("fit", "score"))
    parser.add_argument("root", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument(
        "--phone",
        nargs=5,
        type=Path,
        metavar=("TRACES", "ANSWERS", "CURRENT", "CENTERS", "CONTROLS"),
    )
    parser.add_argument(
        "--alternate", type=Path, help="Paired traces with a second locator"
    )
    args = parser.parse_args()
    if args.alternate and not args.phone:
        parser.error("--alternate requires --phone")
    if args.stage == "fit":
        if args.phone:
            parser.error("Phone files are for scoring only")
        fit(args.root, args.destination)
    else:
        print(
            json.dumps(
                score(args.root, args.destination, args.phone, args.alternate),
                indent=2,
                allow_nan=False,
            )
        )
