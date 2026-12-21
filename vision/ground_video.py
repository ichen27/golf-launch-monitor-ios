"""Offline per-position strike experiment with paired video and mount measurements."""

import argparse
import json
import math
from collections import Counter
from pathlib import Path
from uuid import UUID

import numpy as np

from vision.behind_video import L2, MIN_SCALE, WIDTH

# Keep the two Trail optics separate even though both use scanPosition 1.
POSITIONS = {"behind": 0, "trail": 1, "lead": 2, "close": 1}
POSE = ("scanHeightM", "scanTiltDeg", "scanRollDeg")
SCAN = {
    *POSE,
    "scanVersion",
    "scanPosition",
    "scanUpX",
    "scanUpY",
    "scanUpZ",
    "scanGravityErrorDeg",
    "scanHasPair",
}
SIZE = WIDTH + len(POSE)


def _number(x):
    return type(x) in (int, float) and math.isfinite(x)


def _vector(x, width):
    if not isinstance(x, list) or len(x) != width or not all(map(_number, x)):
        raise ValueError("Invalid numeric vector")
    return np.asarray(x, dtype=float)


def _uuid(value):
    if not isinstance(value, str) or str(UUID(value)) != value.lower():
        raise ValueError("Expected a capture UUID")
    return value.lower()


def _unique(pairs):
    d = dict(pairs)
    if len(d) != len(pairs):
        raise ValueError("Duplicate JSON key")
    return d


def _angles(up, position):
    x, y, z = up
    tilt = math.degrees(math.atan2(-z, math.hypot(x, y)))
    roll = math.degrees(math.atan2(y, -x) if position == "behind" else math.atan2(x, y))
    if position == "behind":
        ok = x < -0.7 and abs(y) < 0.35
    elif position == "trail":
        ok = y > 0.7
    elif position == "close":
        ok = abs(tilt - 52.38) <= 3.0001 and abs(roll) <= 1.5001
    else:
        ok = 44.9999 <= tilt <= 75.0001 and abs(roll) <= 1.5001
    if not ok:
        raise ValueError("Mount out of range")
    return tilt, roll


def _pose(scan, position, current):
    """Mirror MatScanSnapshot v1 and cross-check against independent capture pose."""
    if (
        not isinstance(scan, dict)
        or scan.keys() != SCAN
        or not all(map(_number, scan.values()))
    ):
        raise ValueError("Malformed scan")
    height, tilt, roll = (scan[name] for name in POSE)
    lo, hi = [(0.2987, 1.6003), (0.1005, 1.6003), (0.4998, 2.5)][POSITIONS[position]]
    if (
        scan["scanVersion"] != 1
        or scan["scanPosition"] != POSITIONS[position]
        or scan["scanHasPair"] not in ((0, 1) if position == "behind" else (0,))
        or not lo <= height <= hi
        or not 0 <= scan["scanGravityErrorDeg"] < 2
    ):
        raise ValueError("Invalid scan")
    old = [scan["scanUp" + axis] for axis in "XYZ"]
    if abs(math.hypot(*old) - 1) >= 0.0001 or abs(math.hypot(*current) - 1) >= 0.02:
        raise ValueError("Invalid gravity")
    orig_tilt, orig_roll = _angles(old, position)
    current = current / math.hypot(*current)
    _angles(current, position)
    cos = float(np.dot(old, current)) / math.hypot(*old)
    drift = math.degrees(math.acos(min(1, max(-1, cos))))
    if (
        abs(orig_tilt - tilt) >= 0.0001
        or abs(orig_roll - roll) >= 0.0001
        or drift >= 2
        or abs(drift - scan["scanGravityErrorDeg"]) > 0.001
    ):
        raise ValueError("Inconsistent pose")
    return [height, tilt, roll]


def _read(path, key, position):
    record = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=_unique)
    if not isinstance(record, dict) or _uuid(record.get("id", key)) != key:
        raise ValueError("Mismatched ID")
    if any(
        record.get(k, False) is not False
        for k in ("demo", "mountChanged", "interrupted")
    ):
        return "invalid_capture", None
    if "capture" in record:
        capture = record["capture"]
        if (
            _uuid(record["id"]) != key
            or capture["demo"] is not False
            or capture.get("mountChanged", False) is not False
            or capture.get("interrupted", False) is not False
        ):
            return "invalid_capture", None
        if path.name == "shot.json":
            # Behind shots can store placeholder calibration. Use the original clip.
            if record.get("portraitClipID") is not None:
                return "use_original_clip", None
            view = {None: "trail", "lead": "lead", "closeTrail": "close"}[
                record.get("impactCamera")
            ]
            up = _vector(record["calibration"]["up"], 3)
        else:
            if (
                record.get("continuous", {}).get("lastProgressBeforeMountChange")
                is not None
            ):
                return "invalid_capture", None
            if record.get("impactPosition") is not None:
                view = {"Lead side": "lead", "Trail-side impact": "close"}[
                    record["impactPosition"]
                ]
                if record.get("viewpoint") is not None:
                    raise ValueError("Conflicting cameras")
            else:
                view = {"trailArm": "behind", "rear": "trail", "lead": "lead"}[
                    record["viewpoint"]
                ]
            if record["mount"] != ("portrait" if view == "behind" else "landscape"):
                raise ValueError("Wrong mount")
            up = _vector(record["upRaw"], 3)
    else:
        # StrikeCapture writes the UUID in its directory, not its JSON.
        capture = record
        close = record.get("close", False)
        if (
            path.name != "capture.json"
            or type(record["version"]) is not int
            or record["version"] != 1
            or type(close) is not bool
            or record.get("cameraModel") != ("horizontalClose" if close else None)
        ):
            raise ValueError("Unexpected impact archive")
        view = "close" if close else "lead"
        degrees = _vector([record["downTiltDegrees"], record["rollDegrees"]], 2)
        if abs(degrees[0]) > 90 or abs(degrees[1]) > 180:
            raise ValueError("Invalid angles")
        tilt, bank = np.radians(degrees)
        up = np.array(
            [
                math.sin(bank) * math.cos(tilt),
                math.cos(bank) * math.cos(tilt),
                -math.sin(tilt),
            ]
        )
    if view != position:
        return "wrong_position", None
    if "groundScan" not in capture:
        return "missing_scan", None
    return "paired", _pose(capture["groundScan"], position, up)


def join(videos, sidecars, *, position):
    """Left join a video attempt roster against native UUID-folder paths."""
    if position not in POSITIONS:
        raise ValueError("Unknown position")
    paths = {}
    for item in sidecars:
        path = Path(item)
        key = _uuid(path.parent.name)
        if key in paths or path.name not in ("capture.json", "shot.json"):
            raise ValueError("List one native sidecar per UUID")
        paths[key] = path
    rows, seen = [], set()
    for video in videos:
        key = _uuid(video["id"])
        if key in seen or video.get("position", "behind") != position:
            raise ValueError("Duplicate video ID or wrong position")
        seen.add(key)
        row = {"id": key, "position": position, "features": None}
        rows.append(row)
        if video.get("features") is None:
            row["status"] = "missing_video"
        elif key not in paths:
            row["status"] = "missing_sidecar"
        else:
            try:
                x = _vector(video["features"], WIDTH)
                row["status"], pose = _read(paths[key], key, position)
                if pose is not None:
                    row["features"] = x.tolist() + pose
            except (
                OSError,
                ValueError,
                KeyError,
                TypeError,
                AttributeError,
                OverflowError,
            ):
                row["status"] = "invalid_pair"
    return rows


def fit(rows, labels, *, position):
    """Fit a review-only head from separately preflighted training labels."""
    from sklearn.linear_model import LogisticRegression

    targets = {}
    for label in labels:
        key = _uuid(label["id"])
        if (
            key in targets
            or label.keys() != {"id", "split", "strike"}
            or label["split"] != "train"
            or type(label["strike"]) not in (bool, type(None))
        ):
            raise ValueError("Expected unique training labels")
        targets[key] = label["strike"]
    x, y = [], []
    for row in rows:
        key = _uuid(row["id"])
        if (
            position not in POSITIONS
            or row["position"] != position
            or key not in targets
        ):
            raise ValueError("Unmatched training attempt")
        target = targets.pop(key)
        if row["features"] is not None and target is not None:
            x.append(_vector(row["features"], SIZE))
            y.append(target)
    if targets or len(set(y)) != 2:
        raise ValueError("Require matching IDs and both classes among valid pairs")
    mean = np.mean(x, axis=0)
    scale = np.maximum(np.std(x, axis=0), MIN_SCALE)
    design = np.clip((x - mean) / scale, -3, 3)
    clf = LogisticRegression(C=1 / L2, max_iter=500, tol=1e-9).fit(design, y)
    return {
        "version": 1,
        "position": position,
        "mean": mean.tolist(),
        "scale": scale.tolist(),
        "weights": clf.coef_[0].tolist(),
        "bias": float(clf.intercept_[0]),
    }, {"total": len(rows), "fitted": len(y), "unavailable": len(rows) - len(y)}


def predict(model, row):
    """None leaves the separate video-only review in place. No threshold or score override."""
    if (
        type(model["version"]) is not int
        or model["version"] != 1
        or model["position"] not in POSITIONS
        or model["position"] != row["position"]
    ):
        raise ValueError("Incompatible model")
    if row["features"] is None:
        return None
    mean, scale, weights = (
        _vector(model[k], SIZE) for k in ("mean", "scale", "weights")
    )
    if (scale < MIN_SCALE).any() or not _number(model["bias"]):
        raise ValueError("Invalid coefficients")
    z = np.clip((_vector(row["features"], SIZE) - mean) / scale, -3, 3)
    return float(np.exp(-np.logaddexp(0, -(z @ weights + model["bias"]))))


def _rows(path):
    return [
        json.loads(line, object_pairs_hook=_unique)
        for line in path.read_text(encoding="utf-8").splitlines()
    ]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("position", choices=POSITIONS)
    parser.add_argument("video", type=Path)
    parser.add_argument("sidecars", type=Path)
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--train", type=Path)
    group.add_argument("--model", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if bool(args.train) != bool(args.output):
        parser.error("Training requires --output. Other modes write to stdout.")
    try:
        paths = [
            args.sidecars.parent / line
            for line in args.sidecars.read_text(encoding="utf-8").splitlines()
            if line
        ]
        rows = join(_rows(args.video), paths, position=args.position)
        if args.train:
            model, counts = fit(rows, _rows(args.train), position=args.position)
            with args.output.open("x", encoding="utf-8") as out:
                out.write(json.dumps(model, allow_nan=False) + "\n")
            print(json.dumps(counts))
        elif args.model:
            model = json.loads(
                args.model.read_text(encoding="utf-8"), object_pairs_hook=_unique
            )
            for row in rows:
                print(
                    json.dumps(
                        {
                            "id": row["id"],
                            "status": row["status"],
                            "score": predict(model, row),
                        },
                        allow_nan=False,
                    )
                )
        else:
            print(
                json.dumps(
                    {"total": len(rows), "status": Counter(r["status"] for r in rows)}
                )
            )
    except (OSError, KeyError, TypeError, ValueError, OverflowError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
