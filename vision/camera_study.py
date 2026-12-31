"""Freeze camera refits on training and development runs, then compare a reserved replay."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
from itertools import chain
from pathlib import Path

from vision import behind_geometry, camera_calibration, lead_recovery, trail_geometry
from vision.camera_intervals import compare
from vision.measurement_replay import documents, prediction
from vision.measurement_score import GATES, score
from vision.measurement_splits import check, paired_panel, paired_rows
from vision.paired_score import VIEWS, read

VERSION = "camera-accuracy-v1"


def save(path, obj):
    data = json.dumps(obj, allow_nan=False, sort_keys=True)
    with path.open("x") as stream:
        stream.write(data + "\n")


def inventory(roots):
    files = hashlib.sha256()

    def items(root, split):
        rows = read(root / "roster.json")
        if paired_panel(rows)[1] != split:
            raise ValueError(f"expected {split} inputs")
        for i in range(len(rows)):
            for view in VIEWS:
                name = f"{i:03d}-{view}.json"
                for path in (
                    root / "data" / f"{i:03d}" / f"{view}.json",
                    root / "results" / name,
                    root / "geometry" / name,
                ):
                    files.update(hashlib.sha256(path.read_bytes()).digest())
        yield from paired_rows(rows, root / "data")

    result = check(
        chain.from_iterable(items(root, split) for split, root in roots.items()),
        require_hashes=True,
    )
    return dict(result, camera_inputs_sha256=files.hexdigest())


def geometry(root, output):
    """No roster, references or scoring information is needed to refit the tracks."""
    import cv2

    cv2.setNumThreads(1)
    output.mkdir(parents=True, exist_ok=False)
    for i in range(550):
        folder = root / "data" / f"{i:03d}"
        for view in VIEWS:
            name = f"{i:03d}-{view}.json"
            raw = read(root / "results" / name)
            if view == "Behind":
                result = behind_geometry.apply(raw, read(folder / "Behind.json"))
            elif view == "Trail":
                result = trail_geometry.apply(raw, read(folder / "Trail.json"))
            else:
                result = lead_recovery.recover(folder, raw)
            save(output / name, result)


def observed(root, refits):
    """Read selected equipment from camera setup, never from a scoring record."""
    for i in range(550):
        for view in VIEWS:
            meta = read(root / "data" / f"{i:03d}" / f"{view}.json")
            raw = read(refits / f"{i:03d}-{view}.json")
            if raw.get("id", f"{i:03d}") != f"{i:03d}":
                raise ValueError("mismatched native response")
            # These records are copied unchanged from the original camera fit.
            original = read(root / "results" / f"{i:03d}-{view}.json")
            preserved = {
                "Behind": ("track", "station"),
                "Trail": ("track", "club"),
                "Lead": ("raw_detections", "clubPoints"),
            }[view]
            if any(raw.get(k) != original.get(k) for k in preserved):
                raise ValueError("mismatched camera observations")
            row = prediction(str(i), view, raw)
            yield (
                row,
                camera_calibration.features(
                    row["view"], meta["club"], raw, row["values"]
                ),
            )


def training_rows(root, refits, split):
    roster, returns = documents(root, refits, "geometry")
    if roster["split"] != split or split not in ("train", "dev"):
        raise ValueError("only training and development data may enter selection")
    groups = {view.lower(): [] for view in VIEWS}
    for (row, x), reference, original in zip(
        observed(root, refits), roster["rows"], returns["rows"], strict=True
    ):
        if row["view"] != reference["view"] or row["values"] != original["values"]:
            raise ValueError("misaligned native returns")
        if reference["kind"] == "strike":
            groups[row["view"]].append((x, row["values"], reference["reference"]))
    return groups


def _passes(values, reference, gate):
    return all(
        k in values
        and abs(camera_calibration._difference(k, values[k]["value"], reference[k]))
        <= limit
        for k, limit in gate.items()
    )


def choose(train, dev):
    heads = camera_calibration.fit(train, dev)
    # A smaller scalar error can still make the joint reading worse.
    for gate in GATES.values():
        old = sum(_passes(values, ref, gate) for _, values, ref in dev)
        new = sum(
            _passes(camera_calibration.correct(heads, x, values), ref, gate)
            for x, values, ref in dev
        )
        if new < old:
            for k in gate:
                heads.pop(k, None)
    return heads


def fit(train, dev, output):
    from vision.scene_policy import deprecated

    deprecated("camera_study.fit")


def _fit_archived(train, dev, output):
    audit = inventory(dict(train=train, dev=dev))
    fit_rows = training_rows(train, train / "geometry", "train")
    select_rows = training_rows(dev, dev / "geometry", "dev")
    heads = {v: choose(fit_rows[v], select_rows[v]) for v in fit_rows}
    save(output, dict(version=VERSION, inventory=audit, heads=heads))


def evaluate(model, root, destination, roots):
    """Finalize blind candidate rows before loading reference measurements."""
    frozen = read(model)
    if frozen["version"] != VERSION:
        raise ValueError("wrong model version")
    predictions = []
    for row, x in observed(root, root / "geometry"):
        row["values"] = camera_calibration.correct(
            frozen["heads"][row["view"]], x, row["values"]
        )
        predictions.append(row)
    audit = inventory(roots)
    if audit != frozen["inventory"]:
        raise ValueError("input inventory changed after training")
    if root != roots["dev"]:
        audit = inventory(dict(**roots, test=root))
    roster, native = documents(root, root / "results", "native")
    if roster["split"] not in ("dev", "test"):
        raise ValueError("training results may not be scored")
    candidate = dict(native, run="calibrated", rows=predictions)
    for i, (result, original) in enumerate(
        zip(predictions, native["rows"], strict=True)
    ):
        if (
            result["event_id"] != str(i // len(VIEWS))
            or result["view"] != original["view"]
        ):
            raise ValueError("mismatched event")
        result["event_id"] = original["event_id"]
    report = score(roster, candidate, native)
    report["intervals"] = compare(roster, native, candidate)
    report["inventory"] = audit
    report["model_sha256"] = hashlib.sha256(model.read_bytes()).hexdigest()
    destination.mkdir(parents=True, exist_ok=False)
    for name, obj in (
        ("roster", roster),
        ("native", native),
        ("candidate", candidate),
        ("baseline", score(roster, native)),
        ("score", report),
    ):
        save(destination / (name + ".json"), obj)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    refit = commands.add_parser("geometry")
    refit.add_argument("panel", type=Path)
    for name in ("fit", "compare"):
        cmd = commands.add_parser(name)
        for arg in ("train", "dev", "model"):
            cmd.add_argument(arg, type=Path)
        if name == "compare":
            cmd.add_argument("output", type=Path)
            cmd.add_argument("--test", type=Path)
    args = parser.parse_args()
    if args.command == "geometry":
        geometry(args.panel, args.panel / "geometry")
    elif args.command == "fit":
        fit(args.train, args.dev, args.model)
    else:
        roots = dict(train=args.train, dev=args.dev)
        if args.test is not None and args.test.resolve() in {
            args.train.resolve(),
            args.dev.resolve(),
        }:
            parser.error("expected a disjoint test panel")
        evaluate(args.model, args.test or args.dev, args.output, roots)


if __name__ == "__main__":
    main()
