"""Calibrate a still-air flight simulation against normalized virtual-range records."""

import argparse
import csv
import json
from pathlib import Path

import numpy as np
from scipy.optimize import least_squares
from sklearn.ensemble import ExtraTreesRegressor

from flight import HIGH, INITIAL, LOW, OUTPUTS, launch, simulate

INPUTS = (
    "ball_speed_mph",
    "launch_angle_deg",
    "launch_direction_deg",
    "spin_rate_rpm",
    "spin_axis_deg",
)


def read_records(path):
    fields = ["normalized_" + f for f in INPUTS + OUTPUTS]
    with path.open(encoding="utf-8-sig", newline="") as src:
        reader = csv.DictReader(src)
        required = set(
            fields + ["shot_key", "activity", "activity_date_et", "reduced_accuracy"]
        )
        missing = required - set(reader.fieldnames or [])
        if missing:
            raise ValueError(f"Missing columns: {sorted(missing)}")
        dates, values, seen = [], [], set()
        for row in reader:
            key = row["shot_key"]
            if not key or key in seen:
                raise ValueError("Blank or duplicate shot key")
            seen.add(key)
            if row["activity"] != "Virtual range" or row["reduced_accuracy"] not in (
                "",
                "[]",
            ):
                continue
            if not row["activity_date_et"] or not all(row[f] for f in fields):
                continue
            dates.append(row["activity_date_et"])
            values.append([float(row[f]) for f in fields])
    data = np.array(values)
    if len(set(dates)) < 3 or not np.isfinite(data).all():
        raise ValueError("Need finite records across at least three dates")
    launch(data[:, :5])
    return np.array(dates), data[:, :5], data[:, 5:]


def fit(x, y, *, landing_only=False):
    # Relative influence of yards, feet, seconds and degrees in the robust loss.
    def residual(params):
        predicted = simulate(x, params, dt=0.05)
        if landing_only:
            return ((predicted[:, :2] - y) / 3).ravel()
        return ((predicted - y) / [3, 3, 4, 0.2, 3]).ravel()

    opt = least_squares(
        residual, INITIAL, bounds=(LOW, HIGH), loss="soft_l1", max_nfev=45
    )
    if not opt.success:
        raise RuntimeError(opt.message)
    return opt.x


def metrics(errors):
    return {
        name: dict(
            zip(
                ("median_abs", "mean_abs", "p90_abs", "bias"),
                [
                    float(np.median(abs(e))),
                    float(np.mean(abs(e))),
                    float(np.quantile(abs(e), 0.90)),
                    float(e.mean()),
                ],
            )
        )
        for name, e in zip(OUTPUTS, errors.T)
    }


def estimate_spin(train, test):
    # Regress the back and side spin components to avoid an angle wrap at 180.
    tilt = np.deg2rad(train[:, 4])
    components = train[:, 3, None] * np.column_stack((np.cos(tilt), np.sin(tilt)))
    model = ExtraTreesRegressor(n_estimators=120, min_samples_leaf=5, random_state=42)
    back, side = model.fit(train[:, :3], components).predict(test[:, :3]).T
    return np.column_stack(
        (test[:, :3], np.hypot(back, side), np.rad2deg(np.arctan2(side, back)))
    )


def evaluate(dates, x, y):
    errors = {
        name: np.empty_like(y)
        for name in ("initial", "calibrated", "estimated_spin", "median_spin")
    }
    report = {"shots": len(x), "folds": []}
    for date in np.unique(dates):
        test = dates == date
        train = ~test
        params = fit(x[train], y[train])
        guess = estimate_spin(x[train], x[test])
        simple = x[test].copy()
        simple[:, 3:] = np.median(x[train, 3:], axis=0)
        for name, inputs in (
            ("initial", x[test]),
            ("calibrated", x[test]),
            ("estimated_spin", guess),
            ("median_spin", simple),
        ):
            errors[name][test] = (
                simulate(inputs, INITIAL if name == "initial" else params) - y[test]
            )
        report["folds"].append(
            {
                "held_out": str(date),
                "shots": int(test.sum()),
                "metrics": {key: metrics(err[test]) for key, err in errors.items()},
            }
        )
        print(
            date,
            int(test.sum()),
            "carry MAE",
            {k: round(abs(e[test, 0]).mean(), 2) for k, e in errors.items()},
            flush=True,
        )
    report["pooled"] = {name: metrics(e) for name, e in errors.items()}
    report["coefficients"] = fit(x, y).tolist()
    return report


# Raw (not normalized) measurements. Keep the same historical cohort for each
# feature subset, including the launch-only control.
CONTACT_FIELDS = (
    INPUTS[:3]
    + (
        "club_speed_mph",
        "attack_angle_deg",
        "club_path_deg",
        "dynamic_loft_deg",
        "face_angle_deg",
        "impact_offset_mm",
        "impact_height_mm",
    )
    + INPUTS[3:]
)


def contact_history(path, before, *, require_measurement=False):
    """Return unflagged complete contacts strictly before an evaluation day."""
    from datetime import date

    dates, values, seen, measurements = [], [], set(), set()
    cutoff = date.fromisoformat(before)
    with path.open(encoding="utf-8-sig", newline="") as src:
        for row in csv.DictReader(src):
            key = row["shot_key"].strip()
            if not key or key in seen:
                raise ValueError("Blank or duplicate shot key")
            seen.add(key)
            day = date.fromisoformat(row["activity_date_et"])
            if (
                day >= cutoff
                or row["reduced_accuracy"] not in ("", "[]")
                or row["player_dexterity"] not in ("", "Right")
                or (
                    require_measurement
                    and row.get("measurement_kind", "Measurement") != "Measurement"
                )
                or not all(row[f] for f in CONTACT_FIELDS)
            ):
                continue
            mid = row.get("measurement_id", "")
            if mid and mid in measurements:
                raise ValueError("Repeated measurement")
            measurements.add(mid)
            dates.append(day.isoformat())
            values.append([float(row[f]) for f in CONTACT_FIELDS])
    data = np.asarray(values)
    if (
        len(set(dates)) < 2
        or not np.isfinite(data).all()
        or (data[:, [0, 3, 10]] <= 0).any()
    ):
        raise ValueError("Need complete physical measurements across multiple dates")
    return np.array(dates), data[:, :10], data[:, 10:]


def primary_flight_history(path, before):
    """Earlier unflagged virtual-range flights, using primary measurements only."""
    from datetime import date

    cutoff = date.fromisoformat(before)
    fields = INPUTS + OUTPUTS
    keys, measurements = set(), set()
    dates, values = [], []
    with path.open(encoding="utf-8-sig", newline="") as src:
        reader = csv.DictReader(src)
        required = set(fields).union(
            {
                "shot_key",
                "activity_date_et",
                "activity",
                "player_dexterity",
                "reduced_accuracy",
            }
        )
        if missing := required.difference(reader.fieldnames or []):
            raise ValueError(f"Missing primary flight columns: {sorted(missing)}")
        for row in reader:
            key = row["shot_key"].strip()
            if not key or key in keys:
                raise ValueError("Blank or duplicate shot key")
            keys.add(key)
            day = date.fromisoformat(row["activity_date_et"])
            if (
                day >= cutoff
                or row["activity"] != "Virtual range"
                or row["player_dexterity"] != "Right"
                or row["reduced_accuracy"] not in ("", "[]")
                or row.get("measurement_kind", "Measurement") != "Measurement"
                or not all(row[f] and row[f].strip() for f in fields)
            ):
                continue
            mid = row.get("measurement_id", "").strip()
            if mid and mid in measurements:
                raise ValueError("Repeated primary measurement")
            measurements.add(mid)
            dates.append(day.isoformat())
            values.append([float(row[f]) for f in fields])
    data = np.asarray(values)
    if len(set(dates)) < 3 or not np.isfinite(data).all():
        raise ValueError(
            "Need finite primary records across at least three earlier dates"
        )
    launch(data[:, :5])
    carry, right, peak, hang, angle = data[:, 5:].T
    if (
        (carry <= 0).any()
        or (abs(right) > carry).any()
        or (peak < 0).any()
        or (hang <= 0).any()
        or ((angle < 0) | (angle > 90)).any()
    ):
        raise ValueError("Invalid primary flight")
    return np.array(dates), data[:, :5], data[:, 5:]


def flight_date_folds(dates):
    """Each historical day is evaluated using only the other days."""
    for day in np.unique(dates):
        test = dates == day
        yield str(day), ~test, test


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("source", type=Path)
    p.add_argument("report", type=Path)
    args = p.parse_args()
    dates, x, y = read_records(args.source)
    report = evaluate(dates, x, y)
    args.report.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")
    print(json.dumps(report["pooled"], indent=2))
