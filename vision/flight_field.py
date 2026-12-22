"""Replay an unmarked, event-aligned Dimple field panel with frozen weights.

The marker list supplies the video filename, event time in seconds, position,
and pre-shot ball centre in the unrotated 960 x 540 raster. Never infer club
or launch from the list. The archived side markers were reviewed with the
aid of reference times. This is a development replay, not a trigger test.
"""

import argparse
import csv
import hashlib
import json
import re
import subprocess
from pathlib import Path

import numpy as np

from . import flight_observations as detector
from . import flight_velocity
from .continuous_camera import BEFORE, headers, profile
from .flight_optics import TICKS, VIEWS
from .flight_score import angles
from .flight_study import digest, geometry, write
from .measurement_splits import check
from .recorded_camera import extract

TIMEBASE = 60_000


def roster(path):
    """Only receive observable inputs. In particular discard any club label."""
    rows = json.loads(path.read_text())
    keys = ("id", "view", "file", "marker", "x", "y")
    items = [{k: row[k] for k in keys} for row in rows]
    if (
        not items
        or any(type(r["id"]) is not int or r["view"] not in VIEWS for r in items)
        or len({r["id"] for r in items}) != len(items)
        or len({(r["file"], r["marker"]) for r in items}) != len(items)
        or any(not np.isfinite(r["marker"]) or r["marker"] <= 0 for r in items)
    ):
        raise ValueError("Expected unique events and positive movie times")
    return items


def inventory(markers, day, output):
    """Preserve the whole previously reviewed session on the development side."""
    rows = []
    for item in roster(markers):
        token = f"field-{day}-{item['id']}"
        rows.append(
            dict(
                event_id=token,
                family_id=token,
                day=day,
                dataset="dimple-field",
                version="v1",
                split="dev",
                modality="phone",
                view=item["view"],
            )
        )
    report = check(rows)
    output.parent.mkdir(exist_ok=True, parents=True)
    with output.open("x") as stream:
        for row in rows:
            print(json.dumps(row, sort_keys=True), file=stream)
    return report


def setup(root, item):
    """Reconstruct the saved geometry. Never substitute a retrospective height."""
    video = (root / item["file"]).resolve()
    sidecar = video.with_name("capture.json").resolve()
    if (
        not video.is_relative_to(root.resolve())
        or not sidecar.is_relative_to(root.resolve())
        or video.suffix.lower() != ".mov"
    ):
        raise ValueError("Expected original MOV and adjacent setup under input root")
    record = json.loads(sidecar.read_text())
    if video.parent.name != record["id"]:
        raise ValueError("Movie and capture IDs disagree")
    view = item["view"]
    marker = item["marker"]
    tee = record["teeMM"]
    if view == "behind":
        pose = extract(view, video, record)
        if (
            pose["timescale"] != TIMEBASE
            or pose["fps"] != 240
            or not pose["verified_clock"]
            or abs(record["automatic"]["offsetSeconds"] - marker) > 0.0021
            or not np.allclose(
                pose["setup_px"], 2 * np.array([item["x"], item["y"]]) + 0.5
            )
        ):
            raise ValueError("Expected 240 Hz Behind trigger and saved address")
        stamp = np.asarray(pose["pts"])
        index = int(np.argmin(abs(stamp - TIMEBASE * marker)))
        if (
            index < 2
            or index + 24 >= len(stamp)
            or abs(stamp[index] - marker * TIMEBASE) > 1
        ):
            raise ValueError("Incomplete Behind window")
        pose["mount_changed"] = record.get("mountChanged", False)
        source = "saved trigger and lock"
    else:
        pose, _ = profile(dict(item, teeMM=tee), record, headers(video, marker))
        stamp = np.asarray(pose["pts"])
        index = BEFORE
        source = "reviewed departure and address"
    pts = stamp[index + TICKS] - stamp[index]
    return (
        video,
        pose["camera"],
        pts,
        dict(
            marker_source=source,
            initial_height_cm=record["lensCM"],
            tee_mm=tee,
            heading=pose["heading_source"],
            mount_changed=pose["mount_changed"],
            initial_angle_in_range=pose.get("initial_angle_in_range"),
            setup_sha256=digest(sidecar),
        ),
    )


def frames(video, marker, pts):
    return window(video, marker, pts, before=2)[0]


def window(video, marker, pts, *, before):
    """One short bounded decode. Check every displayed timestamp against packets."""
    if before not in (2, 12):
        raise ValueError("Expected native or temporal pre-roll")
    cmd = [
        "ffmpeg",
        "-nostdin",
        "-hide_banner",
        "-nostats",
        "-loglevel",
        "info",
        "-xerror",
        "-copyts",
        "-noautorotate",
        "-threads",
        "1",
        "-filter_threads",
        "1",
        "-ss",
        str(max(0, marker - (0.028 if before == 2 else 0.070))),
        "-i",
        str(video),
        "-map",
        "0:v:0",
        "-vf",
        "scale=960:540:flags=area,format=gray,showinfo=checksum=0",
        "-frames:v",
        str(35 if before == 2 else 48),
        "-fps_mode",
        "passthrough",
        "-threads",
        "1",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "gray",
        "pipe:1",
    ]
    proc = subprocess.run(cmd, capture_output=True, check=True)
    images = np.frombuffer(proc.stdout, dtype=np.uint8).reshape(-1, 540, 960)
    parsed = re.findall(rb"\bn:\s*\d+ pts:\s*(-?\d+)", proc.stderr)
    clock = np.array(parsed[: len(images)], dtype=np.int64)
    if (
        b"time_base: 1/60000," not in proc.stderr
        or len(clock) != len(images)
        or len(clock) < 27
    ):
        raise ValueError("Unexpected decoded clock")
    index = int(np.argmin(abs(clock - TIMEBASE * marker)))
    if (
        not before <= index < len(images) - 24
        or abs(clock[index] - TIMEBASE * marker) > 1
        or not np.array_equal(clock[index + TICKS] - clock[index], pts)
    ):
        raise ValueError("Packet and decode clocks disagree")
    return images[index - before : index + 25], clock[
        index - before : index + 25
    ] - clock[index]


def observe(camera, tee_mm, pts, images, models, token):
    """Rebase the model to tee level, then restore the actual height for Swift."""
    eye = list(camera["eye"])
    height = eye[2]
    eye[2] -= tee_mm / 1000
    local = dict(camera, eye=eye, width=960, height=540, focal=camera["focal"] / 2)
    offers, selected = detector.candidates(local, TICKS, images)
    samples = detector.observe(offers, models[selected])
    # Candidate scoring uses the frame index. Swift gets measured times from
    # the MOV. No synthetic row correction when actual readout is unknown.
    ticks = [round(s[0] * 240) for s in samples]
    for tick, sample in zip(ticks, samples, strict=True):
        sample[0] = float(pts[tick + 2] / TIMEBASE)
    request = detector.mount(token, local, samples)
    request["height"] = height
    return dict(input=request, ticks=ticks, selected=selected, offers=len(offers))


def predict(root, markers, weights, binary, output):
    import cv2
    import joblib

    cv2.setNumThreads(1)
    frozen = json.loads((weights / "freeze.json").read_text())
    if digest(binary) != frozen["bridge"] or any(
        digest(weights / key) != frozen["artifacts"][key]
        for key in ("observations.joblib", "velocity.json")
    ):
        raise ValueError("Model or bridge changed since freeze")
    models = joblib.load(weights / "observations.joblib")
    velocity = json.loads((weights / "velocity.json").read_text())
    items = roster(markers)
    output.mkdir(exist_ok=False, parents=True)
    rows = []
    for item in items:
        video, camera, pts, provenance = setup(root, item)
        row = dict(item, **provenance, pts=pts.tolist())
        if np.any((np.diff(pts) > 375) | (np.diff(pts) < 125)):
            row["native"] = dict(result="clockGap")
        else:
            images = frames(video, item["marker"], pts)
            row["luma_sha256"] = hashlib.sha256(images).hexdigest()
            row.update(
                observe(
                    camera, provenance["tee_mm"], pts, images, models, str(item["id"])
                )
            )
        rows.append(row)
        print(
            f"{len(rows)}/{len(items)} {item['view']} • {len(row.get('ticks', []))} observations",
            flush=True,
        )
    valid = [row for row in rows if "input" in row]
    results = geometry(binary, [row["input"] for row in valid])
    for row, fit in zip(valid, results, strict=True):
        row["native"] = fit
        corrected = flight_velocity.predict(velocity, row["input"], fit)
        row["corrected"] = None if corrected is None else corrected.tolist()
    write(output / "predictions.json", rows)
    write(
        output / "freeze.json",
        dict(
            predictions=digest(output / "predictions.json"),
            markers=digest(markers),
            source=digest(Path(__file__)),
            model=digest(weights / "freeze.json"),
            bridge=frozen["bridge"],
            weights=frozen["artifacts"],
        ),
    )


def paired(predictions, matches):
    """Require every filmed event, one track per unique monitor measurement.

    The field manifest uses the 1-based index of the original session CSV
    including unfilmed attempts. Also check video, camera and time independently.
    """
    by_id = {row["id"]: row for row in predictions}
    if len(by_id) != len(predictions) or not by_id:
        raise ValueError("Missing or duplicate predictions")
    seen = set()
    for index, reference in enumerate(matches, 1):
        if not reference["camera"]:
            continue
        row = by_id.pop(index, None)
        measurement = reference["measurement_id"]
        if (
            not measurement
            or measurement in seen
            or row is None
            or row["view"] != reference["camera"].lower()
            or row["file"] != reference["video"]
            or not abs(row["marker"] - float(reference["movie_seconds"])) <= 0.00003
        ):
            raise ValueError("Incomplete or ambiguous paired field panel")
        seen.add(measurement)
        yield row, reference
    if by_id:
        raise ValueError("Unmatched predictions")


METRICS = ("tm_ball_mph", "tm_launch_deg", "tm_direction_deg")


def detail(row, reference, centers):
    native = row["native"]
    result = native["result"]
    observed = dict(
        zip(
            row.get("ticks", []),
            row.get("input", {}).get("observations", []),
            strict=True,
        )
    )
    # Reviewed centers are diagnostics on unambiguous frames only. They are
    # never used as substitutes for model detections or as inputs to Swift.
    hits = sum(
        1
        for frame, xy in centers.items()
        if frame in observed
        and np.linalg.norm(np.asarray(observed[frame][1:3]) - xy) <= 3
    )
    item = dict(
        id=row["id"],
        view=row["view"],
        result=result,
        observations=len(observed),
        reviewed=len(centers),
        hits=hits,
        inliers=native.get("count", 0),
        arm=row.get("selected"),
    )
    if result in ("clockGap", "noFit"):
        return item
    if result not in ("resolved", "tentative"):
        raise ValueError("Unexpected reading status")
    truth = [float(reference[k]) if reference[k] else None for k in METRICS]
    item["reference"] = truth
    for key, vector in (
        ("native", native["velocity"]),
        ("corrected", row["corrected"]),
    ):
        estimated = angles(vector)
        errors = []
        for i, (estimate, actual) in enumerate(zip(estimated, truth, strict=True)):
            if actual is None:
                errors.append(None)
                continue
            delta = float(estimate - actual)
            errors.append((delta + 180) % 360 - 180 if i == 2 else delta)
        item[key + "_error"] = errors
    return item


def errors(rows, key):
    result = {}
    for index, name in enumerate(("speed_mph", "elevation_deg", "direction_deg")):
        values = [r[key][index] for r in rows if r[key][index] is not None]
        result[name] = dict(
            n=len(values),
            mae=float(np.mean(np.abs(values))) if values else None,
            bias=float(np.mean(values)) if values else None,
        )
    result["within_all_limits"] = sum(
        all(
            error is not None and abs(error) <= limit
            for error, limit in zip(row[key], (3, 1.5, 1.5), strict=True)
        )
        for row in rows
    )
    return result


def summarize(rows):
    accepted = [r for r in rows if r["result"] == "resolved"]
    tentative = [r for r in rows if r["result"] == "tentative"]
    return dict(
        attempts=len(rows),
        resolved=len(accepted),
        tentative=len(tentative),
        no_fit=sum(r["result"] == "noFit" for r in rows),
        clock_gap=sum(r["result"] == "clockGap" for r in rows),
        day=sum(r["arm"] == "day" for r in rows),
        mixed=sum(r["arm"] == "mixed" for r in rows),
        four_observations=sum(r["observations"] >= 4 for r in rows),
        reviewed_centers=sum(r["reviewed"] for r in rows),
        matched_within_three_px=sum(r["hits"] for r in rows),
        four_reviewed=sum(r["reviewed"] >= 4 for r in rows),
        four_matched=sum(r["hits"] >= 4 for r in rows),
        native=errors(accepted, "native_error"),
        corrected=errors(accepted, "corrected_error"),
        tentative_diagnostic=errors(tentative, "native_error"),
    )


def score(matches, output, centers=None):
    frozen = json.loads((output / "freeze.json").read_text())
    path = output / "predictions.json"
    if digest(path) != frozen["predictions"]:
        raise ValueError("Field predictions changed before scoring")
    predictions = json.loads(path.read_text())
    with matches.open() as stream:
        references = list(csv.DictReader(stream))
    reviews = {}
    if centers is not None:
        views = {r["id"]: r["view"] for r in predictions}
        with centers.open() as stream:
            for row in csv.DictReader(stream):
                event = int(row["sim_index"])
                frame = int(row["after_marker_frames"])
                accepted = reviews.setdefault(event, {})
                if (
                    frame in accepted
                    or not 1 <= frame <= 16
                    or views.get(event) != row["angle"].lower()
                ):
                    raise ValueError("Unknown or duplicate reviewed center")
                accepted[frame] = [float(row["x_960"]), float(row["y_540"])]
    records = [
        detail(row, reference, reviews.get(row["id"], {}))
        for row, reference in paired(predictions, references)
    ]
    totals = {
        view: summarize([r for r in records if r["view"] == view]) for view in VIEWS
    }
    result = dict(
        scope="Marker-aligned development replay with unverified saved mounts. No automatic trigger or field accuracy claim.",
        attempts=len(references),
        unfilmed=len(references) - len(records),
        predictions=frozen["predictions"],
        matches=digest(matches),
        centers=digest(centers) if centers else None,
        views=totals,
        combined=summarize(records),
    )
    write(output / "details.json", records)
    write(output / "score.json", result)
    print(json.dumps(result, indent=2))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="operation", required=True)
    idx = sub.add_parser("inventory")
    idx.add_argument("markers", type=Path)
    idx.add_argument("day")
    idx.add_argument("output", type=Path)
    fit = sub.add_parser("predict", help="Use only trusted local fitted joblib files")
    for name in ("root", "markers", "weights", "binary", "output"):
        fit.add_argument(name, type=Path)
    test = sub.add_parser("score")
    for name in ("matches", "output"):
        test.add_argument(name, type=Path)
    test.add_argument("--centers", type=Path)
    args = p.parse_args()
    if args.operation == "inventory":
        print(inventory(args.markers, args.day, args.output))
    elif args.operation == "predict":
        predict(args.root, args.markers, args.weights, args.binary, args.output)
    else:
        score(args.matches, args.output, args.centers)


if __name__ == "__main__":
    main()
