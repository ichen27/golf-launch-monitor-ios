"""Score a frozen shared impact model on archived synthetic camera outputs.

Run python -m vision.shared_replay MODEL_PATH. No training or selection takes
place here. Launch stays fixed. Reference labels and archived spin are available
only to the scorer. A missing launch cannot be rescued by the impact model.
"""

import argparse
import csv
import hashlib
import json
from dataclasses import dataclass
from pathlib import Path

import numpy as np

from vision.impact_views import VIEWS
from vision.shared_impact import load_model, predict

EXAMPLES = Path(__file__).resolve().parents[1] / "examples"
DELIVERY = (
    "speed_mph",
    "path_deg",
    "attack_deg",
    "face_deg",
    "loft_deg",
    "lateral_mm",
    "height_mm",
)
SPIN = ("rpm", "axis_deg")
MISSING = float("nan")


@dataclass(frozen=True)
class Attempt:
    club: str
    values: tuple
    speed_error: float
    baseline_spin: tuple
    reference: tuple | None  # None denotes a whiff. Never used to decide inference.


def close_attempt(row):
    # The club was selected before the recording (vision/trail_audit.py).
    # Only read_* measurements are eligible. The control and previous fits
    # are benchmark comparisons, not evidence available on the phone.
    def fields(prefix, *names):
        return tuple(float(row[prefix + name] or "nan") for name in names)

    def outputs(prefix):
        return (
            *fields(prefix, "club_mph", "path_deg"),
            MISSING,  # Neither a measured attack nor a reference attack in this CSV.
            *fields(
                prefix,
                "face_deg",
                "loft_deg",
                "lateral_mm",
                "height_mm",
                "spin_rpm",
                "axis_deg",
            ),
        )

    launch = fields("read_", "ball_mph", "elevation_deg", "azimuth_deg")
    observed = outputs("read_")
    return Attempt(
        {"Driver": "Driver", "7i": "7 iron"}[row["club"]],
        launch + observed[:7],
        MISSING,
        observed[7:],
        None if int(row["whiff"]) else outputs("truth_"),
    )


def trail_attempt(club, view, truth):
    launch = view.get("launch", {})
    values = [launch.get(k, MISSING) for k in ("mph", "elevation", "direction")]
    reading = view.get("club")
    speed_error = MISSING
    if reading:
        # iOS/Core/StudySpin.swift reliable(). The archive predates the extra
        # pathError/attackError checks, so this remains a proxy for live Trail.
        speed, path, attack = (reading[k] for k in ("speed", "path", "attack"))
        count, error = reading["count"], reading["speedError"]
        if (
            5 <= count <= 12
            and 3 <= speed <= 117
            and (speed >= 18 or (count >= 8 and error <= 3))
            and 0 < error <= min(8, speed / 4)
            and abs(path) <= 19
            and -10 <= attack <= 7
        ):
            values.extend((speed, path, attack))
            speed_error = error
    # orientation is inferred, pose_mm uses an older contact method, and
    # neither provides the current app's independent contact observations.
    values.extend([MISSING] * (10 - len(values)))
    spin = view.get("spin", {})
    reference = None
    if not truth["miss"]:
        reference = (
            *(
                truth[k]
                for k in ("speed", "path", "attack", "face", "loft", "side", "height")
            ),
            *truth["shot"][-2:],
        )
    return Attempt(
        club,
        tuple(values),
        speed_error,
        (spin.get("rpm", MISSING), spin.get("axisDegrees", MISSING)),
        reference,
    )


def archives():
    with (EXAMPLES / "trail-impact/trials.csv").open(newline="") as stream:
        rows = list(csv.DictReader(stream))
    if [int(row["index"]) for row in rows] != list(range(208, 520)):
        raise ValueError("Incomplete or reordered close Trail test panel")
    yield "close", "close", [close_attempt(row) for row in rows]

    for name, filename, start, views in [
        ("trail_grid_proxy", "rows", 0, set(VIEWS)),
        ("trail_repeat_proxy", "repeat-rows", 52, {"range", "narrow", "shutter"}),
    ]:
        rows = json.loads((EXAMPLES / f"impact-views/{filename}.json").read_text())
        if len(rows) != 52:
            raise ValueError(f"Incomplete {name} panel")
        attempts = []
        for i, row in enumerate(rows, start):
            if row["truth"]["seed"] != 14261000 + i or set(row["views"]) != views:
                raise ValueError(f"Incomplete or reordered {name} panel")
            # Setup alternates Driver and 7 iron (vision/impact_views.py:48–52,
            # 149–150). Never infer the club from the reference measurements.
            club = "Driver" if i % 2 == 0 else "7 iron"
            for view in row["views"].values():
                attempts.append(trail_attempt(club, view, row["truth"]))
        yield name, "trail", attempts


def infer(predict, view, attempts):
    values = np.array([a.values for a in attempts], dtype=float)
    launch = np.isfinite(values[:, :3]).all(axis=1)
    selected = values[launch]
    if view == "trail":
        # SharedImpactCapture requires two additional angle uncertainties
        # before passing path and attack. The historical archive lacks both.
        # Retain those archived estimates only for baseline scoring.
        selected[:, 4:6] = np.nan
    sigma = np.full_like(selected, np.nan)
    sigma[:, 3] = np.array([a.speed_error for a in attempts])[launch]
    source = np.full(selected.shape, "estimated", dtype="U9")
    source[:, :3] = "tracked"
    source[~np.isfinite(selected)] = "missing"
    candidate = np.full((len(attempts), 9), np.nan)
    if len(selected):
        predictions = np.asarray(
            predict(
                np.repeat(view, len(selected)),
                np.array([a.club for a in attempts])[launch],
                selected,
                sigma,
                source,
            ),
            dtype=float,
        )
        if predictions.shape != (len(selected), 9) or np.isinf(predictions).any():
            raise ValueError("Expected nine finite or missing outputs per launch")
        candidate[launch] = predictions
    return candidate


def rate(count, total):
    return count / total if total else None


def compare(reference, baseline, candidate, whiff, names, limits=None):
    """Coverage and paired errors for a field or a jointly required pair."""
    eligible = ~whiff & np.isfinite(reference).all(axis=1)
    total = int(eligible.sum())
    returned = [np.isfinite(p).all(axis=1) for p in (baseline, candidate)]
    common = eligible & returned[0] & returned[1]

    def errors(prediction, mask):
        delta = prediction[mask] - reference[mask]
        if names == SPIN:
            delta[:, 1] = (delta[:, 1] + 180) % 360 - 180
        absolute = np.abs(delta)
        stats = {
            "mae": {
                key: float(column.mean()) if len(column) else None
                for key, column in zip(names, absolute.T, strict=True)
            }
        }
        if limits is not None:
            stats["passes"] = int((absolute <= limits).all(axis=1).sum())
            stats["pass_rate_on_reads"] = rate(stats["passes"], len(absolute))
        return stats

    report = {
        "strikes": total,
        "whiffs": int(whiff.sum()),
        "common": {
            "reads": int(common.sum()),
            "return_rate": rate(int(common.sum()), total),
        },
    }
    for name, prediction, valid in zip(
        ("baseline", "candidate"), (baseline, candidate), returned, strict=True
    ):
        mask = eligible & valid
        count = int(mask.sum())
        report[name] = dict(
            reads=count,
            no_reads=total - count,
            return_rate=rate(count, total),
            whiff_returns=int((valid & whiff).sum()),
            whiff_return_rate=rate(int((valid & whiff).sum()), report["whiffs"]),
            **errors(prediction, mask),
        )
        if limits is not None:
            report[name]["pass_rate"] = rate(report[name]["passes"], total)
        report["common"][name] = errors(prediction, common)
    return report


def score_panel(view, attempts, predict):
    predicted = infer(predict, view, attempts)
    reference = np.array([a.reference or (MISSING,) * 9 for a in attempts])
    baseline = np.array([a.values[3:] + a.baseline_spin for a in attempts])
    whiff = np.array([a.reference is None for a in attempts])
    launch = np.isfinite([a.values[:3] for a in attempts]).all(axis=1)
    has_club = np.isfinite(baseline[:, 0])
    clubs = np.array([a.club for a in attempts])

    def metrics(columns, names, limits=None, rows=slice(None)):
        return compare(
            reference[rows][:, columns],
            baseline[rows][:, columns],
            predicted[rows][:, columns],
            whiff[rows],
            names,
            limits,
        )

    return {
        "attempts": len(attempts),
        "whiffs_with_launch": int((whiff & launch).sum()),
        "strike_inputs": {
            "missing_launch": int((~whiff & ~launch).sum()),
            "launch_only": int((~whiff & launch & ~has_club).sum()),
            "with_club": int((~whiff & launch & has_club).sum()),
        },
        "spin": metrics([7, 8], SPIN, (300, 5)),
        "spin_by_club": {
            club: metrics([7, 8], SPIN, (300, 5), clubs == club)
            for club in sorted(set(clubs))
        },
        "spin_launch_only": metrics([7, 8], SPIN, (300, 5), launch & ~has_club),
        "contact": metrics([5, 6], DELIVERY[5:7], (5, 5)),
        "delivery": {
            field: metrics([i], (field,))
            for i, field in enumerate(DELIVERY)
            if np.isfinite(reference[:, i]).any()
        },
    }


def replay_predictor(model):
    """Bind the model while preserving infer's five camera-only inputs."""

    def candidate(view, club, values, sigma, source):
        if model["version"] == 2:
            from vision.shared_confidence import confidence

            # These archives have source tags and sometimes a Trail speed error.
            # They have no per-field tracker quality observations.
            weights = confidence(view, source, sigma)
            return predict(model, view, club, values, sigma, source, confidence=weights)
        return predict(model, view, club, values, sigma, source)

    return candidate


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", type=Path)
    args = parser.parse_args()
    model = load_model(args.model)

    candidate = replay_predictor(model)

    report = {
        "model_id": model["modelID"],
        "model_sha256": hashlib.sha256(args.model.read_bytes()).hexdigest(),
        "scope": "Synthetic archived measurements with fixed launch. No image detection or device validation.",
        "denominators": "Return and pass rates include every strike in the group. Whiff returns use all whiffs in the group. MAE and pass_rate_on_reads use returned readings, paired in common.",
        "joint_limits": {"spin": {"rpm": 300, "axis_deg": 5}, "contact_mm_per_axis": 5},
        "close": "Calibrated Driver and 7 iron burst estimates. The archive lacks attack and individual uncertainties.",
        "trail": "Proxy only. The grid and repeat use 9 and 3 correlated views per swing. Only launch and reliable club speed with predicted error enter the model. The archive lacks current contact and angle uncertainties. Archived spin is the launch prior.",
        "panels": {
            name: score_panel(view, attempts, candidate)
            for name, view, attempts in archives()
        },
    }
    print(json.dumps(report, allow_nan=False, indent=2))


if __name__ == "__main__":
    main()
