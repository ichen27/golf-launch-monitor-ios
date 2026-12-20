"""Compare Dimple returns on an independent attempt roster, including abstentions."""

import argparse
import hashlib
import json
import math
from collections import Counter, defaultdict
from pathlib import Path
from statistics import mean

import numpy as np

from vision.benchmark_score import LIMITS, unique

LAUNCH = dict(zip(("ball_mph", "elevation_deg", "direction_deg"), LIMITS, strict=True))
CONTACT = {"lateral_mm": 5, "height_mm": 5}
SPIN = {"spin_rpm": 300, "axis_deg": 5}
DELIVERY = ("club_mph", "path_deg", "attack_deg", "face_deg", "loft_deg")
FIELDS = (*LAUNCH, *DELIVERY, *CONTACT, *SPIN)
PROJECTIONS = ("projected_face_deg", "edge_mm")
DERIVED = ("face_to_path_deg", "smash")
GATES = {"launch": LAUNCH, "contact": CONTACT, "spin": SPIN}
META = {"schema", "dataset", "version", "mode", "split", "stage"}
SLICES = ("club", "scene", "shape")
KEY = {"event_id", "view"}


def _object(obj, required, optional=()):
    if (
        not isinstance(obj, dict)
        or required - obj.keys()
        or obj.keys() - required - set(optional)
    ):
        raise ValueError(f"expected {sorted(required)}, optional {sorted(optional)}")


def _text(value):
    if not isinstance(value, str) or not value or value != value.strip():
        raise ValueError("expected a nonempty, trimmed string")
    return value


def _number(field, x):
    if (
        type(x) not in (int, float)
        or not math.isfinite(x)
        or (field in ("ball_mph", "club_mph", "spin_rpm") and x < 0)
        or (field.endswith("_deg") and abs(x) > 180)
    ):
        raise ValueError(f"invalid {field}")
    return x


def _wrap(deg):
    return (deg + 180) % 360 - 180


def _derived(values):
    if "face_deg" in values and "path_deg" in values:
        values["face_to_path_deg"] = _wrap(values["face_deg"] - values["path_deg"])
    if "ball_mph" in values and values.get("club_mph", 0) > 0:
        values["smash"] = values["ball_mph"] / values["club_mph"]


def _roster(doc):
    _object(doc, META | {"rows"})
    if (
        type(doc["schema"]) is not int
        or doc["schema"] != 1
        or doc["mode"] not in ("rendered", "numeric", "replay", "live")
        or doc["split"] not in ("dev", "test")
        or doc["stage"] not in ("raw", "gated", "saved")
    ):
        raise ValueError("invalid measurement schema, mode, split or stage")
    _text(doc["dataset"])
    _text(doc["version"])
    attempts, events = {}, {}
    if not isinstance(doc["rows"], list) or not doc["rows"]:
        raise ValueError("empty attempt roster")
    for row in doc["rows"]:
        _object(row, KEY | {"family_id", "kind", "ball", "reference"}, SLICES)
        event, view = _text(row["event_id"]), row["view"]
        if (
            view not in ("behind", "trail", "lead", "close")
            or (event, view) in attempts
        ):
            raise ValueError("invalid view or duplicate attempt")
        if row["kind"] not in ("strike", "control") or row["ball"] not in (
            "regulation",
            "foam",
        ):
            raise ValueError("invalid attempt kind or ball")
        for field in set(SLICES).intersection(row):
            _text(row[field])
        ref = row["reference"]
        _object(ref, set(), FIELDS)
        if row["kind"] == "control" and ref:
            raise ValueError("controls cannot have shot references")
        _text(row["family_id"])
        values = {k: _number(k, x) for k, x in ref.items()}
        # Compare only shared labels. Never impute a missing reference from another view.
        attributes = {
            k: row[k]
            for k in ("family_id", "kind", "ball", "club", "shape")
            if k in row
        }
        shared = events.setdefault(event, {})
        for field, value in (attributes | values).items():
            if shared.setdefault(field, value) != value:
                raise ValueError(f"inconsistent {field} across views")
        _derived(values)
        attempts[event, view] = dict(row, reference=values)
    return attempts


def _readings(row, mode):
    _object(row, KEY | {"values"}, ("reason", "triggered"))
    data = row["values"]
    _object(data, set(), (*FIELDS, *PROJECTIONS))
    if "reason" in row or not LAUNCH.keys() <= data.keys():
        _text(row.get("reason"))
    if "triggered" in row and (
        mode != "live"
        or type(row["triggered"]) is not bool
        or (not row["triggered"] and data)
    ):
        raise ValueError("invalid live trigger")
    values, sources = {}, {}
    for k, reading in data.items():
        _object(reading, {"value", "source"})
        tag = reading["source"]
        if k in PROJECTIONS:
            allowed = ("projected",)
        else:
            allowed = ("unknown", "inferred", "optical" if k in SPIN else "image")
        if tag not in allowed or (
            mode == "numeric" and tag not in ("inferred", "unknown")
        ):
            raise ValueError(f"invalid source for {k}")
        values[k] = _number(k, reading["value"])
        sources[k] = tag
    _derived(values)
    for field in DERIVED:
        if field in values:
            sources[field] = "derived"
    return dict(
        values=values,
        sources=sources,
        triggered=row.get("triggered"),
        reason=row.get("reason"),
    )


def _returns(doc, meta, attempts):
    _object(doc, META | {"run", "rows"})
    _text(doc["run"])
    if any(type(doc[k]) is not type(v) or doc[k] != v for k, v in meta.items()):
        raise ValueError("run metadata does not match roster")
    if not isinstance(doc["rows"], list):
        raise ValueError("expected a list of returns")
    results = {}
    for row in doc["rows"]:
        reading = _readings(row, meta["mode"])
        key = _text(row["event_id"]), _text(row["view"])
        if key not in attempts or key in results:
            raise ValueError("unknown or duplicate return")
        results[key] = reading
    if results.keys() != attempts.keys():
        raise ValueError("provide every attempt, including no-reads")
    return results


def _summary(errors):
    if not errors:
        return {"n": 0}
    absolute = [abs(x) for x in errors]
    return dict(
        n=len(errors),
        bias=mean(errors),
        mae=mean(absolute),
        p95=float(np.percentile(absolute, 95)),
    )


def _errors(field, ids, roster, run):
    errors = {}
    for key in ids:
        ref = roster[key]["reference"]
        values = run[key]["values"]
        if field in values and field in ref:
            delta = values[field] - ref[field]
            errors[key] = (
                _wrap(delta) if field in ("axis_deg", "face_to_path_deg") else delta
            )
    return errors


def _changes(before, after):
    return dict(gained=len(after - before), lost=len(before - after))


def _field(field, ids, roster, run, baseline):
    reads = {i for i in ids if field in run[i]["values"]}
    errors = _errors(field, ids, roster, run)
    source = {i: run[i]["sources"][field] for i in reads}
    result = dict(
        references=sum(field in roster[i]["reference"] for i in ids),
        reads=len(reads),
        paired=_summary(list(errors.values())),
        by_source={
            tag: dict(
                reads=count,
                paired=_summary([e for i, e in errors.items() if source[i] == tag]),
            )
            for tag, count in sorted(Counter(source.values()).items())
        },
    )
    if baseline is not None:
        previous = _errors(field, ids, roster, baseline)
        common = sorted(errors.keys() & previous.keys())
        old_reads = {i for i in ids if field in baseline[i]["values"]}
        result["comparison"] = dict(
            **_changes(old_reads, reads),
            baseline_common=_summary([previous[i] for i in common]),
            candidate_common=_summary([errors[i] for i in common]),
        )
    return result


def _joint(limits, ids, roster, run, baseline):
    fields = limits.keys()
    eligible = {i for i in ids if fields <= roster[i]["reference"].keys()}

    def passes(results):
        good = []
        for k, limit in limits.items():
            errors = _errors(k, eligible, roster, results)
            good.append({i for i, x in errors.items() if abs(x) <= limit})
        return set.intersection(*good)

    reads = {i for i in ids if fields <= run[i]["values"].keys()}

    def evidence(results, keys):
        return {
            i
            for i in keys
            if all(results[i]["sources"][k] in ("image", "optical") for k in fields)
        }

    supported = evidence(run, reads)
    passed = passes(run)
    out = dict(
        references=len(eligible),
        reads=len(reads),
        paired=len(eligible & reads),
        missing_reference=len(ids) - len(eligible),
        no_read=len(eligible - reads),
        outside=len((eligible & reads) - passed),
        passed=len(passed),
        supported_reads=len(supported),
        supported_paired=len(supported & eligible),
        supported_passed=len(supported & passed),
    )
    if baseline is not None:
        old = passes(baseline)
        out["comparison"] = dict(
            baseline_passed=len(old),
            **_changes(old, passed),
            supported=_changes(evidence(baseline, old), supported & passed),
        )
    return out


def _panel(ids, roster, run, baseline):
    strikes = [i for i in ids if roster[i]["kind"] == "strike"]
    controls = [i for i in ids if roster[i]["kind"] == "control"]

    def triggers(keys):
        return dict(
            known=sum(run[i]["triggered"] is not None for i in keys),
            triggered=sum(run[i]["triggered"] is True for i in keys),
        )

    return dict(
        strikes=len(strikes),
        strike_triggers=triggers(strikes),
        missing_launch_reasons=dict(
            Counter(
                run[i]["reason"]
                for i in strikes
                if not LAUNCH.keys() <= run[i]["values"].keys()
            )
        ),
        controls=dict(
            n=len(controls),
            **triggers(controls),
            false_launch=sum(
                LAUNCH.keys() <= run[i]["values"].keys() for i in controls
            ),
            false_spin=sum(SPIN.keys() <= run[i]["values"].keys() for i in controls),
            any_read=sum(bool(run[i]["values"]) for i in controls),
        ),
        fields={
            k: _field(k, strikes, roster, run, baseline)
            for k in (*FIELDS, *DERIVED, *PROJECTIONS)
        },
        joint={
            k: _joint(limits, strikes, roster, run, baseline)
            for k, limits in GATES.items()
        },
    )


def score(roster, predictions, baseline=None, *, by=()):
    """Use the identical roster for each candidate. Never pool views or ball types."""
    attempts = _roster(roster)
    meta = {k: roster[k] for k in sorted(META)}
    run = _returns(predictions, meta, attempts)
    previous = None
    if baseline is not None:
        previous = _returns(baseline, meta, attempts)
        if baseline["run"] == predictions["run"]:
            raise ValueError("choose distinct run IDs")
    if set(by) - set(SLICES) or len(set(by)) != len(by):
        raise ValueError("invalid slice")
    dimensions = ("view", "ball", *by)
    groups = defaultdict(list)
    for key, row in attempts.items():
        if any(k not in row for k in by):
            raise ValueError("missing slice metadata")
        groups[tuple(row[k] for k in dimensions)].append(key)
    digest = hashlib.sha256(
        json.dumps(roster, sort_keys=True, allow_nan=False).encode()
    ).hexdigest()
    return dict(
        **meta,
        roster_sha256=digest,
        run=predictions["run"],
        baseline=None if baseline is None else baseline["run"],
        panels=[
            dict(
                **dict(zip(dimensions, labels, strict=True)),
                **_panel(ids, attempts, run, previous),
            )
            for labels, ids in sorted(groups.items())
        ],
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("roster", type=Path)
    parser.add_argument("predictions", type=Path)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--by", choices=SLICES, action="append", default=[])
    args = parser.parse_args()

    def load(path):
        return json.loads(path.read_bytes(), object_pairs_hook=unique)

    try:
        result = score(
            load(args.roster),
            load(args.predictions),
            load(args.baseline) if args.baseline else None,
            by=args.by,
        )
        print(json.dumps(result, indent=2, allow_nan=False))
    except (OSError, ValueError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
