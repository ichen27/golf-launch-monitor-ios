"""Freeze native Swift observations and 3D fits before reading field references."""

import argparse
import csv
import hashlib
import json
from pathlib import Path

import numpy as np

from . import flight_field, flight_observations, flight_optics, flight_study
from .flight_optics import REST, TICKS, VIEWS, project
from .flight_score import angles
from .flight_study import digest, geometry, write
from .native_detector import bridge


def evaluate(model, detector, solver, output, events):
    output.mkdir(parents=True)
    inputs = dict(model=digest(model), detector=digest(detector), solver=digest(solver))
    rows = []
    with bridge(detector, model) as predict:
        for row, images in events:
            if images is not None:
                mount = row["input"]
                x, y, z = mount["rest"]
                scale = mount["focal"] / z
                rest = [
                    479.5 + scale * x,
                    269.5 - scale * y,
                    2 * scale * flight_optics.RADIUS,
                ]
                times = np.asarray(row["pts"]) / flight_field.TIMEBASE
                (observations,) = predict(images, times, rest)
                mount["observations"] = observations
                row["ticks"] = [
                    int(np.argmin(abs(times - o[0]))) - 2 for o in observations
                ]
            rows.append(row)
            if len(rows) % 12 == 0:
                print(len(rows), "observations sampled", flush=True)
    valid = [r for r in rows if "input" in r]
    results = geometry(solver, [row["input"] for row in valid])
    for row, fit in zip(valid, results, strict=True):
        row["native"] = fit
    if inputs != dict(
        model=digest(model), detector=digest(detector), solver=digest(solver)
    ):
        raise ValueError("Model or Swift executable changed during evaluation")
    file = output / "predictions.json"
    write(file, rows)
    write(
        output / "freeze.json",
        dict(
            **inputs,
            predictions=digest(file),
        ),
    )
    return rows


def phone(root, markers):
    """Use measured timestamps and actual saved mounts without solving from labels."""
    for item in flight_field.roster(markers):
        video, camera, pts, provenance = flight_field.setup(root, item)
        row = dict(item, **provenance, pts=pts.tolist())
        if np.any((np.diff(pts) > 375) | (np.diff(pts) < 125)):
            row["native"] = dict(result="clockGap")
            yield row, None
            continue
        images = flight_field.frames(video, item["marker"], pts)
        row["luma_sha256"] = hashlib.sha256(images).hexdigest()
        eye = list(camera["eye"])
        height = eye[2]
        eye[2] -= row["tee_mm"] / 1000
        local = dict(camera, eye=eye, width=960, height=540, focal=camera["focal"] / 2)
        row["input"] = flight_observations.mount(str(row["id"]), local, [])
        row["input"]["height"] = height
        yield row, images


def synthetic(count, seeds=flight_study.DEVELOPMENT):
    import cv2

    cv2.setNumThreads(1)
    for seed in list(seeds)[:count]:
        for view in VIEWS:
            for light in flight_optics.LIGHTS:
                control = seed % 5 == 0
                camera, _, frames, _ = flight_optics.burst(
                    seed, view, light, control=control
                )
                token = f"{seed}-{view}-{light}"
                yield (
                    dict(
                        id=token,
                        seed=seed,
                        view=view,
                        light=light,
                        control=control,
                        input=flight_observations.mount(token, camera, []),
                        pts=(TICKS * 250).tolist(),
                    ),
                    np.stack(list(frames)),
                )


def summary(rows):
    good = [r for r in rows if r["result"] == "resolved"]
    return dict(
        attempts=len(rows),
        resolved=len(good),
        tentative=sum(r["result"] == "tentative" for r in rows),
        clock_gap=sum(r["result"] == "clockGap" for r in rows),
        four_observations=sum(r["observations"] >= 4 for r in rows),
        reviewed=sum(r["reviewed"] for r in rows),
        hits=sum(r["hits"] for r in rows),
        native=flight_field.errors(good, "native_error"),
    )


def score(output, root=None):
    file = output / "predictions.json"
    if digest(file) != json.loads((output / "freeze.json").read_bytes())["predictions"]:
        raise ValueError("Frozen predictions changed")
    rows = json.loads(file.read_bytes())
    scores, details = statistics(rows, root)
    write(output / "details.json", details)
    write(output / "score.json", scores)
    for key in (*VIEWS, "all"):
        print(key, scores[key])
    if "controls" in scores:
        print("controls", scores["controls"])


def statistics(rows, root=None):
    details = []
    controls = []
    if root is None:
        for row in rows:
            fit = row["native"]
            if row["control"]:
                controls.append(
                    dict(view=row["view"], light=row["light"], result=fit["result"])
                )
                continue
            camera, pts, velocity = flight_optics.sample(row["seed"], row["view"])
            target = project(camera, pts[:, 2])
            review = {
                int(t): p[:2]
                for t, p in zip(TICKS, target, strict=True)
                if t > 0
                and 0 <= p[0] < 960
                and 0 <= p[1] < 540
                and np.linalg.norm(p[:2] - project(camera, REST)[:2]) > 4
            }
            reference = dict(
                zip(flight_field.METRICS, map(str, angles(velocity)), strict=True)
            )
            details.append(dict(one(row, reference, review), light=row["light"]))
    else:
        with (root / "Shot-matches.csv").open() as f:
            matches = list(csv.DictReader(f))
        reviews = {}
        ids = {row["id"]: row["view"] for row in rows}
        with (root / "Analysis/centers.csv").open() as f:
            for item in csv.DictReader(f):
                key = int(item["sim_index"])
                tick = int(item["after_marker_frames"])
                track = reviews.setdefault(key, {})
                if (
                    tick in track
                    or not 1 <= tick <= 16
                    or ids.get(key) != item["angle"].lower()
                ):
                    raise ValueError("Inconsistent reviewed center")
                track[tick] = [float(item["x_960"]), float(item["y_540"])]
        for row, reference in flight_field.paired(rows, matches):
            details.append(one(row, reference, reviews.get(row["id"], {})))
    scores = {
        key: summary([r for r in details if r["view"] == key or key == "all"])
        for key in (*VIEWS, "all")
    }
    if root is None:
        scores["controls"] = {
            "attempts": len(controls),
            "resolved": sum(c["result"] == "resolved" for c in controls),
        }
        scores["lighting"] = {
            key: summary([r for r in details if r["light"] == key])
            for key in flight_optics.LIGHTS
        }
    else:
        scores["unfilmed"] = len(matches) - len(rows)
    return scores, details


def one(row, reference, centers):
    native = row["native"]
    samples = row.get("input", {}).get("observations", [])
    hits = sum(
        t in centers and np.linalg.norm(np.asarray(o[1:3]) - centers[t]) <= 3
        for t, o in zip(row.get("ticks", []), samples, strict=True)
    )
    result = dict(
        id=row["id"],
        view=row["view"],
        result=native["result"],
        observations=len(samples),
        reviewed=len(centers),
        hits=int(hits),
    )
    if native["result"] in ("resolved", "tentative"):
        truth = [
            float(reference[k]) if reference[k] else None for k in flight_field.METRICS
        ]
        errors = []
        for j, (value, expected) in enumerate(
            zip(angles(native["velocity"]), truth, strict=True)
        ):
            if expected is None:
                errors.append(None)
                continue
            error = float(value - expected)
            errors.append((error + 180) % 360 - 180 if j == 2 else error)
        result.update(reference=truth, native_error=errors)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("model", "detector", "solver", "output"):
        parser.add_argument(name, type=Path)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument(
        "--phone", type=Path, nargs=2, metavar=("RECORDINGS", "MARKERS")
    )
    source.add_argument("--sensor", type=int, choices=range(1, 61))
    args = parser.parse_args()
    events = phone(*args.phone) if args.phone else synthetic(args.sensor)
    evaluate(args.model, args.detector, args.solver, args.output, events)
    score(args.output, args.phone[0] if args.phone else None)
