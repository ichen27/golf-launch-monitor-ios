"""Score saved Dimple predictions against a private, independently paired CSV."""

import argparse
import csv
import json
import math
from collections import Counter, defaultdict
from pathlib import Path
from statistics import mean, quantiles
from uuid import UUID

VIEWS = {
    "behind": "swing",
    "trail": "horizontal",
    "lead": "lead",
    "close": "closeTrail",
}
SPIN = ("spin_rpm", "axis_deg")
DELIVERY = {
    "club_mph": "speed",
    "path_deg": "path",
    "attack_deg": "attack",
    "face_deg": "face",
    "loft_deg": "loft",
    "lateral_mm": "lateralMM",
    "height_mm": "heightMM",
}
REQUIRED = {"attempt_id", "view", "shot_id", *SPIN}


def number(field, value):
    x = float(value)
    if (
        isinstance(value, bool)
        or not math.isfinite(x)
        or (field in ("spin_rpm", "club_mph") and x < 0)
        or (field.endswith("_deg") and abs(x) > 180)
    ):
        raise ValueError(f"invalid {field}")
    return x


def read_impact(root, uid, view, *, flight=False):
    if not uid:
        return {}, "no_shot"
    shot = json.loads((root / uid / "shot.json").read_text(encoding="utf-8"))
    if shot["id"] != uid or shot["capture"]["demo"] is not False:
        raise ValueError("shot ID mismatch or demo recording")
    # A legacy regular movie defaults to horizontal in SharedImpactCapture.
    # Only a portrait clip proves a legacy Behind capture.
    default = "swing" if shot.get("portraitClipID") else "horizontal"
    if shot.get("impactCamera", default) != VIEWS[view] or (
        shot.get("portraitClipID") and view != "behind"
    ):
        raise ValueError("camera does not match the saved shot")
    impact = shot.get("sharedImpact")
    if impact is None:
        return {}, "no_shared_impact"
    if impact["view"] != view:
        raise ValueError("camera does not match sharedImpact.view")
    if flight:
        # Score what actually went into the trajectory. A comparison or a
        # five-frame motion proposal alone cannot turn a no-read into a hit.
        selected = impact.get("selected")
        projection = shot.get("rangeFlight") or {}
        launch = projection.get("launch")
        if not launch:
            if selected:
                raise ValueError("shared selection without a flight")
            return {**impact, "candidate": None}, "no_flight"
        if selected:
            proposal = selected["prediction"]
            if (
                proposal["rpm"] != launch["rpm"]
                or proposal["axis"] != launch["axis"]
                or projection.get("usedOpticalSpin") is not False
                or impact["spin"]["source"] != "estimated"
                or any(
                    launch[k] != impact["readings"][k]["value"]
                    for k in ("mph", "elevation", "direction")
                )
            ):
                raise ValueError("shared selection does not match flight")
            return {**impact, "candidate": proposal}, "shared_flight"
        original = impact["spin"]
        if (
            original["rpm"] != launch["rpm"]
            or original["axisDegrees"] != launch["axis"]
        ):
            raise ValueError("original spin does not match flight")
        # A projected edge does not establish a face-centered strike.
        delivery = {
            field: reading["value"]
            for field, reading in impact.get("readings", {}).items()
            if field in DELIVERY.values() and reading.get("source") != "projected"
        }
        camera = dict(rpm=launch["rpm"], axis=launch["axis"], delivery=delivery)
        return {**impact, "candidate": camera}, "camera_flight"
    return impact, "saved"


def predictions(impact, *, camera=False):
    candidate, recorded = {}, {}
    original = impact.get("spin") or {}
    source = original.get("source", "unavailable")
    if source in ("estimated", "optical"):
        recorded = {
            "spin_rpm": number("spin_rpm", original["rpm"]),
            "axis_deg": number("axis_deg", original["axisDegrees"]),
        }
    elif source != "unavailable":
        raise ValueError("unknown recorded spin source")
    saved = impact.get("candidate")
    if saved is not None:
        if not camera and (
            not isinstance(impact.get("modelID"), str) or not impact["modelID"].strip()
        ):
            raise ValueError("candidate missing modelID")
        candidate = {
            "spin_rpm": number("spin_rpm", saved["rpm"]),
            "axis_deg": number("axis_deg", saved["axis"]),
        }
        delivery = saved["delivery"]
        if not isinstance(delivery, dict):
            raise ValueError("expected keyed delivery fields")
        for name, key in DELIVERY.items():
            if key in delivery:
                candidate[name] = number(name, delivery[key])
    return candidate, recorded, source


def errors(prediction, truth):
    result = {}
    for name, ref in truth.items():
        if name in prediction:
            delta = prediction[name] - ref
            result[name] = (delta + 180) % 360 - 180 if name == "axis_deg" else delta
    return result


def stats(values):
    absolute = list(map(abs, values))
    if not absolute:
        return dict(pairs=0, bias=None, mae=None, p90_abs=None)
    p90 = (
        quantiles(absolute, n=10, method="inclusive")[8]
        if len(values) > 1
        else absolute[0]
    )
    return dict(pairs=len(values), bias=mean(values), mae=mean(absolute), p90_abs=p90)


def passes(pair):
    return abs(pair["spin_rpm"]) <= 300 and abs(pair["axis_deg"]) <= 5


def score(rows, method):
    residuals = [r[method] for r in rows]
    pairs = [p for p in residuals if all(k in p for k in SPIN)]
    passed = sum(map(passes, pairs))
    reads = sum(r[method + "_read"] for r in rows)
    return dict(
        reads=reads,
        no_reads=len(rows) - reads,
        return_rate=reads / len(rows) if rows else None,
        pairs=len(pairs),
        joint_passes=passed,
        passes_per_strike=passed / len(rows) if rows else None,
        strict_passes=sum(
            abs(p["spin_rpm"]) < 100 and abs(p["axis_deg"]) < 1 for p in pairs
        ),
        **{k: stats([p[k] for p in residuals if k in p]) for k in SPIN},
    )


def evidence(impact, truth):
    """Pair comparable direct inputs with independent delivery labels only."""
    observed = {}
    readings = impact.get("readings", {})
    for field, key in DELIVERY.items():
        item = readings.get(key)
        if (
            field not in truth
            or not item
            or item.get("source") not in ("tracked", "estimated")
        ):
            continue
        weight = item.get("confidence")
        if weight is None:
            continue
        if type(weight) not in (float, int) or not 0 <= weight <= 1:
            raise ValueError("invalid confidence weight")
        observed[field] = dict(
            weight=weight, error=number(field, item["value"]) - truth[field]
        )
    return observed


def confidence_groups(rows, field):
    # Include every labeled input in camera diagnostics. Compare adjustments
    # only on paired returns, so abstentions cannot make the model look better.
    groups = {}
    for name, high in (("below0.75", False), ("atLeast0.75", True)):
        eligible = [
            row
            for row in rows
            if field in row["evidence"]
            and (row["evidence"][field]["weight"] >= 0.75) == high
        ]
        if not eligible:
            continue
        paired = [r for r in eligible if field in r["candidate"]]
        groups[name] = dict(
            observed=stats([r["evidence"][field]["error"] for r in eligible]),
            paired_observed=stats([r["evidence"][field]["error"] for r in paired]),
            paired_candidate=stats([r["candidate"][field] for r in paired]),
        )
    return groups


def summarize(attempts, fields):
    rows = [r for r in attempts if r["outcome"] == "strike"]
    whiffs = [r for r in attempts if r["outcome"] == "whiff"]
    common = [
        r for r in rows if r["candidate"] and r["recorded"] and r["spin_reference"]
    ]
    contact = [
        (p["lateral_mm"], p["height_mm"])
        for p in (r["candidate"] for r in rows)
        if "lateral_mm" in p and "height_mm" in p
    ]
    changes = Counter(passes(r["candidate"]) - passes(r["recorded"]) for r in common)
    return dict(
        attempts=len(attempts),
        status=Counter(r["status"] for r in attempts),
        strikes=len(rows),
        spin_references=sum(r["spin_reference"] for r in rows),
        recorded_sources=Counter(r["source"] for r in rows),
        whiffs=dict(
            count=len(whiffs),
            candidate_reads=sum(r["candidate_read"] for r in whiffs),
            recorded_reads=sum(r["recorded_read"] for r in whiffs),
        ),
        candidate=score(rows, "candidate"),
        recorded=score(rows, "recorded"),
        common=dict(
            candidate=score(common, "candidate"),
            recorded=score(common, "recorded"),
            gained=changes[1],
            lost=changes[-1],
        ),
        contact=dict(
            pairs=len(contact),
            passes_5mm=sum(abs(x) <= 5 and abs(y) <= 5 for x, y in contact),
        ),
        confidence_by_field={k: confidence_groups(rows, k) for k in fields},
        delivery={
            k: stats([r["candidate"][k] for r in rows if k in r["candidate"]])
            for k in fields
        },
    )


def evaluate(root, references, details=False, *, flight=False):
    calibrations = set()
    by_view = defaultdict(list)
    seen, shots, models = set(), set(), set()
    with references.open(encoding="utf-8-sig", newline="") as stream:
        reader = csv.DictReader(stream, strict=True)
        header = reader.fieldnames or []
        fields = [k for k in DELIVERY if k in header]
        if (
            not REQUIRED.issubset(header)
            or set(header) - REQUIRED - {"outcome", *fields}
            or len(header) != len(set(header))
        ):
            raise ValueError("check CSV headers against docs/SHARED-VALIDATION.md")
        for row in reader:
            try:
                if None in row or None in row.values():
                    raise ValueError("incorrect number of columns")
                row = {k: v.strip() for k, v in row.items()}
                view, attempt = row["view"], row["attempt_id"]
                uid = str(UUID(row["shot_id"])).upper() if row["shot_id"] else ""
                if view not in VIEWS or not attempt or (view, attempt) in seen:
                    raise ValueError("invalid view or missing/duplicate attempt_id")
                if uid and uid in shots:
                    raise ValueError("duplicate shot_id")
                seen.add((view, attempt))
                shots.add(uid)
                outcome = row.get("outcome", "strike")
                truth = {k: number(k, row[k]) for k in (*SPIN, *fields) if row[k]}
                if outcome not in ("strike", "whiff") or (outcome == "whiff" and truth):
                    raise ValueError("expected strike or whiff with blank references")
                impact, status = read_impact(root, uid, view, flight=flight)
                if flight and (
                    cfg := (impact.get("selected") or {}).get("calibrationID")
                ):
                    calibrations.add(cfg)
                    if len(calibrations) > 1:
                        raise ValueError("mixed flight calibrations")
                candidate, recorded, source = predictions(
                    impact, camera=status == "camera_flight"
                )
                if impact.get("modelID"):
                    models.add(impact["modelID"])
                if len(models) > 1:
                    raise ValueError("mixed modelID values")
                by_view[view].append(
                    dict(
                        attempt_id=attempt,
                        outcome=outcome,
                        status=status,
                        source=source,
                        spin_reference=all(k in truth for k in SPIN),
                        candidate_read=bool(candidate),
                        recorded_read=bool(recorded),
                        evidence=evidence(impact, truth),
                        candidate=errors(candidate, truth),
                        recorded=errors(recorded, truth),
                    )
                )
            except (ValueError, KeyError, TypeError, AttributeError) as exc:
                raise ValueError(f"CSV line {reader.line_num}: {exc}") from exc
    if not by_view:
        raise ValueError("empty attempt roster")
    views = {v: summarize(rows, fields) for v, rows in by_view.items()}
    if details:
        for v, rows in by_view.items():
            views[v]["residuals"] = rows
    result = dict(model_id=next(iter(models), None), views=views)
    if flight:
        result.update(
            comparison="saved_flight", calibration_id=next(iter(calibrations), None)
        )
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("shots", type=Path, help="local Documents/SwingScope directory")
    parser.add_argument(
        "references", type=Path, help="one CSV row per attempt and view"
    )
    parser.add_argument(
        "--details", action="store_true", help="include attempt IDs and signed errors"
    )
    parser.add_argument(
        "--flight",
        action="store_true",
        help="score selected and camera fallback flights instead of review proposals",
    )
    args = parser.parse_args()
    try:
        result = evaluate(args.shots, args.references, args.details, flight=args.flight)
        print(json.dumps(result, indent=2, allow_nan=False))
    except (OSError, ValueError, csv.Error) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
