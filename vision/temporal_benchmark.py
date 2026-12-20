"""Score already matched temporal decisions without importing the detector or keys."""

import math
from collections import defaultdict

import numpy as np

from vision.measurement_score import LAUNCH, score
from vision.trajectory_score import interval

LIMITS = dict(
    recall=0.99,
    false_per_hour=1.0,
    timing_mae_frames=1.0,
    launch_coverage=0.95,
    ball_mph_mae=2.0,
    elevation_deg_mae=1.5,
    spin_rpm_mae=500.0,
)
FIELDS = (*LAUNCH, "spin_rpm")
REQUIRED = {
    "event_id",
    "family_id",
    "club",
    "view",
    "kind",
    "tee_mm",
    "detected",
    "extra",
    "frame_error",
    "duration_s",
}


def _band(mm):
    if type(mm) not in (int, float) or not 0 <= mm <= 102:
        raise ValueError("Expected tee clearance in mm from 0 to 102")
    return (
        "ground" if mm == 0 else "low" if mm <= 34 else "medium" if mm <= 68 else "high"
    )


def _check(row):
    if not isinstance(row, dict) or not REQUIRED <= row.keys():
        raise ValueError("Incomplete temporal row")
    if row["kind"] not in ("strike", "practice", "whiff", "control"):
        raise ValueError("Unknown attempt kind")
    if (
        type(row["detected"]) is not bool
        or type(row["extra"]) is not int
        or row["extra"] < 0
    ):
        raise ValueError("Expected a Boolean trigger and nonnegative extra count")
    t = row["duration_s"]
    if type(t) not in (float, int) or not math.isfinite(t) or t < 0:
        raise ValueError("Invalid monitored time")
    x = row["frame_error"]
    if x is not None and (
        type(x) not in (int, float)
        or not math.isfinite(x)
        or row["kind"] != "strike"
        or not row["detected"]
    ):
        raise ValueError("Timing requires a detected strike and finite signed error")
    _band(row["tee_mm"])


def _measure(rows, mode, split):
    meta = dict(
        schema=1,
        dataset="temporal",
        version="v1",
        mode=mode,
        split=split,
        stage="gated",
    )
    attempts = []
    predictions = []
    shared = {}
    prepared = []
    for r in rows:
        _check(r)
        ident = dict(event_id=r["event_id"], view=r["view"])
        state = (r["kind"], r["tee_mm"])
        if shared.setdefault(r["event_id"], state) != state:
            raise ValueError("Inconsistent attempt or tee across views")
        ref = r.get("reference", {})
        attempts.append(
            dict(
                **ident,
                club=r["club"],
                family_id=r["family_id"],
                reference=ref,
                kind="strike" if r["kind"] == "strike" else "control",
                ball="regulation",
            )
        )
        readings = r.get("readings", {})
        if not isinstance(readings, dict):
            raise ValueError("Invalid measurement readings")
        result = readings if "values" in readings else {"values": readings}
        if result.keys() - {"values", "reason"} or not isinstance(
            result["values"], dict
        ):
            raise ValueError("Invalid measurement fields")
        values = result["values"]
        if values and not r["detected"]:
            raise ValueError("A missed trigger cannot have a gated reading")
        pred = dict(**ident, **result)
        if mode == "live":
            pred["triggered"] = r["detected"]
        if not LAUNCH.keys() <= values.keys():
            pred.setdefault(
                "reason", "incomplete_launch" if r["detected"] else "no_trigger"
            )
        predictions.append(pred)
        prepared.append(dict(r, reference=ref, values=values))
    # Keep the standard panel's physical fields, sources and joint diagnostic
    # limits separate from the proposed temporal engineering goals.
    report = score(
        dict(**meta, rows=attempts), dict(**meta, rows=predictions, run="temporal")
    )
    return prepared, report


def _ratio(k, n):
    return k / n if n else None


def _errors(errors):
    if not errors:
        return dict(n=0, bias=None, mae=None, p95=None)
    absolute = np.abs(errors)
    return dict(
        n=len(errors),
        bias=float(np.mean(errors)),
        mae=float(np.mean(absolute)),
        p95=float(np.percentile(absolute, 95)),
    )


def _physical(key, strikes):
    summary = _errors(
        [
            r["values"][key]["value"] - r["reference"][key]
            for r in strikes
            if key in r["reference"] and key in r["values"]
        ]
    )
    return dict(
        **summary,
        reads=sum(key in r["values"] for r in strikes),
        references=sum(key in r["reference"] for r in strikes),
    )


def _panel(rows, mode):
    strikes = [r for r in rows if r["kind"] == "strike"]
    n = len(strikes)
    captured = sum(r["detected"] for r in strikes)
    false = sum(r["detected"] for r in rows if r["kind"] != "strike")
    extra = sum(r["extra"] for r in rows)
    seconds = math.fsum(r["duration_s"] for r in rows)
    # Triggered archives are a selected sample with unknown time at risk.
    rate = None if mode == "replay" else _ratio((false + extra) * 3600, seconds)
    timings = [r["frame_error"] for r in strikes if r["frame_error"] is not None]
    within = sum(abs(x) <= 1 for x in timings)
    timing = dict(
        **_errors(timings),
        within_one=within,
        within_one_rate=_ratio(within, n),
        coverage=_ratio(len(timings), n),
    )
    complete = sum(LAUNCH.keys() <= r["values"].keys() for r in strikes)
    launch = dict(complete=complete, coverage=_ratio(complete, n))
    fields = {k: _physical(k, strikes) for k in FIELDS}
    recall = _ratio(captured, n)
    targets = dict(
        recall=recall >= LIMITS["recall"] if n else None,
        false_per_hour=rate < LIMITS["false_per_hour"] if rate is not None else None,
        timing_mae_frames=timing["mae"] <= LIMITS["timing_mae_frames"]
        if n and len(timings) == n
        else None,
        launch_coverage=launch["coverage"] >= LIMITS["launch_coverage"] if n else None,
    )
    for key in ("ball_mph", "elevation_deg", "spin_rpm"):
        field = fields[key]
        target = key + "_mae"
        targets[target] = (
            field["mae"] <= LIMITS[target] if n and field["n"] == n else None
        )
    return dict(
        n=len(rows),
        events=len({r["event_id"] for r in rows}),
        families=len({r["family_id"] for r in rows}),
        strikes=n,
        detected=captured,
        missed=n - captured,
        recall=recall,
        controls=len(rows) - n,
        false_controls=false,
        extra=extra,
        false_triggers=extra + false,
        false_timing_accepts=sum(r["false_timing_accepts"] for r in rows)
        if all("false_timing_accepts" in r for r in rows)
        else None,
        seconds=seconds,
        false_per_hour=rate,
        timing=timing,
        launch=launch,
        fields=fields,
        targets=targets,
    )


def _families(rows):
    # Bernoulli unit is a whole family in one view. A family with two
    # strikes succeeds only if both strikes succeed.
    groups = defaultdict(list)
    for r in rows:
        groups[r["family_id"]].append(r)

    def stats(checks):
        k, n = sum(checks), len(checks)
        return dict(k=k, n=n, rate=_ratio(k, n), wilson95=interval(k, n))

    hits = [[r for r in g if r["kind"] == "strike"] for g in groups.values()]
    return dict(
        all_strikes_detected=stats([all(r["detected"] for r in g) for g in hits if g]),
        all_strikes_within_one=stats(
            [
                all(
                    r["frame_error"] is not None and abs(r["frame_error"]) <= 1
                    for r in g
                )
                for g in hits
                if g
            ]
        ),
        any_false_trigger=stats(
            [
                any(r["extra"] or (r["detected"] and r["kind"] != "strike") for r in g)
                for g in groups.values()
            ]
        ),
    )


def summarize(rows, *, mode="rendered", split="test"):
    """One row per event/view. Count each monitored second only once per view.

    'detected' is the first matched strike trigger or first alarm on a
    control. 'extra' counts all remaining unmatched alarms. Supply the
    signed timing residual in native frames or None when unmeasured.
    """
    if mode not in ("replay", "rendered", "live"):
        raise ValueError("Expected a temporal camera panel")
    rows, measurement = _measure(rows, mode, split)

    def groups(data, key):
        out = defaultdict(list)
        for r in data:
            out[key(r)].append(r)
        return dict(sorted(out.items()))

    def panels(data, key):
        return {k: _panel(group, mode) for k, group in groups(data, key).items()}

    views = groups(rows, lambda r: r["view"])
    by_view = {v: _panel(group, mode) for v, group in views.items()}
    if mode == "rendered":
        for v, group in views.items():
            by_view[v]["family_rates"] = _families(group)
    return dict(
        schema=1,
        mode=mode,
        split=split,
        limits=dict(LIMITS),
        measurement=measurement,
        overall=_panel(rows, mode),
        by_view=by_view,
        by_club=panels(rows, lambda r: r["club"]),
        by_tee=panels(rows, lambda r: _band(r["tee_mm"])),
        by_view_club={
            v: panels(group, lambda r: r["club"]) for v, group in views.items()
        },
    )
